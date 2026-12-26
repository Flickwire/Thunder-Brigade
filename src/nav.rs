//! What the player does in menus and windows, whichever device it's done with.
use glam::{Vec2, vec2};
use sdl3::{event::Event, keyboard::{Keycode, Mod}, mouse::MouseButton, video::Window};
use std::time::{Duration, Instant};
use crate::binds::Raw;
use thunder_brigade::input::PadState;

/// One frame's worth of input.
#[derive(Default)]
pub struct Nav {
    pub x: i32, pub y: i32, pub ok: bool, pub back: bool, pub wheel: i32,
    /// The pointer was moved; its button was pressed.
    pub moved: bool, pub click: bool,
    /// Typing: new text, and how much to take away.
    pub text: String, pub erase: usize,
    pub key: Option<Keycode>, /// Held down with it.
    pub alt: bool, pub shift: bool,
    /// The key or button pressed, whichever it is, for choosing one.
    pub raw: Option<Raw>,
    /// What of `x`, `y`, `ok` and `back` the controller put there.
    pub pad: (i32, i32, bool, bool),
}

/// What carries over from one frame to the next.
pub struct Hands {
    /// The pointer, in pixels, and whether its button is down.
    pub at: Vec2, pub held: bool,
    /// The controller was used last.
    pub pad: bool,
    pub was: PadState, /// As it was the frame before, for press edges.
    pub before: PadState, lean: (i32, i32), since: Instant,
}

impl Default for Hands { fn default() -> Self { Hands { at: Vec2::splat(-1.0), held: false, pad: false, was: PadState::default(), before: PadState::default(), lean: (0, 0), since: Instant::now() } } }

impl Hands {
    /// `pad` is the controller as it is now, so that a button that is still down
    /// from the last screen does nothing in this one.
    pub fn new(pad: Option<PadState>) -> Self { Hands { pad: pad.is_some(), was: pad.unwrap_or_default(), before: pad.unwrap_or_default(), ..Default::default() } }
    pub fn event(&mut self, nav: &mut Nav, e: &Event, w: &Window) {
        let size = (w.size_in_pixels().0 as f32 / w.size().0.max(1) as f32, w.size_in_pixels().1 as f32 / w.size().1.max(1) as f32);
        match e {
            Event::KeyDown { keycode: Some(k), scancode, repeat: false, .. } => nav.raw = Some(Raw::Key(*k, *scancode)),
            Event::MouseButtonDown { mouse_btn, .. } => nav.raw = Some(Raw::Mouse(*mouse_btn)),
            Event::MouseWheel { y, .. } if *y != 0.0 => nav.raw = Some(Raw::Wheel(*y > 0.0)),
            _ => {}
        }
        match e {
            Event::KeyDown { keycode: Some(k), keymod, .. } => {
                self.pad = false;
                match *k {
                    Keycode::Up => nav.y -= 1, Keycode::Down => nav.y += 1, Keycode::Left => nav.x -= 1, Keycode::Right => nav.x += 1,
                    Keycode::Return | Keycode::KpEnter => nav.ok = true,
                    Keycode::Escape => nav.back = true,
                    Keycode::Backspace => nav.erase += 1,
                    _ => {}
                }
                (nav.key, nav.alt, nav.shift) = (Some(*k), keymod.intersects(Mod::LALTMOD | Mod::RALTMOD), keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD));
            }
            Event::TextInput { text, .. } => nav.text.push_str(text),
            Event::MouseMotion { x, y, .. } => { self.at = vec2(x * size.0, y * size.1); nav.moved = true; }
            Event::MouseButtonDown { x, y, mouse_btn: MouseButton::Left, .. } => { self.at = vec2(x * size.0, y * size.1); (nav.moved, nav.click, self.held, self.pad) = (true, true, true, false); }
            Event::MouseButtonUp { mouse_btn: MouseButton::Left, .. } => self.held = false,
            Event::MouseButtonDown { mouse_btn: MouseButton::Right, .. } => nav.back = true,
            Event::MouseWheel { y, .. } => nav.wheel -= y.signum() as i32,
            _ => {}
        }
    }
    /// Holding the stick or the pad repeats, so long lists don't need many flicks.
    pub fn pad(&mut self, nav: &mut Nav, now: PadState) {
        if now != PadState::default() && now != self.was { self.pad = true; }
        let part = |v: f32| if v.abs() > 0.5 { v.signum() as i32 } else { 0 };
        let mut lean = (part(now.left.x) + now.dpad[1] as i32 - now.dpad[3] as i32, now.dpad[2] as i32 - now.dpad[0] as i32 - part(now.left.y));
        if lean.1 != 0 { lean.0 = 0; }
        let fresh = lean != self.lean;
        if lean != (0, 0) && (fresh || Instant::now() > self.since) {
            (nav.pad.0, nav.pad.1) = (lean.0.signum(), lean.1.signum());
            nav.x += nav.pad.0;
            nav.y += nav.pad.1;
            self.since = Instant::now() + Duration::from_millis(if fresh { 400 } else { 110 });
        }
        self.lean = lean;
        (nav.pad.2, nav.pad.3) = (now.climb && !self.was.climb, now.descend && !self.was.descend);
        nav.ok |= nav.pad.2;
        nav.back |= nav.pad.3;
        self.before = std::mem::replace(&mut self.was, now);
    }
}

/// Typing into a field, with a limit on its length.
pub fn edit(t: &mut String, nav: &Nav, most: usize) {
    for _ in 0..nav.erase { t.pop(); }
    // The game's fonts only have the characters of western Europe.
    for c in nav.text.chars().filter(|c| !c.is_control() && (*c as u32) < 256) { if t.chars().count() < most { t.push(c); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_held_stick_steps_once_then_waits() {
        let (mut h, down) = (Hands::default(), PadState { left: vec2(0.2, -1.0), ..Default::default() });
        let mut n = Nav::default();
        for _ in 0..5 { h.pad(&mut n, down); }
        assert_eq!((n.x, n.y, h.pad), (0, 1, true));
        h.pad(&mut n, PadState::default());
        h.pad(&mut n, PadState { dpad: [true, false, false, false], climb: true, ..Default::default() });
        assert_eq!((n.y, n.ok, n.back), (0, true, false));
    }
    #[test]
    fn typing_keeps_to_what_the_fonts_have() {
        let mut t = "ab".to_string();
        edit(&mut t, &Nav { erase: 1, text: "é漢\nxyz".into(), ..Default::default() }, 4);
        assert_eq!(t, "aéxy");
    }
}
