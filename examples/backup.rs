//! Only for testing: an account with a key backup, as other apps make it, and one old message.
//! usage: backup <server> <name> <password> <folder>     prints the recovery key
use matrix_sdk::{Client, encryption::EncryptionSettings, ruma::{api::client::room::create_room::v3::{Request, RoomPreset}, events::{InitialStateEvent, room::{encryption::RoomEncryptionEventContent, message::RoomMessageEventContent}}}};
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let c = Client::builder().homeserver_url(&a[1]).sqlite_store(&a[4], None)
        .with_encryption_settings(EncryptionSettings { auto_enable_cross_signing: true, ..Default::default() }).build().await.unwrap();
    c.matrix_auth().login_username(&a[2], &a[3]).await.unwrap();
    c.encryption().wait_for_e2ee_initialization_tasks().await;
    let mut q = Request::new();
    q.name = Some("old room".into());
    q.preset = Some(RoomPreset::PrivateChat);
    q.initial_state = vec![InitialStateEvent::with_empty_state_key(RoomEncryptionEventContent::with_recommended_defaults()).to_raw_any()];
    let r = c.create_room(q).await.unwrap();
    c.sync_once(Default::default()).await.unwrap();
    r.send(RoomMessageEventContent::text_plain("an old secret")).await.unwrap();
    let key = c.encryption().recovery().enable().wait_for_backups_to_upload().await.unwrap();
    println!("{key}");
}
