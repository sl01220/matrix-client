//! Matrix Client for the CardputerZero: the screen, the keyboard, the clock and the sounds.
//!
//!     matrix-client                      on the device
//!     matrix-client --demo               the same with made-up people and no network
//!     matrix-client --sim DIR [--live]   keys from stdin, pictures into DIR; --live uses the real network
//!     matrix-client --bench              plays the heaviest motion on the screen, prints the frame rate

#![recursion_limit = "256"]

mod net;
use mxui::{demo::Demo, gfx::*, keys::Keys, model, model::*, ui::*};
use std::io::{Read, Write};
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Where the news comes from: a server, or the made-up people.
enum Back { Net(net::Net), Demo(Demo) }
impl Back {
    fn new(demo: bool) -> Back { if demo { Back::Demo(Demo::new()) } else { Back::Net(net::Net::start().expect("a thread")) } }
    fn fd(&self) -> RawFd { if let Back::Net(n) = self { n.fd } else { -1 } }
    fn next(&self) -> Option<f32> { if let Back::Demo(d) = self { d.next() } else { None } }
    /// Hands over the wishes and brings the news.
    fn turn(&mut self, ui: &mut Ui, dt: f32) {
        for a in std::mem::take(&mut ui.acts) { match self { Back::Net(n) => n.act(a), Back::Demo(d) => for e in d.act(a) { ui.ev(e) } } }
        match self { Back::Net(n) => for e in n.news() { ui.ev(e) }, Back::Demo(d) => { d.clock.clone_from(&ui.clock); for e in d.tick(dt) { ui.ev(e) } } }
    }
}

static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn on_signal(_: i32) { STOP.store(true, Ordering::Relaxed); }

fn env_paths(names: &[&str], rest: &[&str]) -> Vec<String> {
    names.iter().filter_map(|n| std::env::var(n).ok()).filter(|s| !s.is_empty()).chain(rest.iter().map(|s| s.to_string())).collect()
}
fn open(paths: &[String], flags: i32) -> Option<RawFd> {
    paths.iter().find_map(|p| {
        let c = std::ffi::CString::new(p.as_str()).ok()?;
        // SAFETY: a NUL-terminated path; the result is checked.
        let fd = unsafe { libc::open(c.as_ptr(), flags | libc::O_CLOEXEC) };
        (fd >= 0).then_some(fd)
    })
}

struct Screen { fd: RawFd, stride: usize, off: (usize, usize), lut: [u16; 512], last: Vec<u16>, now: Vec<u16>, all: bool, mem: *mut u16, free_at: Instant }
impl Screen {
    fn open() -> Result<Screen, String> {
        let fd = open(&env_paths(&["LV_LINUX_FBDEV_DEVICE", "APPLAUNCH_LINUX_FBDEV_DEVICE"], &["/dev/fb_lcd"]), libc::O_RDWR).ok_or("no screen")?;
        let (mut v, mut x) = ([0u32; 40], [0u8; 80]);
        // SAFETY: fb_var_screeninfo is 160 bytes, fb_fix_screeninfo at most 80.
        if unsafe { libc::ioctl(fd, 0x4600, v.as_mut_ptr()) != 0 || libc::ioctl(fd, 0x4602, x.as_mut_ptr()) != 0 } { return Err("can't read the screen's size".into()); }
        if v[6] != 16 || (v[0] as i32) < W || (v[1] as i32) < H { return Err(format!("needs a {W}x{H} 16-bit screen, this is {}x{} at {}", v[0], v[1], v[6])); }
        // line_length sits after id[16], smem_start (long), smem_len, type, type_aux, visual (u32), three u16
        let stride = u32::from_ne_bytes(x[48..52].try_into().unwrap()) as usize;
        let off = ((v[0] as usize - W as usize) / 2, (v[1] as usize - H as usize) / 2);
        let len = stride * v[1] as usize;
        // SAFETY: maps the screen's own memory, as long as the driver says it is.
        let mem = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0) };
        if mem == libc::MAP_FAILED { return Err("can't map the screen".into()); }
        Ok(Screen { mem: mem.cast(), fd, stride, off, lut: lut565(), last: vec![0; (W * H) as usize], now: vec![0; (W * H) as usize], all: true, free_at: Instant::now() })
    }
    /// Sends the rows that changed. `wait` returns once the panel is ready for more.
    fn show(&mut self, cv: &Canvas) -> bool {
        let w = W as usize;
        for (i, o) in self.now.iter_mut().enumerate() { *o = cv.color(i, &self.lut); }
        let same = |s: &Screen, y: usize| !s.all && s.last[y * w..(y + 1) * w] == s.now[y * w..(y + 1) * w];
        let (mut y, mut any) = (0, false);
        let (mut first, mut end) = (H as usize, 0);
        self.wait(0);
        while y < H as usize {
            if same(self, y) { y += 1; continue; }
            // SAFETY: the row lies inside the mapping: open() checked the size, off centres it.
            let row = unsafe { std::slice::from_raw_parts_mut(self.mem.add(((y + self.off.1) * self.stride + self.off.0 * 2) / 2), w) };
            row.copy_from_slice(&self.now[y * w..(y + 1) * w]);
            self.last[y * w..(y + 1) * w].copy_from_slice(&self.now[y * w..(y + 1) * w]);
            (first, end) = (first.min(y), y + 1);
            (any, y) = (true, y + 1);
        }
        self.all = false;
        // SAFETY: fd is ours. The driver only sees writes to its mapped memory, and without this it
        // waits 50 ms before it sends them.
        if any { unsafe { libc::fsync(self.fd); } }
        // The driver sends from the first changed row to the last, and does not say when it is done.
        // A full screen takes 24.8 ms on stock (measured). Drawing sooner would only waste frames.
        if any { self.free_at = Instant::now() + Duration::from_micros(FRAME_BASE + FRAME_ROW * (end - first) as u64); }
        any
    }
    /// Sleeps until `lead` microseconds before the panel is free: the next picture is drawn while
    /// the last one is still on its way, and `show` waits out the rest.
    fn wait(&self, lead: u64) { std::thread::sleep(self.free_at.saturating_duration_since(Instant::now() + Duration::from_micros(lead))); }
}
const LEAD: u64 = 7000;
const FRAME_BASE: u64 = 1500;
const FRAME_ROW: u64 = 137;

const PCM: [&[u8]; 6] = [include_bytes!("../assets/move.s16"), include_bytes!("../assets/open.s16"), include_bytes!("../assets/back.s16"),
    include_bytes!("../assets/ok.s16"), include_bytes!("../assets/error.s16"), include_bytes!("../assets/msg.s16")];
/// One quiet player process, fed through a pipe. It ends by itself after a sound, so silence costs nothing.
fn play(s: Snd) {
    std::thread::spawn(move || {
        let run = |c: &str, a: &[&str]| std::process::Command::new(c).args(a).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        let p = run("pacat", &["--raw", "--format=s16le", "--rate=48000", "--channels=1", "--latency-msec=30", "--client-name=Matrix Client"])
            .or_else(|_| run("pw-cat", &["-p", "--raw", "--format=s16", "--rate=48000", "--channels=1", "-"]));
        if let Ok(mut p) = p { if let Some(mut i) = p.stdin.take() { let _ = i.write_all(PCM[s as usize]); } let _ = p.wait(); }
    });
}

fn clock() -> String {
    // SAFETY: plain libc time calls on our own values.
    unsafe { let t = libc::time(std::ptr::null_mut()); let mut tm: libc::tm = std::mem::zeroed(); libc::localtime_r(&t, &mut tm); format!("{:02}:{:02}", tm.tm_hour, tm.tm_min) }
}
fn settings() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into())).join(".config")).join("matrix-client/settings")
}
fn load(ui: &mut Ui) { if let Ok(s) = std::fs::read_to_string(settings()) { (ui.sound_on, ui.club_asked) = (!s.contains("sound=off"), s.contains("room=asked")); } }
fn save_settings(ui: &Ui) {
    let p = settings();
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = std::fs::write(p, format!("sound={}\n{}", if ui.sound_on { "on" } else { "off" }, if ui.club_asked { "room=asked\n" } else { "" }));
}
fn save(ui: &Ui, path: &str) {
    let mut o = format!("P6 {W} {H} 255\n").into_bytes();
    let lut = lut565();
    for i in 0..ui.cv.px.len() { let c = ui.cv.color(i, &lut); o.extend([(c >> 11 << 3) as u8, (c >> 5 << 2) as u8, (c << 3) as u8]); }
    let _ = std::fs::write(path, o);
}
fn sim(dir: &str, live: bool) {
    let mut ui = Ui::new();
    if let Ok(c) = std::env::var("MX_CLUB") { ui.club = c; }
    let mut back = Back::new(!live);
    let mut s = String::new();
    let _ = std::io::stdin().read_to_string(&mut s);
    let mut n = 0;
    for w in s.split_whitespace() {
        let mut run = |ui: &mut Ui, ms: f32| { let mut t = 0.0; while t < ms { back.turn(ui, 0.016); if ui.step(0.016) { ui.draw(); } if live { std::thread::sleep(Duration::from_millis(16)); } t += 16.0; } };
        if let Some(ms) = w.strip_prefix("wait:") { run(&mut ui, ms.parse().unwrap_or(0.0)); continue; }
        if let Some(c) = w.strip_prefix("until:") {
            let t = std::time::Instant::now();
            while ui.check_is() != c && t.elapsed().as_secs() < 20 { run(&mut ui, 16.0); }
            println!("{c}: {} after {} ms", ui.check_is(), t.elapsed().as_millis());
            continue;
        }
        if let Some(name) = w.strip_prefix("shot:") { ui.touch(); ui.step(0.0); ui.draw(); save(&ui, &format!("{dir}/{n:02}-{name}.ppm")); n += 1; continue; }
        if let Some(t) = w.strip_prefix("type:") { for c in t.chars() { ui.key(Key::Char(if c == '~' { ' ' } else { c })); } continue; }
        ui.key(match w { "up" => Key::Up, "down" => Key::Down, "left" => Key::Left, "right" => Key::Right, "enter" => Key::Enter, "esc" => Key::Esc, "tab" => Key::Tab, "back" => Key::Back, c => Key::Char(c.chars().next().unwrap()) });
        run(&mut ui, 16.0);
    }
    println!("sounds: {:?}", ui.sounds);
}
fn panel_msgs() -> u64 { std::fs::read_to_string("/sys/bus/spi/devices/spi0.0/statistics/messages").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0) }
fn panel_bytes() -> u64 { std::fs::read_to_string("/sys/bus/spi/devices/spi0.0/statistics/bytes_tx").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0) }
fn bench(sc: &mut Screen) {
    let (mut ui, mut demo) = (Ui::new(), Demo::new());
    ui.sound_on = false;
    let mut part = |ui: &mut Ui, name: &str, secs: f32, act: &mut dyn FnMut(&mut Ui, u32)| {
        let (b0, m0) = (panel_bytes(), panel_msgs());
        let (t0, mut last, mut n, mut draw, mut worst, mut k) = (Instant::now(), Instant::now(), 0u32, 0.0f32, 0.0f32, 0);
        while t0.elapsed().as_secs_f32() < secs {
            if t0.elapsed().as_millis() as u32 / 300 >= k { act(ui, k); k += 1; }
            sc.wait(LEAD);
            let dt = last.elapsed().as_secs_f32(); last = Instant::now();
            if n > 2 { worst = worst.max(dt); }
            for a in std::mem::take(&mut ui.acts) { for e in demo.act(a) { ui.ev(e); } }
            if name != "falling code" { for e in demo.tick(9.0) { if !matches!(e, Ev::New { .. } | Ev::Stage(_)) { ui.ev(e); } } }
            ui.touch(); ui.step(dt.min(0.05));
            let d = Instant::now(); ui.draw(); draw += d.elapsed().as_secs_f32();
            if sc.show(&ui.cv) { n += 1; } else { std::thread::sleep(Duration::from_millis(2)); }
        }
        std::thread::sleep(Duration::from_millis(60));
        let sent = (panel_bytes() - b0) as f32 / t0.elapsed().as_secs_f32();
        println!("{name:<22} panel: {:>4.0} KB/s, {:>4.1} full frames/s, {:>4} sends | {:>5.1} fps   drawing {:>4.1} ms   slowest {:>5.1} ms   ({n} drawn)", sent / 1024.0, sent / (W * H * 2) as f32, panel_msgs() - m0, n as f32 / t0.elapsed().as_secs_f32(), draw * 1000.0 / n.max(1) as f32, worst * 1000.0);
    };
    part(&mut ui, "falling code", 2.5, &mut |_, _| {});
    part(&mut ui, "moving in the list", 3.0, &mut |u, _| u.key(Key::Down));
    part(&mut ui, "page wipes", 3.0, &mut |u, k| u.key(if k % 2 == 0 { Key::Enter } else { Key::Esc }));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [a, d, rest @ ..] = &args[..] && a == "--sim" { return sim(d, rest.iter().any(|x| x == "--live")); }
    // SAFETY: the handler only sets a flag.
    unsafe { for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] { libc::signal(s, on_signal as *const () as usize); } libc::signal(libc::SIGPIPE, libc::SIG_IGN); }
    let mut sc = match Screen::open() { Ok(s) => s, Err(e) => { eprintln!("matrix-client: {e}"); std::process::exit(1) } };
    if args.first().is_some_and(|a| a == "--bench") { return bench(&mut sc); }
    let keys = env_paths(&["LV_LINUX_KEYBOARD_DEVICE", "APPLAUNCH_LINUX_KEYBOARD_DEVICE"], &["/dev/input/cardputer-zero-internal", "/dev/input/by-path/platform-3f804000.i2c-event"]);
    let Some(mut kb) = open(&keys, libc::O_RDONLY | libc::O_NONBLOCK) else { eprintln!("matrix-client: no keyboard"); std::process::exit(1) };
    // Gh0st's shell link: absent on stock
    let link: RawFd = std::env::var("GH0ST_SHELL_FD").ok().and_then(|s| s.parse().ok()).unwrap_or(-1);
    let send = |m: &str| if link >= 0 { unsafe { libc::send(link, m.as_ptr().cast(), m.len(), libc::MSG_NOSIGNAL); } };
    if link >= 0 { unsafe { libc::fcntl(link, libc::F_SETFD, libc::FD_CLOEXEC); } send("hello\t5"); }

    let mut ui = Ui::new();
    ui.clock = clock();
    load(&mut ui);
    let mut back = Back::new(args.first().is_some_and(|a| a == "--demo"));
    let mut saved = (ui.sound_on, ui.club_asked);
    let (mut paused, mut last) = (false, Instant::now());
    let mut name = [0u8; 64];
    // SAFETY: EVIOCGNAME(64) fills our buffer.
    unsafe { libc::ioctl(kb, 0x8040_4506_u32 as _, name.as_mut_ptr()); }
    let own = String::from_utf8_lossy(&name).contains("tca8418");
    let map = std::env::var("APPLAUNCH_LINUX_KEYBOARD_MAP").ok().or_else(|| own.then(|| "/usr/share/keymaps/tca8418_keypad_m5stack_keymap.map".into())).and_then(|p| std::fs::read_to_string(p).ok());
    let mut typed = Keys::new(own, map.as_deref());
    while !ui.quit && !STOP.load(Ordering::Relaxed) {
        let to_minute = 60_000 - (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() % 60_000) as i32;
        let wait = if paused { -1 } else if ui.moving() { 0 } else { ui.next().into_iter().chain(back.next()).reduce(f32::min).map_or(to_minute, |s| ((s * 1000.0) as i32 + 1).min(to_minute)) };
        let mut p = [libc::pollfd { fd: if paused { -1 } else { kb }, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: link, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: back.fd(), events: libc::POLLIN, revents: 0 }];
        let asleep = !ui.moving();
        if !asleep && !paused { sc.wait(LEAD); }
        // SAFETY: three valid pollfds; a negative fd is skipped.
        unsafe { libc::poll(p.as_mut_ptr(), 3, wait); }
        // after a sleep only the timers may see the time that passed, not the motion
        let gone = last.elapsed().as_secs_f32();
        last = Instant::now();
        if asleep { ui.step(gone).then(|| ui.touch()); }
        if p[0].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 { break; }
        if p[0].revents & libc::POLLIN != 0 {
            let mut b = [0u8; 24 * 32];
            // SAFETY: reads into our buffer.
            let n = unsafe { libc::read(kb, b.as_mut_ptr().cast(), b.len()) }.max(0) as usize;
            for e in b[..n].chunks_exact(24) {
                let (ty, code, val) = (u16::from_ne_bytes([e[16], e[17]]), u16::from_ne_bytes([e[18], e[19]]), i32::from_ne_bytes(e[20..24].try_into().unwrap()));
                if ty != 1 { continue; }
                if let Some(k) = typed.press(code, val) { ui.key(k); }
            }
        }
        if p[1].revents & libc::POLLIN != 0 {
            let mut b = [0u8; 8192];
            // SAFETY: reads one packet into our buffer.
            let n = unsafe { libc::recv(link, b.as_mut_ptr().cast(), b.len(), libc::MSG_DONTWAIT) }.max(0) as usize;
            match String::from_utf8_lossy(&b[..n]).split('\t').next() {
                Some("pause") if !paused => { paused = true; unsafe { libc::close(kb); } send("paused"); }
                Some("resume") if paused => {
                    if let Some(k) = open(&keys, libc::O_RDONLY | libc::O_NONBLOCK) { kb = k; } else { break }
                    (paused, sc.all) = (false, true);
                    ui.touch();
                }
                _ => {}
            }
        }
        if paused { continue; }
        if saved != (ui.sound_on, ui.club_asked) { saved = (ui.sound_on, ui.club_asked); save_settings(&ui); }
        back.turn(&mut ui, gone);
        let now = clock();
        if now != ui.clock { ui.clock = now; ui.touch(); }
        if ui.step(if asleep { 0.0 } else { gone.min(0.05) }) {
            ui.draw();
            if !sc.show(&ui.cv) && ui.moving() { std::thread::sleep(Duration::from_millis(8)); }
        }
        for s in std::mem::take(&mut ui.sounds) { play(s); }
    }
}
