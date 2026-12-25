//! Every connected controller is kept open, and the one used last is followed.
use crate::input::{PadState, read_pad, steam_handle};
use sdl3::{GamepadSubsystem, event::Event, gamepad::Gamepad, joystick::JoystickId};

/// A stick or trigger this far over is in use, and resting drift isn't. It has
/// to come back under half of it before it counts again.
const USED: u16 = 16384;

struct Pad {
    pad: Gamepad, id: JoystickId,
    /// The sticks' and triggers' axes that are over, one bit each.
    over: u8,
    /// As it was at the last read.
    seen: PadState,
}

pub struct Pads {
    sys: GamepadSubsystem,
    /// Most recently used first, so the first is the one followed.
    open: Vec<Pad>,
    read: Option<JoystickId>,
}

impl Pads {
    pub fn new(sys: GamepadSubsystem) -> Self { Pads { sys, open: vec![], read: None } }
    pub fn active(&self) -> Option<&Gamepad> { self.open.first().map(|p| &p.pad) }

    /// Keeps up with controllers coming, going and being used. True if the one
    /// being followed was unplugged.
    pub fn event(&mut self, e: &Event) -> bool {
        let find = |open: &[Pad], id| open.iter().position(|p| p.id == id);
        match *e {
            Event::GamepadAdded { which, .. } if find(&self.open, which).is_none() => if let Ok(pad) = self.sys.open(which) {
                eprintln!("Controller: {}{}", pad.name().unwrap_or_default(), if steam_handle(&pad) != 0 { " (through Steam Input)" } else { "" });
                let seen = read_pad(&pad);
                self.open.push(Pad { pad, id: which, over: 0, seen });
            },
            Event::GamepadRemoved { which, .. } => if let Some(i) = find(&self.open, which) {
                self.open.remove(i);
                return i == 0;
            },
            Event::GamepadButtonDown { which, .. } => if let Some(i) = find(&self.open, which) { self.follow(i); },
            Event::GamepadAxisMotion { which, axis, value, .. } => if let Some(i) = find(&self.open, which) {
                let (bit, over) = (1 << axis as u8, &mut self.open[i].over);
                if value.unsigned_abs() <= USED / 2 { *over &= !bit; }
                else if value.unsigned_abs() > USED && *over & bit == 0 {
                    *over |= bit;
                    self.follow(i);
                }
            },
            _ => {}
        }
        false
    }

    fn follow(&mut self, i: usize) {
        if i == 0 { return; }
        let _ = self.open[0].pad.set_rumble(0, 0, 0);
        self.open[..=i].rotate_right(1);
    }

    /// The followed controller now. `was` is the caller's previous state, for
    /// press edges: after a change of controller it becomes what the new one was
    /// doing at the last read, so only what's newly down counts as a press.
    pub fn read(&mut self, was: &mut PadState) -> Option<PadState> {
        let id = self.open.first()?.id;
        if self.read.replace(id) != Some(id) { *was = self.open[0].seen; }
        for p in &mut self.open { p.seen = read_pad(&p.pad); }
        Some(self.open[0].seen)
    }

    pub fn rumble(&mut self, low: u16, high: u16, ms: u32) {
        if let Some(p) = self.open.first_mut() { let _ = p.pad.set_rumble(low, high, ms); }
    }
}
