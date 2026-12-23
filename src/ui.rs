//! The screens. Nothing here knows about the device or the network: keys, news and time go in, a
//! picture and wishes come out. Motion is springs and one wipe; when nothing moves, `moving` is
//! false and the app sleeps.

use crate::{gfx::*, model::*};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key { Up, Down, Left, Right, Enter, Esc, Back, Tab, Char(char) }
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Snd { Move = 0, Open, Back, Ok, Error, Msg }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page { Connect, Login, Verify, Recover, Rooms, Invite, New, Chat, Menu, Credits, Offline, Club }

/// Critically damped: quick, and never overshoots.
#[derive(Clone, Copy, Default)]
struct Spring { x: f32, v: f32, to: f32 }
impl Spring {
    fn at(x: f32) -> Spring { Spring { x, v: 0.0, to: x } }
    fn step(&mut self, dt: f32, w: f32) {
        let (d, e) = (self.x - self.to, (-w * dt).exp());
        let k = self.v + w * d;
        self.x = self.to + (d + k * dt) * e;
        self.v = (self.v - w * k * dt) * e;
        if (self.x - self.to).abs() < 0.4 && self.v.abs() < 12.0 { (self.x, self.v) = (self.to, 0.0); }
    }
    fn moving(&self) -> bool { self.x != self.to }
    fn px(&self) -> i32 { self.x.round() as i32 }
}

struct Toast { title: String, right: String, text: String, room: Option<String> }

const LIST_Y: i32 = 21;
const ROW: i32 = 26;
const ROWS: i32 = 5;
const CHAT_TOP: i32 = 19;
const CHAT_END: i32 = 147;
const WIPE: f32 = 0.26;
const DECODE: f32 = 0.32;
/// The falling code stops after this long, however slow the server is.
const RAIN: f32 = 10.0;
const HIDDEN: f32 = -48.0;
const SYMBOLS: &str = "0123456789<>/\\|=+*#%&{}[]αβγδελπσφωЖФЮЯИЦЩ§¤¥£÷×¬";
const MENU: [&str; 6] = ["Sounds", "Check with my other device", "Use my recovery key", "Credits", "Sign out", "Quit"];
const STEP: i32 = 21;

pub struct Ui {
    f: Fonts,
    pub cv: Canvas,
    old: Canvas,
    sym: Vec<char>,
    pub page: Page,
    pub quit: bool,
    pub clock: String,
    pub sound_on: bool,
    pub club: String,       // the space to suggest
    pub club_asked: bool,   // once is enough
    pub sounds: Vec<Snd>,
    pub acts: Vec<Act>,
    t: f32,
    since: f32,          // seconds on this page
    wipe: Option<(f32, bool)>,
    stage: u8,
    ready: bool,
    online: bool,
    verified: bool,
    me: String,
    // the list
    rooms: Vec<Room>,
    sel: String,         // the chosen room's id: rooms change places
    search: Option<String>,
    bar: Spring,
    scroll: Spring,
    // the chat
    room: Room,
    chat: Vec<Msg>,
    lay: Vec<(Vec<String>, i32, bool)>,
    typing: String,
    start: bool,         // the chat's first message is here
    asked_older: bool,
    input: String,
    typed: f32,          // when we last told the others that we type
    push: Spring,
    back_scroll: Spring,
    // forms
    field: usize,
    fields: [String; 3],
    show_pass: bool,
    focus: Spring,
    error: String,
    line: String,
    busy: bool,
    menu: usize,
    view: usize,         // the credits' page
    menu_bar: Spring,
    sure: bool,
    yes: bool,           // which of no and yes is chosen
    check: Check,
    toast: Option<Toast>,
    drop: Spring,
    toast_left: f32,
    dirty: bool,
}

/// Breaks text into lines of `n` cells: at spaces if it can, anywhere in Chinese.
fn wrap(f: &Font, s: &str, n: i32) -> Vec<String> {
    let mut out = vec![];
    for para in s.split('\n') {
        let (mut line, mut w, mut brk) = (String::new(), 0, None);
        for c in para.chars() {
            let k = f.cells(c);
            if w + k > n {
                let rest = match brk { Some(b) if c != ' ' => { let r = line.split_off(b); line.truncate(line.trim_end().len()); r } _ => String::new() };
                out.push(std::mem::replace(&mut line, rest));
                (w, brk) = (line.chars().map(|c| f.cells(c)).sum(), None);
                if c == ' ' { continue; }
            }
            line.push(c);
            w += k;
            if c == ' ' || k == 2 { brk = Some(line.len()); }
        }
        out.push(line);
    }
    out
}
/// The start of `s` that fits in `n` cells.
fn cut(f: &Font, s: &str, n: i32) -> String {
    if s.chars().map(|c| f.cells(c)).sum::<i32>() <= n { return s.into(); }
    let (mut o, mut w) = (String::new(), 0);
    for c in s.chars() { w += f.cells(c); if w > n - 1 { break; } o.push(c); }
    o + "…"
}
/// The end of `s` that fits, for a line being typed.
fn tail(s: &str, n: usize) -> String { let l = s.chars().count(); s.chars().skip(l.saturating_sub(n)).collect() }
fn rnd(n: i32) -> u32 { let mut x = (n as u32).wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995; x ^= x >> 15; x = x.wrapping_mul(0x85eb_ca6b); x ^ x >> 13 }

impl Default for Ui { fn default() -> Self { Self::new() } }

impl Ui {
    pub fn new() -> Ui {
        let f = Fonts::load();
        let sym = SYMBOLS.chars().filter(|&c| f.m.has(c)).collect();
        Ui {
            f, sym, cv: Canvas::new(), old: Canvas::new(), page: Page::Connect, quit: false, clock: "22:41".into(), sound_on: true, club: CLUB.into(), club_asked: false, sounds: vec![], acts: vec![],
            t: 0.0, since: 0.0, wipe: None, stage: 0, ready: false, online: true, verified: false, me: String::new(),
            rooms: vec![], sel: String::new(), search: None, bar: Spring::at(0.0), scroll: Spring::at(0.0),
            room: Room::default(), chat: vec![], lay: vec![], typing: String::new(), start: false, asked_older: false, input: String::new(), typed: -99.0,
            push: Spring::at(0.0), back_scroll: Spring::at(0.0),
            field: 0, fields: ["matrix.org".into(), String::new(), String::new()], show_pass: false, focus: Spring::at(0.0), error: String::new(), line: String::new(), busy: false,
            menu: 0, view: 0, menu_bar: Spring::at(0.0), sure: false, yes: true, check: Check::Waiting,
            toast: None, drop: Spring::at(HIDDEN), toast_left: 0.0, dirty: true,
        }
    }
    fn play(&mut self, s: Snd) { if self.sound_on { self.sounds.push(s); } }
    fn go(&mut self, p: Page, s: Snd) {
        // starting up is silent, whatever page it ends on
        if self.page != Page::Connect { self.play(s); }
        self.old.clone_from(&self.cv);
        self.wipe = Some((0.0, s != Snd::Back));
        (self.page, self.since, self.sure, self.busy, self.yes) = (p, 0.0, false, false, true);
    }
    fn home(&mut self, s: Snd) {
        if self.page == Page::Chat { self.acts.push(Act::Close); }
        self.aim(true);
        self.go(Page::Rooms, s);
    }
    fn tell(&mut self, title: &str, right: &str, text: &str, room: Option<String>) {
        self.toast = Some(Toast { title: title.into(), right: right.into(), text: text.into(), room });
        (self.drop.to, self.toast_left) = (0.0, 4.0);
    }

    // ---------------------------------------------------------------------------------- news
    pub fn ev(&mut self, e: Ev) {
        self.dirty = true;
        match e {
            Ev::SignedOut(why) => {
                (self.ready, self.rooms, self.chat, self.lay) = (false, vec![], vec![], vec![]);
                self.fields[2].clear();
                let bad = !why.is_empty();
                self.error = why;
                if self.page != Page::Login { self.go(Page::Login, if bad { Snd::Error } else { Snd::Back }); }
            }
            Ev::Stage(n) => { self.stage = n; if !self.ready && self.page != Page::Connect { self.go(Page::Connect, Snd::Open); } }
            Ev::Ready { me } => { (self.ready, self.me) = (true, me); if matches!(self.page, Page::Connect | Page::Offline | Page::Login) { self.home(Snd::Ok); } }
            Ev::Rooms(new) => {
                if self.ready && let Some(r) = new.iter().find(|r| r.invite && !self.rooms.iter().any(|o| o.id == r.id)) {
                    let (id, name, last) = (r.id.clone(), r.name.clone(), r.last.clone());
                    self.tell("Invite", &name, &last, Some(id));
                    self.play(Snd::Msg);
                }
                // the chosen room keeps its place on the screen when others jump ahead of it
                self.rooms = new;
                if let Some(r) = self.rooms.iter().find(|r| r.id == self.room.id) { self.room = r.clone(); }
                self.aim(self.page != Page::Rooms);
            }
            Ev::Chat { room, msgs, typing, start } => {
                if room != self.room.id { return; }
                let before = self.chat_height();
                let fresh = !self.chat.is_empty() && msgs.last().map(|m| &m.id) != self.chat.last().map(|m| &m.id);
                (self.chat, self.typing, self.start, self.asked_older) = (msgs, typing, start, false);
                self.relay();
                // a new message slides the others up; older ones just appear above
                if fresh && self.back_scroll.to == 0.0 { self.push = Spring { x: self.push.x + (self.chat_height() - before).clamp(0, 90) as f32, v: 0.0, to: 0.0 }; }
            }
            Ev::New { room, name, who, text } => {
                self.play(Snd::Msg);
                // nothing may cover the emoji check; the list shows the message afterwards
                if self.page != Page::Verify && (self.page != Page::Chat || self.room.id != room) { let right = if who == name { String::new() } else { name }; self.tell(&who, &right, &text, Some(room)); }
            }
            Ev::Online(on) => {
                if on == self.online { return; }
                self.online = on;
                if !on && !self.ready && self.page == Page::Connect { self.go(Page::Offline, Snd::Error); }
            }
            Ev::Verified(v) => self.verified = v,
            // never over an emoji check: sending asks again
            Ev::Check(Check::Changed { .. }) if self.page != Page::Chat => {}
            Ev::Check(c) => {
                (self.toast, self.drop) = (None, Spring::at(HIDDEN));
                let snd = match &c { Check::Words(_) | Check::Asked => Some(Snd::Msg), Check::Done => Some(Snd::Ok), Check::Failed(_) => Some(Snd::Error), _ => None };
                let open = self.page == Page::Verify;
                // a stray Enter must never say that the emoji match
                self.yes = !matches!(c, Check::Words(_) | Check::Changed { .. });
                if !self.yes { self.since = 0.0; }
                self.check = c;
                if matches!(self.check, Check::Changed { .. }) { self.go(Page::Verify, Snd::Error); self.yes = false; return; }
                if !open && self.check == Check::Asked { self.leave(); self.go(Page::Verify, Snd::Msg); } else if open && let Some(s) = snd { self.play(s); }
            }
            Ev::InClub => self.club_asked = true,
            Ev::Started(id) => { self.busy = false; self.open(&id); }
            Ev::Note { title, text, bad } => {
                if self.page == Page::Recover && !bad { self.go(Page::Menu, Snd::Ok); } else { self.play(if bad { Snd::Error } else { Snd::Ok }); }
                self.busy = false;
                self.tell(&title, "", &text, None);
            }
        }
    }
    fn leave(&mut self) { if self.page == Page::Chat { self.acts.push(Act::Close); } }
    fn open(&mut self, id: &str) {
        let r = self.rooms.iter().find(|r| r.id == id).cloned().unwrap_or(Room { id: id.into(), name: id.into(), ..Default::default() });
        self.sel = r.id.clone();
        self.search = None;
        self.leave();
        if r.invite { self.room = r; self.go(Page::Invite, Snd::Open); return; }
        if self.room.id != r.id || self.page != Page::Chat { self.input.clear(); }
        self.room = r;
        (self.chat, self.typing, self.start, self.asked_older) = (vec![], String::new(), false, false);
        self.relay();
        (self.back_scroll, self.push) = (Spring::at(0.0), Spring::at(0.0));
        self.acts.push(Act::Open(id.into()));
        self.go(Page::Chat, Snd::Open);
    }
    fn relay(&mut self) {
        let f = &self.f;
        self.lay = self.chat.iter().enumerate().map(|(i, m)| {
            let named = i == 0 || self.chat[i - 1].who != m.who || self.chat[i - 1].time != m.time || m.sent == Sent::Failed;
            let l = wrap(&f.m, &m.text, 34);
            let h = l.len() as i32 * 14 + 8 + 3 + if named { 13 } else { 0 };
            (l, h, named)
        }).collect();
    }
    fn chat_height(&self) -> i32 { self.lay.iter().map(|x| x.1).sum::<i32>() + if self.typing.is_empty() { 0 } else { 14 } }

    /// Something is moving: draw again at once.
    pub fn moving(&self) -> bool {
        self.wipe.is_some() || self.page == Page::Connect && self.since < RAIN || self.since < DECODE + 0.05
            || matches!(self.page, Page::Verify | Page::Credits) && self.since < 0.8
            || [self.bar, self.scroll, self.focus, self.menu_bar, self.push, self.back_scroll, self.drop].iter().any(Spring::moving)
    }
    /// Nothing moves, but this many seconds from now something will.
    pub fn next(&self) -> Option<f32> {
        let a = self.toast.is_some().then_some(self.toast_left);
        let b = (self.page == Page::Chat && !self.typing.is_empty()).then_some(0.25);
        a.into_iter().chain(b).chain(self.club_due()).reduce(f32::min).map(|x| x.max(0.0))
    }
    /// Seconds until the space is suggested: only on a quiet list, when the device is set up.
    fn club_due(&self) -> Option<f32> {
        let quiet = self.page == Page::Rooms && self.search.is_none() && self.toast.is_none();
        (!self.club_asked && !self.club.is_empty() && quiet && self.ready && self.online && self.verified).then_some(1.5 - self.since)
    }
    pub fn touch(&mut self) { self.dirty = true; }

    // ---------------------------------------------------------------------------------- keys
    fn shown(&self) -> Vec<&Room> {
        let q = self.search.as_deref().unwrap_or("").to_lowercase();
        self.rooms.iter().filter(|r| r.name.to_lowercase().contains(&q)).collect()
    }
    fn at(&self) -> usize { self.shown().iter().position(|r| r.id == self.sel).unwrap_or(0) }
    fn aim(&mut self, jump: bool) {
        let (s, n) = (self.at() as i32, self.shown().len() as i32);
        let first = self.shown().get(s as usize).map(|r| r.id.clone());
        if let Some(id) = first { self.sel = id; }
        let top = self.scroll.to as i32 / ROW;
        self.bar.to = (s * ROW) as f32;
        self.scroll.to = (if s < top + 1 { s - 1 } else if s > top + ROWS - 2 { s - ROWS + 2 } else { top }.clamp(0, (n - ROWS).max(0)) * ROW) as f32;
        if jump { (self.bar, self.scroll) = (Spring::at(self.bar.to), Spring::at(self.scroll.to)); }
    }
    fn login(&mut self) {
        let (server, name) = (self.fields[0].trim().to_string(), self.fields[1].trim().to_string());
        if server.is_empty() || name.is_empty() || self.fields[2].is_empty() {
            self.field = self.fields.iter().position(|f| f.trim().is_empty()).unwrap_or(0);
            self.focus.to = self.field as f32 * 27.0;
            self.error = "This one is still empty.".into();
            self.play(Snd::Error);
            return;
        }
        let pass = std::mem::take(&mut self.fields[2]);
        (self.error, self.stage) = (String::new(), 0);
        self.acts.push(Act::Login { server, name, pass });
        self.go(Page::Connect, Snd::Open);
    }
    pub fn key(&mut self, k: Key) {
        self.dirty = true;
        if k == Key::Tab && self.drop.to == 0.0 && let Some(id) = self.toast.as_ref().and_then(|t| t.room.clone()) && self.ready {
            self.drop.to = HIDDEN;
            return self.open(&id);
        }
        let typing = matches!(self.page, Page::Chat | Page::Login | Page::Recover | Page::New) || self.page == Page::Rooms && self.search.is_some();
        // F X Z C move without Fn, and ; . , / too, wherever letters aren't typed
        let k = match k {
            k if typing => k,
            Key::Char('f' | 'F' | ';') => Key::Up,
            Key::Char('x' | 'X' | '.') => Key::Down,
            Key::Char('z' | 'Z' | ',') => Key::Left,
            Key::Char('c' | 'C' | '/') => Key::Right,
            Key::Char(' ') => Key::Enter,
            k => k,
        };
        // it came by itself: a key meant for the list must not answer it
        if self.page == Page::Club && self.since < 0.5 { return; }
        let choice = matches!(self.page, Page::Invite | Page::Club) && !self.busy || self.page == Page::Verify && matches!(self.check, Check::Asked | Check::Words(_) | Check::Changed { .. });
        if choice && matches!(k, Key::Left | Key::Right) {
            if self.yes != (k == Key::Right) { self.yes = !self.yes; self.play(Snd::Move); }
            return;
        }
        let k = if choice && k == Key::Enter && !self.yes { Key::Char('4') } else { k };
        match self.page {
            Page::Connect => if k == Key::Esc { self.quit = true },
            Page::Login => match k {
                Key::Up | Key::Down => { self.field = (self.field + if k == Key::Down { 1 } else { 3 }) % 4; self.focus.to = self.field as f32 * 27.0; self.play(Snd::Move) }
                Key::Enter if self.field < 2 => { self.field += 1; self.focus.to = self.field as f32 * 27.0; self.play(Snd::Move) }
                Key::Enter => self.login(),
                Key::Tab => self.show_pass = !self.show_pass,
                Key::Back => { if self.field < 3 { self.fields[self.field].pop(); } }
                Key::Char(c) if self.field < 3 && self.fields[self.field].len() < 200 => { self.fields[self.field].push(c); self.error.clear(); }
                Key::Esc => self.quit = true,
                _ => {}
            },
            Page::Verify => match (&self.check, k) {
                (Check::Changed { id, .. }, Key::Enter | Key::Char('8' | 'y')) => { let id = id.clone(); self.acts.push(Act::Trust(id)); self.go(Page::Chat, Snd::Ok) }
                (Check::Changed { .. }, Key::Esc | Key::Char('4' | 'n')) => { self.acts.push(Act::Close); self.home(Snd::Back) }
                (Check::Asked, Key::Enter | Key::Char('8' | 'y')) => { self.acts.push(Act::CheckAccept); self.check = Check::Waiting; self.play(Snd::Open) }
                (Check::Words(_), Key::Enter | Key::Char('8' | 'y')) => { self.acts.push(Act::CheckYes); self.check = Check::Confirming; self.play(Snd::Open) }
                (Check::Done | Check::Failed(_), Key::Enter | Key::Esc | Key::Char('8')) => self.home(Snd::Back),
                (Check::Done | Check::Failed(_), _) => {}
                (_, Key::Esc | Key::Char('4' | 'n')) => { self.acts.push(Act::CheckNo); self.home(Snd::Back) }
                _ => {}
            },
            Page::Rooms => match k {
                Key::Up | Key::Down => {
                    let n = self.shown().len();
                    if n == 0 { return; }
                    let i = (self.at() + if k == Key::Down { 1 } else { n - 1 }) % n;
                    self.sel = self.shown()[i].id.clone();
                    self.aim(false);
                    self.play(Snd::Move);
                }
                Key::Enter | Key::Right => { if let Some(r) = self.shown().get(self.at()) { let id = r.id.clone(); self.open(&id); } }
                Key::Esc if self.search.is_some() => { self.search = None; self.aim(false); self.play(Snd::Back) }
                Key::Back if self.search.is_some() => { self.search.as_mut().unwrap().pop(); self.aim(false) }
                Key::Char(c) if self.search.is_some() => { if self.search.as_ref().unwrap().len() < 40 { self.search.as_mut().unwrap().push(c); } self.aim(false) }
                Key::Char('4') => { self.search = Some(String::new()); self.play(Snd::Open) }
                Key::Char('5') => { self.line.clear(); self.go(Page::New, Snd::Open) }
                Key::Char('8') | Key::Tab => self.go(Page::Menu, Snd::Open),
                Key::Esc => self.quit = true,
                _ => {}
            },
            Page::Invite => match k {
                Key::Enter | Key::Char('8' | 'y') if !self.busy => { self.busy = true; self.acts.push(Act::Accept(self.room.id.clone())); self.play(Snd::Open) }
                Key::Char('4' | 'n') if !self.busy => { self.acts.push(Act::Decline(self.room.id.clone())); self.home(Snd::Back) }
                Key::Esc => self.home(Snd::Back),
                _ => {}
            },
            Page::Club => match k {
                Key::Enter | Key::Char('8' | 'y') if !self.busy => { self.busy = true; let c = self.club.clone(); self.acts.push(Act::Start(c)); self.play(Snd::Open) }
                Key::Char('4' | 'n') if !self.busy => self.home(Snd::Back),
                Key::Esc => self.home(Snd::Back),
                _ => {}
            },
            Page::New | Page::Recover => match k {
                Key::Esc => if self.page == Page::New { self.home(Snd::Back) } else { self.line.clear(); self.go(Page::Menu, Snd::Back) },
                Key::Back => { self.line.pop(); }
                Key::Enter if !self.busy && !self.line.trim().is_empty() => {
                    let s = self.line.trim().to_string();
                    self.busy = true;
                    self.play(Snd::Open);
                    if self.page == Page::New { self.acts.push(Act::Start(s)) } else { self.line.clear(); self.acts.push(Act::Recover(s)) }
                }
                Key::Char(c) if self.line.len() < 200 => self.line.push(c),
                _ => {}
            },
            Page::Menu => match k {
                Key::Up | Key::Down => { let n = MENU.len(); self.menu = (self.menu + if k == Key::Down { 1 } else { n - 1 }) % n; self.menu_bar.to = (self.menu as i32 * STEP) as f32; self.sure = false; self.play(Snd::Move) }
                Key::Enter => match self.menu {
                    0 => { self.sound_on = !self.sound_on; self.play(Snd::Open) }
                    1 => { self.check = Check::Waiting; self.acts.push(Act::CheckStart); self.go(Page::Verify, Snd::Open) }
                    2 => { self.line.clear(); self.go(Page::Recover, Snd::Open) }
                    3 => { self.view = 0; self.go(Page::Credits, Snd::Open) }
                    4 if !self.sure => { self.sure = true; self.play(Snd::Move) }
                    4 => { self.sure = false; self.acts.push(Act::SignOut); self.play(Snd::Open) }
                    _ => self.quit = true,
                },
                Key::Esc => self.home(Snd::Back),
                _ => {}
            },
            Page::Credits => match k {
                Key::Left | Key::Right | Key::Up | Key::Down => { self.view = (self.view + if matches!(k, Key::Right | Key::Down) { 1 } else { 2 }) % 3; self.since = 0.0; self.play(Snd::Move) }
                Key::Esc | Key::Enter => self.go(Page::Menu, Snd::Back),
                _ => {}
            },
            Page::Offline => match k {
                Key::Enter | Key::Char('6') => { self.online = true; self.acts.push(Act::Retry); self.go(Page::Connect, Snd::Open) }
                Key::Esc => self.quit = true,
                _ => {}
            },
            Page::Chat => match k {
                Key::Esc => self.home(Snd::Back),
                Key::Up => {
                    let max = (self.chat_height() - (CHAT_END - CHAT_TOP)).max(0) as f32;
                    self.back_scroll.to = (self.back_scroll.to + 32.0).min(max);
                    if self.back_scroll.to > max - 60.0 && !self.start && !self.asked_older { self.asked_older = true; self.acts.push(Act::Older); }
                }
                Key::Down => self.back_scroll.to = (self.back_scroll.to - 32.0).max(0.0),
                Key::Back => { self.input.pop(); }
                Key::Enter if !self.input.trim().is_empty() => {
                    let text = std::mem::take(&mut self.input).trim().to_string();
                    self.play(Snd::Open);
                    self.back_scroll.to = 0.0;
                    self.typed = -99.0;
                    self.acts.push(Act::Send(text));
                }
                Key::Enter if self.chat.iter().any(|m| m.sent == Sent::Failed) => { self.play(Snd::Open); self.acts.push(Act::Resend) }
                Key::Char(c) if self.input.len() < 2000 => {
                    self.input.push(c);
                    if self.t - self.typed > 3.0 { self.typed = self.t; self.acts.push(Act::Typing); }
                }
                _ => {}
            },
        }
    }
    /// Lets `dt` seconds pass. True: draw.
    pub fn step(&mut self, dt: f32) -> bool {
        self.t += dt;
        let was = self.moving();
        self.since += dt;
        for s in [&mut self.bar, &mut self.scroll, &mut self.focus, &mut self.menu_bar] { s.step(dt, 28.0); }
        for s in [&mut self.push, &mut self.back_scroll, &mut self.drop] { s.step(dt, 20.0); }
        if let Some((p, _)) = &mut self.wipe { *p += dt / WIPE; if *p >= 1.0 { self.wipe = None; } }
        if self.toast.is_some() {
            self.toast_left -= dt;
            if self.toast_left <= 0.0 { self.drop.to = HIDDEN; self.toast_left = 9.0; }
            if self.drop.to < 0.0 && !self.drop.moving() { self.toast = None; self.dirty = true; }
        }
        if self.club_due().is_some_and(|s| s <= 0.0) {
            self.club_asked = true;
            self.go(Page::Club, Snd::Open);
            self.yes = false;
        }
        std::mem::take(&mut self.dirty) || was || self.moving() || self.page == Page::Chat && !self.typing.is_empty()
    }

    // ------------------------------------------------------------------------------- drawing
    fn noise(&self, n: i32) -> char { self.sym[rnd(n) as usize % self.sym.len()] }
    /// The page's name decrypts itself, left to right.
    fn decode(&self, s: &str) -> String {
        let n = s.chars().count();
        let done = (self.since / DECODE * (n as f32 + 2.0)) as usize;
        if done > n { return s.into(); }
        s.chars().enumerate().map(|(i, c)| if i < done || c == ' ' { c } else if i < done + 4 { self.noise(i as i32 * 7 + (self.since * 30.0) as i32) } else { ' ' }).collect()
    }
    fn head(&mut self, title: &str, right: &str) {
        let title = cut(&self.f.m, &title.to_uppercase(), 24);
        let s = self.decode(&title);
        let w = self.f.m.width(&title) + 22;
        self.cv.rect(0, 16, W, 2, 90);
        self.cv.chip(-4, -4, w + 4, 22, [0, 11, 0, 0], Some(SEL), SEL);
        self.cv.ink(&self.f.m, &s, 7, 1);
        self.cv.slashes(w + 3, 3, 9, 3, 90);
        self.cv.right(&self.f.s, right, W - 6, 2, 165);
    }
    /// Labels right above the keys 4 to 8 they belong to.
    fn keys(&mut self, k: [&str; 5], on: i32) {
        for (i, s) in k.iter().enumerate().filter(|x| !x.1.is_empty()) {
            let x = [49, 105, 161, 217, 273][i];
            let (no, on) = (matches!(*s, "no" | "stop"), on == i as i32);
            // the chosen one is solid with black words, the others are outlines
            if on { self.cv.block(x - 26, 154, 52, 16, [5, 0, 5, 0]); self.cv.ink(&self.f.s, s, x - self.f.s.width(s) / 2, 156); }
            else {
                self.cv.chip(x - 26, 154, 52, 16, [5, 0, 5, 0], Some(16), if no { 200 } else { 90 });
                self.cv.mid(&self.f.s, s, x, 156, if no { 235 } else { 190 });
            }
            if no { self.cv.redden(x - 28, 152, 56, 18); }
        }
    }
    fn rain(&mut self) {
        for c in 0..W / 8 {
            let (r1, r2, r3) = (rnd(c) % 100, rnd(c + 500) % 100, rnd(c + 900) % 100);
            let (speed, len) = (9.0 + r1 as f32 * 0.12, 5 + r2 as i32 / 10);
            let head = (self.t * speed + r3 as f32 * 0.3) % (13 + len) as f32;
            for r in 0..13 {
                let d = head as i32 - r;
                if d < 0 || d > len { continue; }
                let v = if d == 0 { 255 } else { (150 * (len - d + 1) / (len + 1)) as u8 };
                let ch = self.noise(c * 131 + r * 17 + (self.t * 4.0 + r1 as f32) as i32 * 7);
                self.cv.text(&self.f.m, ch.encode_utf8(&mut [0; 4]), c * 8, r * 14 - 6, v);
            }
        }
    }
    fn page_connect(&mut self) {
        self.rain();
        self.cv.chip(52, 38, 216, 94, [16, 0, 16, 0], Some(0), 170);
        self.cv.slashes(228, 44, 9, 4, 120);
        let t = self.decode("MATRIX CLIENT");
        self.cv.text(&self.f.l, &t, 82, 54, 235);
        // each stage fills a third, slower and slower: it never claims to be done
        let p = (self.stage as f32 + 1.0 - 1.0 / (1.0 + self.since.min(RAIN) * 0.8)).min(2.95) / 3.0;
        let step = ["finding your server", "unlocking your keys", "getting your rooms"][(self.stage as usize).min(2)];
        self.cv.text(&self.f.s, step, 66, 86, 170);
        // slanted blocks, one stroke rule with everything else
        let n = (p * 22.0) as i32;
        for i in 0..22 {
            let v = if i < n { 214 } else { 34 };
            for j in 0..10 { for k in 0..5 { self.cv.rect(66 + i * 8 + 9 - j + k, 106 + j, 1, 1, v); } }
        }
    }
    fn page_login(&mut self) {
        self.head("Sign in", &self.clock.clone());
        let y0 = 24;
        for (i, name) in ["Server", "Name", "Password"].iter().enumerate() {
            let y = y0 + i as i32 * 27;
            let on = self.field == i;
            self.cv.text(&self.f.s, name, 12, y + 5, if on { 225 } else { 140 });
            self.cv.chip(78, y, 232, 22, [6, 0, 6, 0], None, 60);
            let v = tail(&if i == 2 && !self.show_pass { "*".repeat(self.fields[2].chars().count()) } else { self.fields[i].clone() }, 26);
            let e = self.cv.text(&self.f.m, &v, 87, y + 4, if on { 230 } else { 160 });
            if on { self.cv.rect(e + 1, y + 4, 8, 14, SEL); }
        }
        let y = y0 + 81;
        self.cv.chip(78, y, 232, 22, [6, 0, 6, 0], Some(16), 60);
        self.cv.mid(&self.f.m, "SIGN IN", 194, y + 4, 190);
        let fy = y0 + self.focus.px();
        self.cv.chip(78, fy, 232, 22, [6, 0, 6, 0], None, SEL);
        if self.error.is_empty() {
            self.cv.text(&self.f.s, "Your password goes only to your server and", 12, 136, 140);
            self.cv.text(&self.f.s, "is not kept here. Tab shows it as you type.", 12, 150, 140);
        } else {
            for (i, l) in wrap(&self.f.s, &self.error, 50).iter().take(2).enumerate() { self.cv.text(&self.f.s, l, 12, 136 + i as i32 * 14, 235); }
        }
    }
    /// A chipped box with a big word and up to three lines under it.
    fn card(&mut self, big: &str, lines: &[&str]) {
        self.cv.chip(16, 30, 288, 108, [16, 0, 16, 0], Some(8), 130);
        self.cv.slashes(264, 36, 9, 4, 90);
        let t = self.decode(big);
        self.cv.text(&self.f.l, &t, 160 - self.f.l.width(big) / 2, 46, 235);
        for (i, s) in lines.iter().enumerate() { let c = cut(&self.f.s, s, 45); self.cv.mid(&self.f.s, &c, 160, 82 + i as i32 * 16, if i == 0 { 190 } else { 150 }); }
    }
    fn page_verify(&mut self) {
        self.head("Check", &self.clock.clone());
        match self.check.clone() {
            Check::Asked => { self.card("IS THIS YOU?", &["Another device of yours wants to check", "that it can trust this one."]); self.keys(["no", "", "", "", "yes"], if self.yes { 4 } else { 0 }); }
            Check::Changed { name, .. } => { self.card("NEW KEYS", &[&format!("{}'s security keys changed.", cut(&self.f.s, &name, 22)), "Maybe a new phone, maybe someone else.", "Ask them another way. Trust the new keys?"]); self.keys(["no", "", "", "", "yes"], if self.yes { 4 } else { 0 }); }
            Check::Waiting => { self.card("WAITING", &["Open Matrix on your other device", "and accept the check there."]); self.keys(["stop", "", "", "", ""], -1); }
            Check::Confirming => { self.card("ALMOST", &["Now say yes on the other device too."]); self.keys(["stop", "", "", "", ""], -1); }
            Check::Done => { self.card("TRUSTED", &["Your devices trust each other now.", "Old messages open as the keys arrive."]); self.keys(["", "", "", "", "ok"], 4); }
            Check::Failed(why) => { let next = if why.starts_with("None of your") { "Use your recovery key in the menu instead." } else { "Nothing was changed." }; self.card("STOPPED", &[&why, next]); self.keys(["", "", "", "", "ok"], 4); }
            Check::Words(w) => {
                self.cv.text(&self.f.s, "Does your other device show the same seven?", 8, 22, 170);
                for (i, w) in w.iter().enumerate() {
                    let i = i as i32;
                    let (x, y) = if i < 4 { (6 + i * 77, 37) } else { (44 + (i - 4) * 77, 95) };
                    // they arrive one after another
                    let up = (1.0 - ((self.since - 0.05 * i as f32) / 0.22).clamp(0.0, 1.0)).powi(3);
                    if up >= 1.0 { continue; }
                    let y = y + (up * 60.0) as i32;
                    self.cv.chip(x, y, 75, 55, [9, 0, 9, 0], Some(8), 100);
                    // the picture with its name under it, as other apps show them
                    if self.cv.emoji(w, x + 20, y + 3) { self.cv.mid(&self.f.s, w, x + 38, y + 40, 230); } else { self.cv.mid(&self.f.m, w, x + 38, y + 20, 230); }
                }
                self.keys(["no", "", "", "", "yes"], if self.yes { 4 } else { 0 });
            }
        }
    }
    fn page_line(&mut self, title: &str, say: &[&str]) {
        self.head(title, &self.clock.clone());
        for (i, s) in say.iter().enumerate() { self.cv.text(&self.f.s, s, 12, 26 + i as i32 * 16, if i == 0 { 190 } else { 150 }); }
        self.cv.chip(8, 92, 304, 24, [7, 0, 7, 0], Some(8), SEL);
        let t = tail(&self.line, 35);
        let e = self.cv.text(&self.f.m, &t, 17, 97, 232);
        if !self.busy { self.cv.rect(e + 1, 97, 8, 14, SEL); }
        self.cv.text(&self.f.s, if self.busy { "One moment..." } else { "Enter to go, Esc to go back" }, 12, 128, 150);
    }
    fn page_invite(&mut self) {
        self.head("Invite", &self.clock.clone());
        let (n, l) = (cut(&self.f.l, &self.room.name, 22), self.room.last.clone());
        let more = if self.busy { "Joining..." } else { "Join it?" };
        self.card(&n, &[&l, more]);
        self.keys(["no", "", "", "", "join"], if self.yes { 4 } else { 0 });
    }
    fn page_club(&mut self) {
        self.head("CPZ chat", &self.clock.clone());
        let name = cut(&self.f.s, &self.club, 44);
        self.card("CARDPUTERZERO", &[&name, "Public chat rooms for people with a CPZ.", if self.busy { "Joining..." } else { "Anyone can read them. I only ask once." }]);
        self.keys(["no", "", "", "", "join"], if self.yes { 4 } else { 0 });
    }
    fn room_rows(&mut self, ink: bool) {
        let f = &self.f;
        let q = self.search.as_deref().unwrap_or("").to_lowercase();
        for (i, r) in self.rooms.iter().filter(|r| r.name.to_lowercase().contains(&q)).enumerate() {
            let y = LIST_Y + i as i32 * ROW - self.scroll.px();
            if !(LIST_Y - ROW..LIST_Y + ROWS * ROW).contains(&y) { continue; }
            let cv = &mut self.cv;
            let mut put = |f: &Font, s: &str, x: i32, y: i32, v: u8| if ink { cv.ink(f, s, x, y) } else { cv.text(f, s, x, y, v); };
            put(&f.m, if r.invite { "+" } else if r.dm { "@" } else { "#" }, 14, y, 130);
            let (hot, name) = (r.unread > 0 || r.invite, cut(&f.m, &r.name, if r.open { 22 } else { 27 }));
            put(&f.m, &name, 28, y, if hot { 232 } else { 170 });
            if r.open { put(&f.s, "open", 34 + f.m.width(&name), y + 1, 130); }
            put(&f.s, &r.time, 300 - f.s.width(&r.time), y + 1, 140);
            put(&f.s, &cut(&f.s, &r.last, 38), 28, y + 12, if hot { 180 } else { 135 });
            if hot {
                let s = if r.invite { "new".to_string() } else { format!("{}{}", if r.mention { "@" } else { "" }, r.unread.min(999)) };
                let w = f.s.width(&s) + 10;
                let x = 300 - w;
                if ink {
                    // over the selected bar the badge is a hole in it
                    for j in 0..11 { for i in 0..w { if i + j >= 3 && (w - 1 - i) + (10 - j) >= 3 && let Some(p) = cv.px.get_mut(((y + 13 + j) * W + x + i) as usize) && (cv.clip.0..cv.clip.1).contains(&(y + 13 + j)) && *p == SEL { *p = 1; } } }
                    let (bar, sel) = (LIST_Y + self.bar.px() - self.scroll.px(), y);
                    if (bar - sel).abs() < 6 { cv.text(&f.s, &s, x + 5, y + 12, 214); }
                } else {
                    // one step off SEL, so the selected bar's pass leaves it alone
                    cv.chip(x, y + 13, w, 11, [3, 0, 3, 0], Some(SEL - 1), SEL - 1);
                    cv.ink_on(&f.s, &s, x + 5, y + 12, SEL - 1);
                }
            }
        }
    }
    fn page_rooms(&mut self) {
        let u: u32 = self.rooms.iter().map(|r| r.unread).sum();
        let state = if !self.online { "offline".into() } else if u > 0 { format!("{u} new") } else { String::new() };
        self.head("Rooms", &format!("{state}  {}", self.clock));
        self.cv.clip = (18, 153);
        self.room_rows(false);
        let n = self.shown().len() as i32;
        if n > 0 { self.cv.block(4, LIST_Y - 1 + self.bar.px() - self.scroll.px(), 304, ROW, [8, 0, 8, 0]); }
        self.room_rows(true);
        self.cv.clip = (0, H);
        if n == 0 {
            let s: &[&str] = if self.search.is_some() { &["No chat has that name."] } else { &["No chats yet.", "Press 5 to write to someone or join a room."] };
            for (i, l) in s.iter().enumerate() { self.cv.mid(&self.f.s, l, 160, 66 + i as i32 * 18, 170); }
        }
        let h = ROWS * ROW;
        if n > ROWS {
            self.cv.rect(315, LIST_Y, 2, h, 34);
            self.cv.rect(315, LIST_Y + self.scroll.px() * h / (n * ROW), 2, (h * ROWS / n).max(6), 190);
        }
        if let Some(q) = self.search.clone() {
            self.cv.rect(0, 153, W, 17, 0);
            self.cv.chip(4, 152, 312, 18, [6, 0, 6, 0], Some(8), 150);
            let e = self.cv.text(&self.f.s, "find ", 12, 155, 150);
            let e = self.cv.text(&self.f.m, &tail(&q, 28), e, 154, 232);
            self.cv.rect(e + 1, 154, 8, 14, SEL);
        } else { self.keys(["search", "new", "", "", "menu"], -1); }
    }
    fn page_chat(&mut self) {
        let right = if !self.online { "offline" } else if self.room.open { "not encrypted" } else { "encrypted" };
        let name = cut(&self.f.m, &self.room.name, 22);
        self.head(&name, right);
        self.cv.clip = (18, CHAT_END + 1);
        let mut y = CHAT_END + self.push.px() + self.back_scroll.px();
        if self.chat.is_empty() { self.cv.mid(&self.f.s, if self.start { "Nothing here yet. Say hello." } else { "Getting the messages..." }, 160, 76, 150); }
        if !self.typing.is_empty() {
            y -= 14;
            let e = self.cv.text(&self.f.s, &format!("{} is typing ", cut(&self.f.s, &self.typing, 36)), 10, y, 150);
            for i in 0..3 { let on = (self.t * 4.0) as i32 % 3 == i; self.cv.rect(e + i * 7, y + 6, 4, 4, if on { 214 } else { 60 }); }
        }
        for (m, (lines, h, named)) in self.chat.iter().zip(&self.lay).rev() {
            y -= h;
            if y > H { continue; }
            if y + h < 0 { break; }
            let w = lines.iter().map(|l| self.f.m.width(l)).max().unwrap_or(0) + 16;
            let mut by = y;
            if *named {
                by += 13;
                if m.mine { self.cv.right(&self.f.s, match m.sent { Sent::Yes => &m.time, Sent::Sending => "sending", Sent::Failed => "not sent: Enter tries again" }, W - 12, y + 1, if m.sent == Sent::Failed { 235 } else { 135 }); }
                else { let e = self.cv.text(&self.f.s, &cut(&self.f.s, &m.who, 34), 12, y + 1, 180); self.cv.text(&self.f.s, &m.time, e + 6, y + 1, 135); }
            }
            let bh = lines.len() as i32 * 14 + 8;
            let x = if m.mine { W - 6 - w } else { 6 };
            if m.mine { self.cv.chip(x, by, w, bh, [0, 8, 0, 8], Some(30), 80); } else { self.cv.chip(x, by, w, bh, [8, 0, 8, 0], None, 110); }
            for (i, l) in lines.iter().enumerate() { self.cv.text(&self.f.m, l, x + 8, by + 4 + i as i32 * 14, if m.sent == Sent::Sending { 110 } else if m.mine { 175 } else { 232 }); }
        }
        self.cv.clip = (0, H);
        self.cv.rect(0, CHAT_END + 1, W, H - CHAT_END - 1, 0);
        self.cv.chip(4, 150, 312, 20, [7, 0, 7, 0], Some(8), 150);
        let n = self.input.len();
        let shown = tail(&self.input, 35);
        let e = self.cv.text(&self.f.m, &shown, 13, 153, 232);
        self.cv.rect(e + 1, 153, 8, 14, SEL);
        if n == 0 { self.cv.text(&self.f.s, "Message", e + 15, 154, 130); }
    }
    fn page_menu(&mut self) {
        self.head("Menu", &cut(&self.f.s, &self.me, 34));
        for ink in [false, true] {
            if ink { self.cv.block(12, 22 + self.menu_bar.px(), 296, 20, [7, 0, 7, 0]); }
            for (i, s) in MENU.iter().enumerate() {
                let y = 25 + i as i32 * STEP;
                let v = match i { 0 => if self.sound_on { "on" } else { "off" }, 1 => if self.verified { "trusted" } else { "" }, 4 if self.sure => "sure? Enter", _ => "" };
                let x = 298 - self.f.s.width(v);
                if ink { self.cv.ink(&self.f.m, s, 24, y); self.cv.ink(&self.f.s, v, x, y + 1); }
                else { self.cv.text(&self.f.m, s, 24, y, if i == 4 { 215 } else { 190 }); self.cv.text(&self.f.s, v, x, y + 1, 170); }
            }
        }
        // signing out throws the chats on this device away
        // the glow of the bar on a neighbouring row stays green
        let at = self.menu_bar.px();
        let row = 22 + 4 * STEP;
        let (top, end) = (if at > 3 * STEP + STEP / 2 { row - 2 } else { row + 1 }, if at > 4 * STEP + STEP / 2 { row + 19 } else { row + 22 });
        self.cv.redden(8, top, 304, end - top);
        self.cv.right(&self.f.s, concat!("Matrix Client ", env!("CARGO_PKG_VERSION")), W - 8, 154, 130);
    }
    /// For the scripted test: where the device check is.
    pub fn check_is(&self) -> &'static str {
        if self.page != Page::Verify { return "none"; }
        match self.check { Check::Asked => "asked", Check::Waiting => "waiting", Check::Words(_) => "words", Check::Confirming => "confirming", Check::Done => "done", Check::Failed(_) => "failed", Check::Changed { .. } => "changed" }
    }
    fn page_credits(&mut self) {
        self.head("Credits", "");
        // three slanted marks: where we are
        for i in 0..3 { self.cv.slashes(284 + i * 10, 4, 9, 1, if i as usize == self.view { 214 } else { 60 }); }
        let lines: &[(&str, &str)] = match self.view {
            0 => &[("operator", "one, always on"), ("origin", "Taiwan"), ("level", "high school, year 1"), ("runs on", "tech, IoT and 2B"), ("signal", "@sl01220 Instagram"), ("", "u/sl01220 Reddit")],
            1 => &[("mission", "free CPZ apps"), ("status", "donations welcome"), ("refuel", "scan with a wallet"), ("coin", "Bitcoin")],
            _ => &[("protocol", "Matrix, by matrix.org"), ("engine", "matrix-rust-sdk"), ("letters", "Terminus by Dimitar Zhekov"), ("", "Fusion Pixel by TakWolf"), ("emoji", "Noto Color Emoji by Google"), ("clicks", "Interface Sounds by Kenney"), ("rings", "made for this app")],
        };
        let mut y = 26;
        if self.view < 2 {
            self.cv.eye(8, 25, 56, 214);
            let t = self.decode("sl01220");
            self.cv.text(&self.f.l, &t, 74, 25, 235);
            self.cv.slashes(75, 50, 6, 13, 90);
            y = 64;
            self.cv.qr(self.view, 191, 23, 123);
            if self.view == 0 { self.cv.eye(191 + 49, 23 + 54, 25, 0); }
            else { self.cv.ink(&self.f.l, "B", 191 + 56, 23 + 50); for x in [58, 62] { self.cv.rect(191 + x, 23 + 49, 2, 4, 0); self.cv.rect(191 + x, 23 + 70, 2, 4, 0); } }
            self.cv.mid(&self.f.s, if self.view == 0 { "github.com/sl01220" } else { "Bitcoin" }, 252, 151, 170);
        }
        // the file decrypts line by line
        for (i, (k, v)) in lines.iter().enumerate() {
            let t = self.since - i as f32 * 0.06;
            if t < 0.0 { break; }
            let n = v.chars().count();
            let done = (t / 0.3 * n as f32) as usize;
            let s: String = v.chars().enumerate().filter(|x| x.0 < done + 3).map(|(j, c)| if j < done || c == ' ' { c } else { self.noise(j as i32 * 5 + (t * 30.0) as i32) }).collect();
            self.cv.text(&self.f.s, k, 8, y, 130);
            self.cv.text(&self.f.s, &s, if self.view < 2 { 62 } else { 74 }, y, 215);
            y += if self.view < 2 { 15 } else { 17 };
        }
    }
    fn page_offline(&mut self) {
        self.head("Offline", &self.clock.clone());
        self.card("NO SIGNAL", &["Wi-Fi is off or the server is down.", "I keep trying."]);
        self.keys(["", "", "retry", "", ""], 2);
    }
    pub fn draw(&mut self) {
        self.cv.clear();
        match self.page {
            Page::Connect => self.page_connect(),
            Page::Login => self.page_login(),
            Page::Verify => self.page_verify(),
            Page::Rooms => self.page_rooms(),
            Page::Chat => self.page_chat(),
            Page::Menu => self.page_menu(),
            Page::Credits => self.page_credits(),
            Page::Invite => self.page_invite(),
            Page::Club => self.page_club(),
            Page::New => self.page_line("New chat", &["Who do you want to write to?", "A person:  @name:server.org", "A room:    #room:server.org"]),
            Page::Recover => self.page_line("Recovery", &["Type your recovery key or phrase.", "It unlocks your old messages here.", "You find it in the app you signed up with."]),
            Page::Offline => self.page_offline(),
        }
        if let Some(t) = &self.toast {
            let y = self.drop.px();
            // green from edge to edge; the page shows right up to its black outline
            self.cv.plate(0, y - 8, W, 43, [0, 0, 11, 11]);
            let right = cut(&self.f.s, &t.right, 24);
            self.cv.ink(&self.f.m, &cut(&self.f.m, &t.title, 20), 14, y + 3);
            self.cv.ink(&self.f.s, &right, 306 - self.f.s.width(&right), y + 4);
            self.cv.ink(&self.f.s, &cut(&self.f.s, &t.text, 46), 20, y + 18);
        }
        if let Some((p, fwd)) = self.wipe {
            // a 45-degree blade crosses the screen, the new page behind it
            let e = 1.0 - (1.0 - p).powi(2);
            let edge = (e * (W + H + 24) as f32) as i32;
            for y in 0..H {
                for x in 0..W {
                    let d = if fwd { x + y } else { W + H - 2 - x - y };
                    let i = (y * W + x) as usize;
                    let k = d - edge;
                    if k >= 0 { self.cv.take(&self.old, i); }
                    else if k >= -3 { self.cv.px[i] = 255; }
                    else if k >= -14 { self.cv.px[i] = self.cv.px[i].max((90 + k * 6) as u8); }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at_home(club: bool, verified: bool) -> Ui {
        let mut u = Ui::new();
        u.club = "#cpz:example.org".into();
        u.ev(Ev::Rooms(vec![Room { id: "!a".into(), name: "a".into(), ..Default::default() }]));
        if club { u.ev(Ev::InClub); }
        u.ev(Ev::Ready { me: "@me:example.org".into() });
        u.ev(Ev::Verified(verified));
        u
    }
    fn run(u: &mut Ui, secs: f32) { for _ in 0..(secs / 0.016) as i32 { u.step(0.016); } }
    #[test]
    fn suggests_the_room_once() {
        let mut u = at_home(false, true);
        assert!(u.next().is_some_and(|s| s <= 1.5), "wakes up for it");
        run(&mut u, 2.0);
        assert!(u.page == Page::Club && u.club_asked);
        run(&mut u, 0.6);
        u.key(Key::Enter); // no is chosen first
        assert!(u.page == Page::Rooms && u.acts.is_empty());
        run(&mut u, 5.0);
        assert!(u.page == Page::Rooms);
    }
    #[test]
    fn joins_the_room() {
        let mut u = at_home(false, true);
        run(&mut u, 1.7);
        u.key(Key::Right); // too soon after it appeared
        assert!(!u.yes);
        run(&mut u, 0.6);
        u.key(Key::Right); u.key(Key::Enter); u.key(Key::Enter);
        assert!(u.acts == [Act::Start("#cpz:example.org".into())]);
    }
    #[test]
    fn stays_quiet() {
        for (club, verified) in [(true, true), (false, false)] { let mut u = at_home(club, verified); run(&mut u, 5.0); assert!(u.page == Page::Rooms); }
        let mut u = at_home(false, true); u.club.clear(); run(&mut u, 5.0); assert!(u.page == Page::Rooms);
        let mut u = at_home(false, true); u.club_asked = true; run(&mut u, 5.0); assert!(u.page == Page::Rooms);
    }
}
