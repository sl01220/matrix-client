//! Made-up people, for the browser page, the pictures and `--demo`. Nothing here touches a network.

use crate::model::*;

pub struct Demo { rooms: Vec<Room>, chats: Vec<Vec<Msg>>, open: Option<usize>, todo: Vec<(f32, Ev)>, n: u32, pub clock: String }

impl Default for Demo { fn default() -> Self { Self::new() } }
impl Demo {
    pub fn new() -> Demo {
        let r = |name: &str, dm, last: &str, time: &str, unread, mention, open| Room { id: name.into(), name: name.into(), dm, last: last.into(), time: time.into(), unread, mention, open, invite: false };
        let mut rooms = vec![
            r("cpz builders", false, "nova: the fb driver works now", "22:40", 3, false, false),
            r("iris", true, "are you coming tomorrow?", "22:31", 1, true, false),
            r("night market", false, "mei: 明天晚上七點見！", "21:48", 2, false, false),
            r("family", false, "you: ok, on my way", "21:05", 0, false, false),
            r("rust help", false, "pax: try cargo tree -d", "19:48", 0, false, true),
            r("kit", true, "[photo]", "18:20", 0, false, false),
            r("pixel art", false, "oro: 320x170 is plenty", "Mon", 0, false, true),
            r("night bus", false, "you: which stop?", "Sun", 0, false, false),
        ];
        rooms.insert(0, Room { id: "synth nerds".into(), name: "synth nerds".into(), last: "lux invites you".into(), invite: true, ..Default::default() });
        let mut n = 0;
        let mut m = |who: &str, time: &str, text: &str| { n += 1; Msg { id: n.to_string(), who: who.into(), time: time.into(), text: text.into(), mine: who == "you", sent: Sent::Yes } };
        let chats = rooms.iter().map(|r| match r.name.as_str() {
            "cpz builders" => vec![
                m("nova", "22:36", "anyone else get a black screen after suspend?"),
                m("pax", "22:37", "yes, redraw everything when it wakes up"),
                m("you", "22:39", "same here, that fixed it"),
                m("nova", "22:40", "the fb driver works now"),
            ],
            "night market" => vec![m("mei", "21:46", "要不要去夜市？"), m("mei", "21:48", "明天晚上七點見！")],
            _ => { let (who, t) = r.last.split_once(": ").unwrap_or((&r.name, &r.last)); vec![m(who, &r.time, t)] }
        }).collect();
        let mut d = Demo { rooms, chats, open: None, todo: vec![], n: 100, clock: "22:41".into() };
        d.connect(true);
        d
    }
    fn connect(&mut self, greet: bool) {
        self.todo = vec![(0.0, Ev::Stage(0)), (0.9, Ev::Stage(1)), (1.8, Ev::Stage(2)), (2.7, Ev::Rooms(self.rooms.clone())), (2.7, Ev::Ready { me: "@you:example.org".into() })];
        if greet { self.todo.push((6.7, Ev::New { room: "cpz builders".into(), name: "cpz builders".into(), who: "nova".into(), text: "it boots! look at this".into() })); }
    }
    fn chat(&self, i: usize, typing: &str) -> Ev { Ev::Chat { room: self.rooms[i].id.clone(), msgs: self.chats[i].clone(), typing: typing.into(), start: true } }
    fn say(&mut self, i: usize, who: &str, text: &str) {
        self.n += 1;
        self.chats[i].push(Msg { id: self.n.to_string(), who: who.into(), time: self.clock.clone(), text: text.into(), mine: who == "you", sent: Sent::Yes });
        (self.rooms[i].last, self.rooms[i].time) = (format!("{who}: {text}"), self.clock.clone());
        if self.open != Some(i) { self.rooms[i].unread += 1; }
    }
    pub fn act(&mut self, a: Act) -> Vec<Ev> {
        let find = |s: &Demo, id: &str| s.rooms.iter().position(|r| r.id == id);
        match a {
            Act::Login { .. } | Act::Retry => { self.connect(false); vec![] }
            Act::Open(id) => { let Some(i) = find(self, &id) else { return vec![] }; self.open = Some(i); self.rooms[i].unread = 0; vec![self.chat(i, ""), Ev::Rooms(self.rooms.clone())] }
            Act::Close => { self.open = None; vec![Ev::Rooms(self.rooms.clone())] }
            Act::Send(t) => {
                let Some(i) = self.open else { return vec![] };
                self.say(i, "you", &t);
                let who = self.chats[i].iter().rev().find(|m| !m.mine).map_or("nova".into(), |m| m.who.clone());
                self.todo.push((0.9, self.chat(i, &who)));
                self.todo.push((2.6, Ev::New { room: self.rooms[i].id.clone(), name: self.rooms[i].name.clone(), who, text: "got it, loud and clear".into() }));
                vec![self.chat(i, "")]
            }
            Act::Accept(id) => { let Some(i) = find(self, &id) else { return vec![] }; self.rooms[i].invite = false; self.rooms[i].last.clear(); self.chats[i].clear(); vec![Ev::Rooms(self.rooms.clone()), Ev::Started(id)] }
            Act::Decline(id) => { if let Some(i) = find(self, &id) { self.rooms.remove(i); self.chats.remove(i); } vec![Ev::Rooms(self.rooms.clone())] }
            Act::Start(id) => { self.rooms.insert(0, Room { id: id.clone(), name: id.clone(), dm: id.starts_with('@'), ..Default::default() }); self.chats.insert(0, vec![]); vec![Ev::Rooms(self.rooms.clone()), Ev::Started(id)] }
            Act::CheckStart => { self.todo.push((1.5, Ev::Check(Check::Words(["Rocket", "Umbrella", "Cat", "Anchor", "Key", "Pizza", "Headphones"].map(String::from).to_vec())))); vec![Ev::Check(Check::Waiting)] }
            Act::CheckYes => vec![Ev::Check(Check::Done), Ev::Verified(true)],
            Act::Recover(_) => vec![Ev::Verified(true), Ev::Note { title: "Unlocked".into(), text: "Your old messages can be read here now.".into(), bad: false }],
            Act::SignOut => vec![Ev::SignedOut(String::new())],
            _ => vec![],
        }
    }
    pub fn next(&self) -> Option<f32> { self.todo.iter().map(|x| x.0.max(0.0)).reduce(f32::min) }
    pub fn tick(&mut self, dt: f32) -> Vec<Ev> {
        for x in &mut self.todo { x.0 -= dt; }
        let mut out = vec![];
        while let Some(k) = self.todo.iter().position(|x| x.0 <= 0.0) {
            let e = self.todo.remove(k).1;
            if let Ev::New { room, who, text, .. } = &e && let Some(i) = self.rooms.iter().position(|r| r.id == *room) {
                let (who, text) = (who.clone(), text.clone());
                self.say(i, &who, &text);
                out.push(Ev::Rooms(self.rooms.clone()));
                if self.open == Some(i) { out.push(self.chat(i, "")); }
            }
            out.push(e);
        }
        out
    }
}
