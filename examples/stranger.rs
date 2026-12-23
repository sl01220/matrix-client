//! Only for testing: a second, unconfirmed device writes to a room, then the account gets new keys.
//! usage: stranger <server> <name> <password> <folder>
use matrix_sdk::{Client, encryption::CrossSigningResetAuthType, ruma::{api::client::uiaa::{AuthData, Password, UserIdentifier, MatrixUserIdentifier}, events::room::message::RoomMessageEventContent}};
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let c = Client::builder().homeserver_url(&a[1]).sqlite_store(&a[4], None).build().await.unwrap();
    c.matrix_auth().login_username(&a[2], &a[3]).await.unwrap();
    c.sync_once(Default::default()).await.unwrap();
    let r = c.joined_rooms().pop().expect("a room");
    println!("sent: {:?}", r.send(RoomMessageEventContent::text_plain("from a stranger's device")).await.is_ok());
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    if let Some(h) = c.encryption().reset_cross_signing().await.unwrap() {
        if let CrossSigningResetAuthType::Uiaa(i) = h.auth_type() {
            let mut p = Password::new(UserIdentifier::Matrix(MatrixUserIdentifier::new(a[2].clone())), a[3].clone());
            p.session = Some(i.session().to_owned());
            println!("new keys: {:?}", h.auth(AuthData::Password(p)).await.is_ok());
        }
    } else { println!("new keys: true") }
    c.sync_once(Default::default()).await.unwrap();
}
