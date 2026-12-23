//! The Matrix side: one thread, one connection. Wishes come in, news goes out.
//!
//! On disk, in ~/.local/share/matrix-client (0700): `session.json` (0600) with the access token and
//! the key of the message store, and the store itself, encrypted with that key. No password is kept.

use crate::model::*;
use futures_util::{Stream, StreamExt};
use matrix_sdk_base::crypto::{CollectStrategy, DecryptionSettings, IdentityState, TrustRequirement};
use matrix_sdk::{
    Client, ClientBuildError, Room as MxRoom, RoomState, SqliteStoreConfig,
    authentication::matrix::MatrixSession,
    config::SyncSettings,
    deserialized_responses::{TimelineEvent, TimelineEventKind, UnableToDecryptReason},
    encryption::{BackupDownloadStrategy, EncryptionSettings, VerificationState, verification::{SasState, SasVerification, Verification, VerificationRequest, VerificationRequestState}},
    ruma::{
        OwnedEventId, OwnedRoomId, OwnedTransactionId, OwnedUserId, RoomId, RoomOrAliasId, TransactionId, UserId,
        api::{client::{filter::FilterDefinition, receipt::create_receipt::v3::ReceiptType, space::get_hierarchy::v1 as hierarchy, sync::sync_events::v3::Filter}, error::ErrorKind},
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent, key::verification::request::ToDeviceKeyVerificationRequestEvent,
            receipt::ReceiptThread,
            room::message::{MessageType, OriginalSyncRoomMessageEvent, Relation, RoomMessageEventContent},
        },
        push::Action,
        room::JoinRuleSummary,
    },
};
use std::{any::Any, collections::{HashMap, HashSet}, io::Write, os::fd::RawFd, os::unix::fs::{DirBuilderExt, OpenOptionsExt}, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc}, time::Duration};
use tokio::sync::{Notify, mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel}};

const SHOWN: usize = 150;
/// The scripted test has a space of its own.
fn club() -> String { std::env::var("MX_CLUB").unwrap_or_else(|_| CLUB.into()) }

/// Sends news to the screen's thread and wakes it.
#[derive(Clone)]
struct Out { tx: mpsc::Sender<Ev>, wake: RawFd }
impl Out {
    fn send(&self, e: Ev) {
        // SAFETY: writes one byte to our own pipe. A full pipe is fine: it is awake already.
        if self.tx.send(e).is_ok() { unsafe { libc::write(self.wake, [1u8].as_ptr().cast(), 1); } }
    }
    fn note(&self, title: &str, text: impl Into<String>, bad: bool) { self.send(Ev::Note { title: title.into(), text: text.into(), bad }) }
}

pub struct Net { tx: UnboundedSender<Act>, rx: mpsc::Receiver<Ev>, pub fd: RawFd }
impl Net {
    pub fn start() -> std::io::Result<Net> {
        let mut p = [0; 2];
        // SAFETY: fills our two descriptors.
        if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 { return Err(std::io::Error::last_os_error()); }
        let (tx, acts) = unbounded_channel();
        let (etx, rx) = mpsc::channel();
        let out = Out { tx: etx, wake: p[1] };
        std::thread::Builder::new().name("matrix".into()).stack_size(8 << 20).spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().max_blocking_threads(4).build().expect("a runtime");
            rt.block_on(run(acts, out));
        })?;
        Ok(Net { tx, rx, fd: p[0] })
    }
    pub fn act(&self, a: Act) { let _ = self.tx.send(a); }
    pub fn news(&self) -> Vec<Ev> {
        let mut b = [0u8; 256];
        // SAFETY: empties our own pipe.
        while unsafe { libc::read(self.fd, b.as_mut_ptr().cast(), b.len()) } == b.len() as isize {}
        self.rx.try_iter().collect()
    }
}

fn dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into())).join(".local/share")).join("matrix-client")
}
/// Writes a file only this user can read, whole or not at all.
fn write_private(name: &str, data: &[u8]) -> std::io::Result<()> {
    let d = dir();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&d)?;
    let tmp = d.join(format!("{name}.new"));
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(tmp, d.join(name))
}
/// Forgets the account on this device: our own two things, nothing else.
fn forget() {
    let _ = std::fs::remove_file(dir().join("session.json"));
    let _ = std::fs::remove_dir_all(dir().join("store"));
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn unhex(s: &str) -> Option<Vec<u8>> { (0..s.len() / 2).map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect() }

fn builder(key: &[u8]) -> matrix_sdk::ClientBuilder {
    let store = SqliteStoreConfig::with_low_memory_config(dir().join("store")).key(Some(key)).pool_max_size(3);
    Client::builder()
        .sqlite_store_with_config_and_cache_path(store, None::<PathBuf>)
        .user_agent(concat!("MatrixClientCPZ/", env!("CARGO_PKG_VERSION")))
        // keys go only to devices their owner has confirmed, and only those are read (MSC4153)
        .with_room_key_recipient_strategy(CollectStrategy::IdentityBasedStrategy)
        .with_decryption_settings(DecryptionSettings { sender_device_trust_requirement: TrustRequirement::CrossSignedOrLegacy })
        .with_encryption_settings(EncryptionSettings { auto_enable_cross_signing: true, backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure, auto_enable_backups: false })
}

const NO_SERVER: &str = "Can't reach the server. Check the Wi-Fi and the server's name.";
fn kind_text(k: Option<&ErrorKind>) -> Option<String> {
    Some(match k? {
        ErrorKind::Forbidden => "The server said no.".into(),
        ErrorKind::LimitExceeded(_) => "Too many tries. Wait a minute.".into(),
        ErrorKind::UserDeactivated => "This account was closed.".into(),
        ErrorKind::NotFound => "Nothing found with that name.".into(),
        _ => return None,
    })
}
fn plain(e: &matrix_sdk::Error) -> String {
    kind_text(e.client_api_error_kind()).unwrap_or_else(|| match e {
        matrix_sdk::Error::Http(h) if h.as_client_api_error().is_none() => NO_SERVER.into(),
        e => e.to_string(),
    })
}

async fn sign_in(server: &str, name: &str, pass: &str) -> Result<Client, String> {
    forget();
    let mut key = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut key)).map_err(|e| e.to_string())?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir()).map_err(|e| format!("Can't save on this device: {e}"))?;
    // "@neo:example.org" says the server itself
    let server = name.strip_prefix('@').and_then(|n| n.split_once(':')).map_or(server, |x| x.1);
    let client = builder(&key).server_name_or_homeserver_url(server).build().await.map_err(|e| match e {
        ClientBuildError::InvalidServerName | ClientBuildError::Url(_) => "That server name doesn't look right.".to_string(),
        ClientBuildError::SqliteStore(e) => format!("Can't save on this device: {e}"),
        _ => NO_SERVER.into(),
    })?;
    // a password never travels in the open; this very device is the one exception
    let home = client.homeserver();
    if home.scheme() != "https" && !matches!(home.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) { return Err("That server has no safe connection (https). Nothing was sent.".into()); }
    client.matrix_auth().login_username(name, pass).initial_device_display_name("CardputerZero").await.map_err(|e| match e.client_api_error_kind() {
        Some(ErrorKind::Forbidden) => "Wrong name or password.".to_string(),
        _ => plain(&e),
    })?;
    let session = client.matrix_auth().session().ok_or("The server gave no session.")?;
    let j = serde_json::json!({ "homeserver": client.homeserver().as_str(), "key": hex(&key), "session": session });
    write_private("session.json", j.to_string().as_bytes()).map_err(|e| format!("Can't save on this device: {e}"))?;
    Ok(client)
}
async fn come_back() -> Option<Result<Client, String>> {
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(dir().join("session.json")).ok()?).ok()?;
    let (home, key) = (j["homeserver"].as_str()?, unhex(j["key"].as_str()?)?);
    let session: MatrixSession = serde_json::from_value(j["session"].clone()).ok()?;
    Some(async {
        let c = builder(&key).homeserver_url(home).build().await.map_err(|e| e.to_string())?;
        c.restore_session(session).await.map_err(|e| e.to_string())?;
        Ok(c)
    }.await)
}

async fn run(mut acts: UnboundedReceiver<Act>, out: Out) {
    let mut why = String::new();
    let mut saved = come_back().await;
    loop {
        let client = match saved.take() {
            Some(Ok(c)) => c,
            Some(Err(e)) => { why = format!("Couldn't open the saved chats: {e}"); continue; }
            None => {
                out.send(Ev::SignedOut(std::mem::take(&mut why)));
                let Some(a) = acts.recv().await else { return };
                let Act::Login { server, name, pass } = a else { continue };
                out.send(Ev::Stage(0));
                match sign_in(&server, &name, &pass).await { Ok(c) => c, Err(e) => { why = e; continue; } }
            }
        };
        match signed_in(client, &mut acts, &out).await { Some(w) => why = w, None => return }
    }
}

struct Pending { txn: OwnedTransactionId, text: String, id: Option<OwnedEventId>, failed: bool, time: String }
#[derive(Default)]
struct State {
    open: Option<OwnedRoomId>,
    watch: Option<Box<dyn Any + Send>>, // keeps the open room's messages and typing news alive
    pending: HashMap<OwnedRoomId, Vec<Pending>>,
    typing: Vec<OwnedUserId>,
    start: bool,
    read: Option<OwnedEventId>,
    changed: Option<HashSet<OwnedUserId>>, // people in the open room whose keys changed; None: not known yet
    request: Option<VerificationRequest>,
    sas: Option<SasVerification>,
}
/// Everything the tasks share.
struct S { client: Client, me: OwnedUserId, out: Out, st: Mutex<State>, kick: Notify, live: AtomicBool, ready: AtomicBool, over: Notify, tasks: Mutex<Vec<tokio::task::AbortHandle>> }

impl S {
    fn go(self: &Arc<S>, f: impl Future<Output = ()> + Send + 'static) {
        let mut t = self.tasks.lock().unwrap();
        t.retain(|h| !h.is_finished());
        t.push(tokio::spawn(f).abort_handle());
    }
    fn open_room(&self) -> Option<MxRoom> { let id = self.st.lock().unwrap().open.clone()?; self.client.get_room(&id) }
}

/// Runs until the person signs out (Some, with a reason if it wasn't them) or the app ends (None).
async fn signed_in(client: Client, acts: &mut UnboundedReceiver<Act>, out: &Out) -> Option<String> {
    let me = client.user_id()?.to_owned();
    let s = Arc::new(S { client: client.clone(), me: me.clone(), out: out.clone(), st: Mutex::default(), kick: Notify::new(), live: AtomicBool::new(false), ready: AtomicBool::new(false), over: Notify::new(), tasks: Mutex::default() });
    out.send(Ev::Stage(1));
    handlers(&s);
    // chats from last time show at once, before the network answers
    if !client.rooms().is_empty() { push_rooms(&s).await; s.ready.store(true, Ordering::Relaxed); out.send(Ev::Ready { me: me.to_string() }); }
    s.go(sync(s.clone()));
    s.go({ let s = s.clone(); async move {
        let mut v = s.client.encryption().verification_state();
        s.out.send(Ev::Verified(v.get() == VerificationState::Verified));
        while let Some(x) = v.next().await { s.out.send(Ev::Verified(x == VerificationState::Verified)); }
    } });
    if let Some(c) = client.event_cache() {
        let mut news = c.subscribe_to_room_generic_updates();
        let s2 = s.clone();
        s.go(async move { while !matches!(news.recv().await, Err(tokio::sync::broadcast::error::RecvError::Closed)) { s2.kick.notify_one(); } });
    }
    let end = loop {
        tokio::select! {
            a = acts.recv() => match a {
                None => break None,
                Some(Act::SignOut) => { if s.client.logout().await.is_err() { out.note("Not signed out", NO_SERVER, true); continue; } break Some(String::new()); }
                Some(a) => act(&s, a),
            },
            _ = s.over.notified() => break Some("The server ended this session. Sign in again.".into()),
            _ = s.kick.notified() => {
                // several things often change at once: wait a moment and draw them together
                tokio::time::sleep(Duration::from_millis(60)).await;
                push_chat(&s).await;
                push_rooms(&s).await;
            }
        }
    };
    for t in s.tasks.lock().unwrap().drain(..) { t.abort(); }
    if end.is_some() { *s.st.lock().unwrap() = State::default(); forget(); }
    end
}

async fn sync(s: Arc<S>) {
    let set = SyncSettings::new().filter(Filter::FilterDefinition(FilterDefinition::with_lazy_loading()));
    let mut first = true;
    let mut wait = 2;
    if !s.ready.load(Ordering::Relaxed) { s.out.send(Ev::Stage(2)); }
    loop {
        match s.client.sync_once(set.clone().timeout(Duration::from_secs(if first { 0 } else { 30 }))).await {
            Ok(_) => {
                wait = 2;
                s.out.send(Ev::Online(true));
                if first {
                    first = false;
                    if let Some(l) = s.client.latest_events().await { for r in s.client.joined_rooms() { let _ = l.listen_to_room(r.room_id()).await; } }
                    push_rooms(&s).await;
                    if !s.ready.swap(true, Ordering::Relaxed) { s.out.send(Ev::Ready { me: s.me.to_string() }); }
                    s.live.store(true, Ordering::Relaxed);
                }
                s.kick.notify_one();
            }
            Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::UnknownToken(_))) => { s.over.notify_one(); return; }
            Err(_) => {
                s.out.send(Ev::Online(false));
                tokio::time::sleep(Duration::from_secs(wait)).await;
                wait = (wait * 2).min(60);
            }
        }
    }
}

fn handlers(s: &Arc<S>) {
    let w = Arc::downgrade(s);
    s.client.add_event_handler(move |ev: OriginalSyncRoomMessageEvent, room: MxRoom, rules: Vec<Action>| {
        let w = w.clone();
        async move {
            let Some(s) = w.upgrade() else { return };
            if let Some(l) = s.client.latest_events().await { let _ = l.listen_to_room(room.room_id()).await; }
            // the account's own rules decide: a muted room stays quiet. An edit is not news.
            if !s.live.load(Ordering::Relaxed) || ev.sender == s.me || !rules.iter().any(|a| a.should_notify()) || matches!(ev.content.relates_to, Some(Relation::Replacement(_))) { return; }
            let who = member(&room, &ev.sender).await;
            let name = room_name(&room).await;
            s.out.send(Ev::New { room: room.room_id().to_string(), name, who, text: one_line(&body(&ev.content.msgtype)) });
        }
    });
    let w = Arc::downgrade(s);
    s.client.add_event_handler(move |ev: ToDeviceKeyVerificationRequestEvent| {
        let w = w.clone();
        async move {
            let Some(s) = w.upgrade() else { return };
            if ev.sender != s.me { return; }
            let Some(r) = s.client.encryption().get_verification_request(&ev.sender, &ev.content.transaction_id).await else { return };
            let busy = { let mut st = s.st.lock().unwrap(); let busy = st.request.as_ref().is_some_and(|r| !r.is_done() && !r.is_cancelled()); if !busy { (st.request, st.sas) = (Some(r.clone()), None); } busy };
            if busy { return; }
            s.out.send(Ev::Check(Check::Asked));
            s.go(follow(s.clone(), r));
        }
    });
}

// ------------------------------------------------------------------------------------- the lists
async fn room_name(r: &MxRoom) -> String {
    // a chat with one person has that person's name, also before they have joined
    if r.name().is_none() {
        let t = r.direct_targets();
        if t.len() == 1 && let Some(u) = t.iter().next().and_then(|t| t.as_user_id()) { return member(r, u).await; }
    }
    let n = match r.cached_display_name() { Some(n) => Some(n), None => r.display_name().await.ok() };
    n.map_or_else(|| r.room_id().to_string(), |n| one_line(&n.to_string()))
}
async fn member(r: &MxRoom, u: &UserId) -> String {
    r.get_member_no_sync(u).await.ok().flatten().map_or_else(|| u.localpart().to_string(), |m| if m.name_ambiguous() { format!("{} {u}", one_line(m.name())) } else { one_line(m.name()) })
}
fn is_club(r: &MxRoom) -> bool { let c = club(); !c.is_empty() && (r.canonical_alias().is_some_and(|a| a == c) || r.alt_aliases().iter().any(|a| *a == c)) }
async fn push_rooms(s: &Arc<S>) {
    let mut v = vec![];
    for r in s.client.rooms() {
        let invite = r.state() == RoomState::Invited;
        if !invite && r.state() == RoomState::Joined && is_club(&r) { s.out.send(Ev::InClub); }
        if r.is_space() || !invite && r.state() != RoomState::Joined { continue; }
        let mut o = Room { id: r.room_id().to_string(), name: room_name(&r).await, dm: r.is_direct().await.unwrap_or(false), invite, open: !invite && !r.encryption_state().is_encrypted(), ..Default::default() };
        let mut at = r.latest_event_timestamp().map_or(0, |t| u64::from(t.0));
        if invite {
            let who = match r.invite_details().await { Ok(i) => i.inviter.map_or_else(|| i.inviter_id.to_string(), |m| m.name().to_string()), _ => "Someone".into() };
            o.last = format!("{} invites you", one_line(&who));
            at = u64::MAX;
        } else {
            let c = r.unread_notification_counts();
            o.unread = r.num_unread_notifications().max(c.notification_count) as u32;
            o.mention = r.num_unread_mentions().max(c.highlight_count) > 0;
            if let matrix_sdk::latest_events::LatestEventValue::Remote(e) = r.latest_event() {
                if let Some((_, who, text)) = line(&e) {
                    let who = if who == s.me { "you".into() } else { member(&r, &who).await };
                    o.last = if o.dm && who != "you" { one_line(&text) } else { format!("{who}: {}", one_line(&text)) };
                }
                o.time = when(at);
            }
        }
        v.push((at, o));
    }
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    s.out.send(Ev::Rooms(v.into_iter().map(|x| x.1).collect()));
}

async fn push_chat(s: &Arc<S>) {
    let Some(room) = s.open_room() else { return };
    let id = room.room_id().to_owned();
    let Some(cache) = s.client.event_cache() else { return };
    let Ok((c, _keep)) = cache.room(&id).await else { return };
    let events = c.events().await.unwrap_or_default();
    let mut msgs: Vec<Msg> = vec![];
    let mut names: HashMap<OwnedUserId, String> = HashMap::new();
    let mut last = None;
    let mut writers: HashMap<String, OwnedUserId> = HashMap::new();
    let secret = room.encryption_state().is_encrypted();
    for e in &events {
        if let Some(i) = e.event_id() { last = Some(i.to_owned()); }
        let bare = secret && matches!(e.kind, TimelineEventKind::PlainText { .. });
        if let Some((target, by, text)) = edit(e) {
            // only the writer may change a message, and an encrypted one only with an encrypted edit
            if !bare && writers.get(target.as_str()) == Some(&by) && let Some(m) = msgs.iter_mut().find(|m| m.id == target.as_str()) { m.text = format!("{} (edited)", screen(&text)); }
            continue;
        }
        let Some((eid, who, mut text)) = line(e) else { continue };
        if bare { text.push_str(" (not encrypted)"); }
        writers.insert(eid.clone(), who.clone());
        if !names.contains_key(&who) { let n = member(&room, &who).await; names.insert(who.clone(), n); }
        let mine = who == s.me;
        msgs.push(Msg { id: eid, who: if mine { "you".into() } else { names[&who].clone() }, time: when(e.timestamp().map_or(0, |t| u64::from(t.0))), text: screen(&text), mine, sent: Sent::Yes });
    }
    if msgs.len() > SHOWN { msgs.drain(..msgs.len() - SHOWN); }
    let (typing, start, read) = {
        let mut st = s.st.lock().unwrap();
        // the person may have moved on while we were reading
        if st.open.as_ref() != Some(&id) { return; }
        if let Some(p) = st.pending.get_mut(&id) {
            p.retain(|p| p.id.as_ref().is_none_or(|i| !msgs.iter().any(|m| m.id == i.as_str())));
            for p in p { msgs.push(Msg { id: p.txn.to_string(), who: "you".into(), time: p.time.clone(), text: screen(&p.text), mine: true, sent: if p.failed { Sent::Failed } else if p.id.is_some() { Sent::Yes } else { Sent::Sending } }); }
        }
        let read = if last != st.read { st.read = last.clone(); last } else { None };
        (st.typing.first().cloned(), st.start, read)
    };
    let typing = match typing { Some(u) => member(&room, &u).await, None => String::new() };
    s.out.send(Ev::Chat { room: id.to_string(), msgs, typing, start });
    if let Some(e) = read && s.live.load(Ordering::Relaxed) { s.go(async move { let _ = room.send_single_receipt(ReceiptType::Read, ReceiptThread::Unthreaded, e).await; }); }
}

/// A message as (id, sender, text), or None for everything we don't show.
fn line(e: &TimelineEvent) -> Option<(String, OwnedUserId, String)> {
    let id = e.event_id()?.to_string();
    if let TimelineEventKind::UnableToDecrypt { utd_info, .. } = &e.kind {
        return Some((id, e.sender()?, match utd_info.reason {
            UnableToDecryptReason::SenderIdentityNotTrusted(_) => "[hidden: sent from a device its owner hasn't confirmed]",
            UnableToDecryptReason::MismatchedIdentityKeys => "[hidden: the sender's keys don't match]",
            _ => "[locked: the key isn't here yet]",
        }.into()));
    }
    let AnySyncTimelineEvent::MessageLike(m) = e.raw().deserialize().ok()? else { return None };
    let who = m.sender().to_owned();
    Some((id, who, match m {
        AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(o)) => if matches!(o.content.relates_to, Some(Relation::Replacement(_))) { return None } else { body(&o.content.msgtype) },
        AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Redacted(_)) => "[deleted]".into(),
        AnySyncMessageLikeEvent::Sticker(_) => "[sticker]".into(),
        AnySyncMessageLikeEvent::RoomEncrypted(SyncMessageLikeEvent::Redacted(_)) => "[deleted]".into(),
        _ => return None,
    }))
}
fn edit(e: &TimelineEvent) -> Option<(OwnedEventId, OwnedUserId, String)> {
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(o))) = e.raw().deserialize().ok()? else { return None };
    if let Some(Relation::Replacement(r)) = o.content.relates_to { Some((r.event_id, o.sender, body(&r.new_content.msgtype))) } else { None }
}
fn body(m: &MessageType) -> String {
    match m {
        MessageType::Text(t) => {
            // an old-style reply quotes the other message first: "> <@who> text", then a blank line
            let b = t.body.as_str();
            if b.starts_with("> <") && let Some((_, r)) = b.split_once("\n\n") { r.into() } else { b.into() }
        }
        MessageType::Notice(t) => t.body.clone(),
        MessageType::ServerNotice(t) => t.body.clone(),
        MessageType::Emote(t) => format!("* {}", t.body),
        MessageType::Image(_) => "[photo]".into(),
        MessageType::Video(_) => "[video]".into(),
        MessageType::Audio(_) => "[voice or music]".into(),
        MessageType::File(f) => format!("[file: {}]", f.body),
        MessageType::Location(_) => "[place]".into(),
        _ => "[can't show this here]".into(),
    }
}
/// Emoji become words, because the pixel fonts have none; control characters go.
fn screen(s: &str) -> String {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    let (mut o, mut i) = (String::with_capacity(s.len()), 0);
    while i < c.len() {
        let (at, ch) = c[i];
        // the longest emoji that starts here: flags and families are several characters
        let hit = if (ch as u32) < 0xA9 { None } else { (1..=10.min(c.len() - i)).rev().find_map(|n| { let end = c.get(i + n).map_or(s.len(), |x| x.0); emojis::get(&s[at..end]).map(|e| (n, e)) }) };
        if let Some((n, e)) = hit { for x in [":", e.name(), ":"] { o.push_str(x); } i += n; continue; }
        if ch == '\n' || !(ch.is_control() || matches!(ch, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')) { o.push(ch); }
        i += 1;
    }
    o
}
fn one_line(s: &str) -> String { screen(s).split_whitespace().collect::<Vec<_>>().join(" ") }
/// 22:41 today, Mon this week, 3 Dec before that.
fn when(ms: u64) -> String {
    if ms == 0 || ms == u64::MAX { return String::new(); }
    // SAFETY: plain libc time calls on our own values.
    unsafe {
        let (now, t) = (libc::time(std::ptr::null_mut()), (ms / 1000) as _);
        let (mut a, mut b): (libc::tm, libc::tm) = (std::mem::zeroed(), std::mem::zeroed());
        libc::localtime_r(&now, &mut a);
        libc::localtime_r(&t, &mut b);
        if (a.tm_year, a.tm_yday) == (b.tm_year, b.tm_yday) { return format!("{:02}:{:02}", b.tm_hour, b.tm_min); }
        if now - t < 6 * 86400 { return ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][b.tm_wday as usize % 7].into(); }
        format!("{} {}", b.tm_mday, ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][b.tm_mon as usize % 12])
    }
}
fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64 }

// ------------------------------------------------------------------------------------- wishes
fn act(s: &Arc<S>, a: Act) {
    let t = s.clone();
    match a {
        Act::Open(id) => {
            let Ok(id) = RoomId::parse(&id) else { return };
            { let mut st = s.st.lock().unwrap(); (st.open, st.watch, st.typing, st.start, st.read, st.changed) = (Some(id.clone()), None, vec![], false, None, None); }
            { let (t, id) = (t.clone(), id.clone()); s.go(async move { guard_keys(t, id).await }); }
            s.go(async move {
                push_chat(&t).await;
                let (Some(room), Some(cache)) = (t.client.get_room(&id), t.client.event_cache()) else { return };
                let Ok((c, keep)) = cache.room(&id).await else { return };
                let sub = c.subscribe().await.ok();
                let (guard, mut typing) = room.subscribe_to_typing_notifications();
                { let mut st = t.st.lock().unwrap(); if st.open.as_ref() != Some(&id) { return; } st.watch = Some(Box::new((sub, guard, keep))); }
                if c.events().await.map_or(0, |e| e.len()) < 20 { older(&t, &id).await; } else { t.kick.notify_one(); }
                while let Ok(who) = typing.recv().await {
                    { let mut st = t.st.lock().unwrap(); if st.open.as_ref() != Some(&id) { return; } st.typing = who; }
                    t.kick.notify_one();
                }
            });
        }
        Act::Close => { let mut st = s.st.lock().unwrap(); (st.open, st.watch, st.typing) = (None, None, vec![]); drop(st); s.kick.notify_one(); }
        Act::Older => { let Some(r) = s.open_room() else { return }; s.go(async move { older(&t, r.room_id()).await }); }
        Act::Send(text) => {
            let Some(r) = s.open_room() else { return };
            let txn = TransactionId::new();
            s.st.lock().unwrap().pending.entry(r.room_id().to_owned()).or_default().push(Pending { txn: txn.clone(), text, id: None, failed: false, time: when(now()) });
            s.kick.notify_one();
            s.go(send(t, r, txn));
        }
        Act::Resend => {
            let Some(r) = s.open_room() else { return };
            let again: Vec<_> = s.st.lock().unwrap().pending.get_mut(r.room_id()).into_iter().flatten().filter(|p| p.failed).map(|p| { p.failed = false; p.txn.clone() }).collect();
            s.kick.notify_one();
            s.go(async move { for x in again { send(t.clone(), r.clone(), x).await; } });
        }
        Act::Typing => { let Some(r) = s.open_room() else { return }; s.go(async move { let _ = r.typing_notice(true).await; }); }
        Act::Accept(id) => s.go(async move {
            let Some(r) = RoomId::parse(&id).ok().and_then(|i| t.client.get_room(&i)) else { return };
            match r.join().await { Ok(_) => arrive(&t, r.room_id()).await, Err(e) => t.out.note("Couldn't join", plain(&e), true) }
        }),
        Act::Decline(id) => s.go(async move {
            let Some(r) = RoomId::parse(&id).ok().and_then(|i| t.client.get_room(&i)) else { return };
            if let Err(e) = r.leave().await { t.out.note("Couldn't decline", plain(&e), true); }
            t.kick.notify_one();
        }),
        Act::Start(name) => s.go(async move { start(&t, &name).await }),
        Act::Trust(id) => s.go(async move {
            let Ok(u) = UserId::parse(&id) else { return };
            let done = match t.client.encryption().get_user_identity(&u).await {
                Ok(Some(i)) => if i.has_verification_violation() { i.withdraw_verification().await.is_ok() && i.pin().await.is_ok() } else { i.pin().await.is_ok() },
                _ => false,
            };
            if !done { return t.out.note("Not saved", "Try again in a moment.", true); }
            if let Some(c) = &mut t.st.lock().unwrap().changed { c.remove(&u); }
            t.kick.notify_one();
        }),
        Act::CheckStart => s.go(async move {
            let e = t.client.encryption();
            let fail = |w: &str| t.out.send(Ev::Check(Check::Failed(w.into())));
            let Ok(Some(me)) = e.request_user_identity(&t.me).await else { return fail("There is no other device to check with.") };
            // the question goes only to devices that are confirmed themselves
            let own = t.client.device_id().map(|d| d.to_owned());
            if let Ok(d) = e.get_user_devices(&t.me).await && !d.devices().any(|d| Some(d.device_id()) != own.as_deref() && d.is_cross_signed_by_owner()) {
                return fail("None of your other devices is confirmed.");
            }
            match me.request_verification().await {
                Ok(r) => { { let mut st = t.st.lock().unwrap(); (st.request, st.sas) = (Some(r.clone()), None); } t.out.send(Ev::Check(Check::Waiting)); follow(t.clone(), r).await }
                Err(_) => fail(NO_SERVER),
            }
        }),
        Act::CheckAccept => { let r = s.st.lock().unwrap().request.clone(); if let Some(r) = r { s.go(async move { if r.accept().await.is_err() { t.out.send(Ev::Check(Check::Failed(NO_SERVER.into()))); } }); } }
        Act::CheckYes => { let v = s.st.lock().unwrap().sas.clone(); if let Some(v) = v { s.go(async move { if v.confirm().await.is_err() { t.out.send(Ev::Check(Check::Failed(NO_SERVER.into()))); } }); } }
        Act::CheckNo => {
            let (r, v) = { let mut st = s.st.lock().unwrap(); (st.request.take(), st.sas.take()) };
            s.go(async move {
                if let Some(v) = v { let _ = if matches!(v.state(), SasState::KeysExchanged { .. }) { v.mismatch().await } else { v.cancel().await }; }
                else if let Some(r) = r { let _ = r.cancel().await; }
            });
        }
        Act::Recover(key) => s.go(async move {
            match t.client.encryption().recovery().recover(&key).await {
                Ok(()) => t.out.note("Unlocked", "Your old messages open as you read them.", false),
                Err(_) => t.out.note("That didn't work", "Check the key for a typo, and the Wi-Fi.", true),
            }
        }),
        Act::Retry | Act::Login { .. } | Act::SignOut => {}
    }
}
async fn older(s: &Arc<S>, id: &RoomId) {
    let Some(cache) = s.client.event_cache() else { return };
    let Ok((c, _keep)) = cache.room(id).await else { return };
    let r = c.pagination().run_backwards_once(30).await;
    { let mut st = s.st.lock().unwrap(); if st.open.as_deref() == Some(id) && let Ok(r) = r { st.start = r.reached_start; } }
    s.kick.notify_one();
}
/// Watches the open room for people whose keys changed, and asks before anything more is sent.
async fn guard_keys(s: Arc<S>, id: OwnedRoomId) {
    let Some(r) = s.client.get_room(&id) else { return };
    if !r.encryption_state().is_encrypted() { return; }
    let Ok(st) = r.subscribe_to_identity_status_changes().await else { return };
    let mut st = std::pin::pin!(st);
    let mut first = true;
    loop {
        // it speaks at once if someone's keys changed, and stays silent if all is well
        let news = if std::mem::take(&mut first) { tokio::time::timeout(Duration::from_millis(700), st.next()).await.unwrap_or(Some(vec![])) } else { st.next().await };
        let Some(news) = news else { return };
        let mut ask = None;
        {
            let mut g = s.st.lock().unwrap();
            if g.open.as_ref() != Some(&id) { return; }
            let set = g.changed.get_or_insert_default();
            for c in news {
                if matches!(c.changed_to, IdentityState::PinViolation | IdentityState::VerificationViolation) { if set.insert(c.user_id.clone()) { ask = Some(c.user_id); } } else { set.remove(&c.user_id); }
            }
        }
        if let Some(u) = ask { ask_keys(&s, &r, &u).await; }
    }
}
async fn ask_keys(s: &S, r: &MxRoom, u: &UserId) { s.out.send(Ev::Check(Check::Changed { id: u.to_string(), name: member(r, u).await })); }
/// Why an encrypted message must not go out now.
async fn unsafe_to_send(s: &S, r: &MxRoom) -> Option<(&'static str, &'static str)> {
    if !r.encryption_state().is_encrypted() { return None; }
    if s.client.encryption().verification_state().get() != VerificationState::Verified { return Some(("Not sent yet", "First, in the menu: Check with my other device")); }
    for _ in 0..50 {
        let who = s.st.lock().unwrap().changed.as_ref().map(|c| c.iter().next().cloned());
        match who {
            Some(None) => return None,
            Some(Some(u)) => { ask_keys(s, r, &u).await; return Some(("Not sent", "Someone's keys changed.")); }
            None => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
    Some(("Not sent", "Couldn't check everyone's keys. Try again."))
}
async fn send(s: Arc<S>, r: MxRoom, txn: OwnedTransactionId) {
    let find = |f: &mut dyn FnMut(&mut Pending)| if let Some(p) = s.st.lock().unwrap().pending.get_mut(r.room_id()).and_then(|v| v.iter_mut().find(|p| p.txn == txn)) { f(p) };
    let mut text = String::new();
    find(&mut |p| text = p.text.clone());
    if text.is_empty() { return; }
    let _ = r.typing_notice(false).await;
    if let Some((a, b)) = unsafe_to_send(&s, &r).await {
        find(&mut |p| p.failed = true);
        s.kick.notify_one();
        return s.out.note(a, b, true);
    }
    let x = r.send(RoomMessageEventContent::text_plain(text)).with_transaction_id(txn.clone()).await;
    find(&mut |p| match &x { Ok(o) => p.id = Some(o.response.event_id.clone()), Err(_) => p.failed = true });
    if x.is_err() { s.out.note("Not sent", "Press Enter in the chat to try again.", true); }
    s.kick.notify_one();
}
/// A room was joined or made: wait until the server tells us about it, then open it.
async fn arrive(s: &Arc<S>, id: &RoomId) {
    seen(s, id).await;
    // a space is only a folder: go on to its first room
    let id = match s.client.get_room(id) {
        Some(r) if r.is_space() => match enter(s, &r).await { Some(id) => id, None => { push_rooms(s).await; return s.out.note("Joined", "This space has no open rooms yet.", true) } },
        _ => id.to_owned(),
    };
    push_rooms(s).await;
    s.out.send(Ev::Started(id.to_string()));
}
/// Joining answers at once, but what was joined (a room or a space, its name) comes with the next sync.
async fn seen(s: &Arc<S>, id: &RoomId) {
    let _ = tokio::time::timeout(Duration::from_secs(10), async { while s.client.get_room(id).is_none_or(|r| r.state() != RoomState::Joined || r.create_content().is_none()) { tokio::time::sleep(Duration::from_millis(100)).await; } }).await;
}
/// Joins the public rooms of the CPZ space, or only the first one of any other. Gives back the first.
async fn enter(s: &Arc<S>, space: &MxRoom) -> Option<OwnedRoomId> {
    let mut q = hierarchy::Request::new(space.room_id().to_owned());
    (q.max_depth, q.limit) = (Some(1u32.into()), Some(20u32.into()));
    let list = s.client.send(q).await.ok()?.rooms;
    // which servers know each room: its id alone doesn't say
    let via: HashMap<_, _> = list.iter().filter(|c| c.summary.room_id == space.room_id()).flat_map(|c| &c.children_state).filter_map(|e| e.deserialize().ok()).map(|e| (e.state_key, e.content.via)).collect();
    let (mut first, mut left) = (None, if is_club(space) { 10 } else { 1 });
    for r in list.into_iter().map(|c| c.summary) {
        if left == 0 { break; }
        let public = matches!(r.join_rule, JoinRuleSummary::Public | JoinRuleSummary::Restricted(_) | JoinRuleSummary::KnockRestricted(_));
        if r.room_id == space.room_id() || r.room_type.is_some() || !public { continue; }
        let joined = s.client.get_room(&r.room_id).is_some_and(|x| x.state() == RoomState::Joined);
        let ok = joined || s.client.join_room_by_id_or_alias((&*r.room_id).into(), via.get(&r.room_id).map_or(&[], |v| &v[..])).await.is_ok();
        if !ok { continue; }
        left -= 1;
        if first.is_none() { first = Some(r.room_id); }
    }
    seen(s, first.as_ref()?).await;
    first
}
async fn start(s: &Arc<S>, name: &str) {
    let r = if name.starts_with('@') {
        let Ok(u) = UserId::parse(name) else { return s.out.note("Not a full name", "It looks like @name:server.org", true) };
        match s.client.get_dm_room(&u) { Some(r) => Ok(r), None => s.client.create_dm(&u).await }
    } else {
        let Ok(a) = <&RoomOrAliasId>::try_from(name) else { return s.out.note("Not a full name", "It looks like @name:server.org or #room:server.org", true) };
        s.client.join_room_by_id_or_alias(a, &[]).await
    };
    match r { Ok(r) => arrive(s, r.room_id()).await, Err(e) => s.out.note("Couldn't open it", plain(&e), true) }
}

// ------------------------------------------------------------------------------------- comparing words
/// The present state, then every change.
fn from_now<T>(now: T, later: impl Stream<Item = T>) -> impl Stream<Item = T> { futures_util::stream::once(async { now }).chain(later) }

async fn follow(s: Arc<S>, r: VerificationRequest) {
    let later = r.changes();
    let mut ch = std::pin::pin!(from_now(r.state(), later));
    let (mut ready, mut started) = (false, false);
    let mut now: Option<tokio::task::JoinHandle<()>> = None;
    loop {
        // the one who asked starts. If the other app leaves that to us, step in after a while:
        // two starts at once would cross each other.
        let x = tokio::select! {
            x = ch.next() => match x { Some(x) => x, None => return },
            _ = tokio::time::sleep(Duration::from_secs(5)), if ready && !started => { started = true; let _ = r.start_sas().await; continue; }
        };
        match x {
            VerificationRequestState::Ready { .. } => { ready = true; if r.we_started() && !started { started = true; let _ = r.start_sas().await; } }
            VerificationRequestState::Transitioned { verification: Verification::SasV1(v) } => {
                started = true;
                // a second start replaces the first
                if let Some(t) = now.take() { t.abort(); }
                let t = tokio::spawn(words(s.clone(), v));
                s.tasks.lock().unwrap().push(t.abort_handle());
                now = Some(t);
            }
            VerificationRequestState::Done => return,
            VerificationRequestState::Cancelled(c) => return stopped(&s, why(&c)),
            _ => {}
        }
    }
}
fn why(c: &matrix_sdk::encryption::verification::CancelInfo) -> &str {
    match c.cancel_code().as_str() {
        "m.mismatched_sas" => "The emoji were not the same.",
        "m.user" => "The other device said no.",
        "m.timeout" => "It took too long. Try again.",
        "m.accepted" => "Another device answered.",
        _ => c.reason(),
    }
}
fn stopped(s: &S, why: &str) {
    // when we said no ourselves, the page is gone already
    if s.st.lock().unwrap().request.take().is_some() { s.out.send(Ev::Check(Check::Failed(why.into()))); }
}
async fn words(s: Arc<S>, v: SasVerification) {
    s.st.lock().unwrap().sas = Some(v.clone());
    let later = v.changes();
    if !v.we_started() && v.accept().await.is_err() { return stopped(&s, NO_SERVER); }
    let mut ch = std::pin::pin!(from_now(v.state(), later));
    let mut shown = false;
    while let Some(x) = ch.next().await {
        match x {
            SasState::KeysExchanged { emojis, decimals: (a, b, c) } if !shown => {
                shown = true;
                let w = emojis.map_or_else(|| vec![a.to_string(), b.to_string(), c.to_string()], |e| e.emojis.iter().map(|e| e.description.to_string()).collect());
                s.out.send(Ev::Check(Check::Words(w)));
            }
            SasState::Done { .. } => { { let mut st = s.st.lock().unwrap(); (st.request, st.sas) = (None, None); } return s.out.send(Ev::Check(Check::Done)); }
            SasState::Cancelled(c) => return stopped(&s, why(&c)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emoji_are_words() {
        assert_eq!(screen("ok 👍 你好\u{7}"), "ok :thumbs up: 你好");
        assert_eq!(screen("❤️🇹🇼"), ":red heart::flag: Taiwan:");
        assert_eq!(one_line("a\n\n b"), "a b");
        assert_eq!(one_line("pay\u{202E}gnp.exe"), "paygnp.exe");
    }
    #[test]
    fn hex_comes_back() { assert_eq!(unhex(&hex(&[0, 15, 255])).unwrap(), [0, 15, 255]); }
}
