pub mod demo;
pub mod gfx;
pub mod keys;
pub mod model;
pub mod ui;

/// The same UI in a browser, to try it on a PC.
#[cfg(target_arch = "wasm32")]
mod web {
    use crate::{demo::Demo, gfx::*, ui::*};
    use std::cell::RefCell;
    struct S { ui: Ui, demo: Demo, rgba: Vec<u8>, lut: [u16; 512] }
    thread_local! { static S: RefCell<S> = RefCell::new(S { ui: fresh(), demo: Demo::new(), rgba: vec![255; (W * H * 4) as usize], lut: lut565() }); }
    fn fresh() -> Ui { let mut u = Ui::new(); u.ev(crate::model::Ev::Verified(true)); u }
    /// Below 0x100000 a character, above it a named key.
    #[unsafe(no_mangle)]
    pub extern "C" fn key(k: u32) {
        let k = match k { 0x110000 => Key::Up, 0x110001 => Key::Down, 0x110002 => Key::Left, 0x110003 => Key::Right, 0x110004 => Key::Enter,
            0x110005 => Key::Esc, 0x110006 => Key::Back, 0x110007 => Key::Tab, c => Key::Char(char::from_u32(c).unwrap_or(' ')) };
        S.with_borrow_mut(|s| s.ui.key(k));
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn step(ms: f32) -> *const u8 {
        S.with_borrow_mut(|s| {
            if s.ui.quit { (s.ui, s.demo) = (fresh(), Demo::new()); }
            for a in std::mem::take(&mut s.ui.acts) { for e in s.demo.act(a) { s.ui.ev(e); } }
            for e in s.demo.tick(ms / 1000.0) { s.ui.ev(e); }
            if !s.ui.step(ms / 1000.0) { return std::ptr::null(); }
            s.ui.draw();
            for (i, o) in s.rgba.chunks_exact_mut(4).enumerate() { let c = s.ui.cv.color(i, &s.lut); (o[0], o[1], o[2]) = ((c >> 11 << 3) as u8, (c >> 5 << 2) as u8, (c << 3) as u8); }
            s.rgba.as_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn sound() -> i32 { S.with_borrow_mut(|s| if s.ui.sounds.is_empty() { -1 } else { s.ui.sounds.remove(0) as i32 }) }
}
