//! What the screens show, what they ask for, and what comes back.

/// The space for people with a CPZ, suggested once. Empty: nothing is suggested.
pub const CLUB: &str = "#cardputerzero:matrix.org";

#[derive(Clone, Default, PartialEq)]
pub struct Room { pub id: String, pub name: String, pub dm: bool, pub last: String, pub time: String, pub unread: u32, pub mention: bool, pub open: bool, pub invite: bool }
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Sent { #[default] Yes, Sending, Failed }
#[derive(Clone, Default, PartialEq)]
pub struct Msg { pub id: String, pub who: String, pub time: String, pub text: String, pub mine: bool, pub sent: Sent }

/// Comparing words with another device of the same person.
#[derive(Clone, PartialEq, Debug)]
pub enum Check { Asked, Waiting, Words(Vec<String>), Confirming, Done, Failed(String), Changed { id: String, name: String } }

/// The person wants something.
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Login { server: String, name: String, pass: String },
    Open(String), Close, Older, Send(String), Resend, Typing,
    Accept(String), Decline(String), Start(String),
    Trust(String),              // this person's new keys are fine
    CheckStart, CheckAccept, CheckYes, CheckNo,
    Recover(String), SignOut, Retry,
}
/// Something happened.
#[derive(Clone, PartialEq)]
pub enum Ev {
    SignedOut(String),          // why, or empty
    Stage(u8),                  // 0 server, 1 keys, 2 rooms
    Ready { me: String },
    Rooms(Vec<Room>),
    Chat { room: String, msgs: Vec<Msg>, typing: String, start: bool },
    New { room: String, name: String, who: String, text: String },
    Online(bool),
    Verified(bool),
    Check(Check),
    InClub,                     // already there: no need to suggest it
    Started(String),            // the chat asked for with Start is there
    Note { title: String, text: String, bad: bool },
}
