//! Device-independent actions. The simulation only ever sees `Intent`.
//!
//! Pads arrive through SDL3. Under Steam Input that is Steam's virtual pad, so
//! every controller Steam supports works and stays remappable in the overlay.
//! Mouse and pad are summed rather than switched, so gyro-to-mouse works
//! alongside sticks.
use glam::{Vec2, vec2};
use sdl3::gamepad::{Axis, Button, Gamepad};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Intent {
    /// x = strafe right, y = forward; length at most 1.
    pub drive: Vec2,
    /// Rate aiming from a stick or keys: x = right, y = up; each -1..1.
    pub aim_rate: Vec2,
    /// Absolute aim change in radians, from mouse or gyro-as-mouse.
    pub aim_delta: Vec2,
    pub lift: f32,
    pub fire: bool,
    pub precise: bool,
    /// Aiming comes from keys, so turns build up and the nose levels itself.
    pub keys: bool,
    pub weapon_step: i32,
    /// A kind of weapon asked for by name.
    pub pick: Option<usize>,
    pub next_target: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub left: Vec2,
    pub right: Vec2,
    pub lt: f32,
    pub rt: f32,
    pub climb: bool,
    pub descend: bool,
    pub target: bool,
    pub prev: bool,
    pub next: bool,
    pub camera: bool,
    pub pause: bool,
    pub restart: bool,
    pub sensors: bool,
    pub map: bool,
    /// Wingman commands: up, right, down, left.
    pub dpad: [bool; 4],
}

/// Radial deadzone: keeps diagonals even and rescales so motion starts from 0.
pub fn deadzone(v: Vec2, dead: f32) -> Vec2 {
    let len = v.length();
    if len <= dead {
        return Vec2::ZERO;
    }
    v / len * ((len - dead) / (0.97 - dead)).min(1.0)
}

/// Softer near the centre for fine aim, still full rate at the edge.
pub fn aim_curve(v: Vec2) -> Vec2 {
    v * v.length()
}

/// Non-zero when Steam Input is providing this pad.
pub fn steam_handle(pad: &Gamepad) -> u64 {
    // SAFETY: `raw` is a live SDL_Gamepad for as long as `pad` is borrowed.
    unsafe { sdl3_sys::gamepad::SDL_GetGamepadSteamHandle(pad.raw()) }
}

pub fn read_pad(pad: &Gamepad) -> PadState {
    let ax = |a| (pad.axis(a) as f32 / 32767.0).clamp(-1.0, 1.0);
    // Steam applies the user's own deadzone; adding a large one spoils it.
    let dead = if steam_handle(pad) != 0 { 0.04 } else { 0.14 };
    let b = |b| pad.button(b);
    PadState {
        left: deadzone(vec2(ax(Axis::LeftX), -ax(Axis::LeftY)), dead),
        right: deadzone(vec2(ax(Axis::RightX), -ax(Axis::RightY)), dead),
        lt: ax(Axis::TriggerLeft).max(0.0),
        rt: ax(Axis::TriggerRight).max(0.0),
        climb: b(Button::South),
        descend: b(Button::East),
        target: b(Button::North),
        prev: b(Button::LeftShoulder),
        next: b(Button::RightShoulder),
        camera: b(Button::RightStick),
        pause: b(Button::Start),
        restart: b(Button::Back),
        sensors: b(Button::West),
        map: b(Button::LeftStick),
        dpad: [Button::DPadUp, Button::DPadRight, Button::DPadDown, Button::DPadLeft].map(b),
    }
}

impl PadState {
    /// `was` is the previous frame, for press edges.
    pub fn intent(&self, was: &PadState) -> Intent {
        Intent {
            drive: self.left,
            aim_rate: aim_curve(self.right),
            aim_delta: Vec2::ZERO,
            lift: self.climb as i32 as f32 - self.descend as i32 as f32,
            fire: self.rt > 0.25,
            precise: self.lt > 0.25,
            keys: false,
            pick: None,
            weapon_step: (self.next && !was.next) as i32 - (self.prev && !was.prev) as i32,
            next_target: self.target && !was.target,
        }
    }
}

impl Intent {
    pub fn merge(self, o: Intent) -> Intent {
        Intent {
            drive: (self.drive + o.drive).clamp_length_max(1.0),
            aim_rate: (self.aim_rate + o.aim_rate).clamp(Vec2::NEG_ONE, Vec2::ONE),
            aim_delta: self.aim_delta + o.aim_delta,
            lift: (self.lift + o.lift).clamp(-1.0, 1.0),
            fire: self.fire || o.fire,
            precise: self.precise || o.precise,
            keys: self.keys && o.aim_rate == Vec2::ZERO,
            weapon_step: self.weapon_step + o.weapon_step,
            pick: self.pick.or(o.pick),
            next_target: self.next_target || o.next_target,
        }
    }

    /// The next frame's controls, along with the mouse movement and presses that no
    /// sim tick has used yet. Held controls and rates are only ever the newest.
    pub fn then(self, now: Intent) -> Intent {
        Intent {
            aim_delta: self.aim_delta + now.aim_delta,
            weapon_step: self.weapon_step + now.weapon_step,
            pick: now.pick.or(self.pick),
            next_target: self.next_target || now.next_target,
            ..now
        }
    }

    /// Clears one-shot parts, once used or no longer wanted.
    pub fn held_only(mut self) -> Intent {
        self.aim_delta = Vec2::ZERO;
        self.weapon_step = 0;
        self.pick = None;
        self.next_target = false;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deadzone_is_radial_and_reaches_full() {
        assert_eq!(deadzone(vec2(0.1, 0.05), 0.14), Vec2::ZERO);
        assert!((deadzone(vec2(1.0, 0.0), 0.14).x - 1.0).abs() < 1e-6);
        assert!(deadzone(vec2(1.0, 1.0), 0.14).length() <= 1.0 + 1e-6);
        assert!(deadzone(vec2(0.15, 0.0), 0.14).x < 0.02);
    }
    #[test]
    fn mouse_turn_and_presses_are_the_same_however_frames_fall() {
        // Sim ticks in each frame, as at 240, 144, 60 and 30 frames a second.
        for ticks in [&[0, 1][..], &[1, 0, 1, 1, 1], &[2], &[4]] {
            let (mut waiting, mut turn, mut steps, mut targets, mut pick) = (Intent::default(), 0.0, 0, 0, None);
            for frame in 0..40 {
                let press = frame % 8 == 0;
                let now = Intent { aim_delta: vec2(0.01, 0.0), aim_rate: vec2(0.5, 0.0), weapon_step: press as i32, next_target: press, pick: (frame == 4).then_some(2), ..Default::default() };
                waiting = waiting.then(now);
                assert_eq!(waiting.aim_rate, now.aim_rate);
                for _ in 0..ticks[frame % ticks.len()] {
                    (turn, steps, targets, pick) = (turn + waiting.aim_delta.x, steps + waiting.weapon_step, targets + waiting.next_target as i32, pick.or(waiting.pick));
                    waiting = waiting.held_only();
                }
            }
            assert!((turn - 0.4).abs() < 1e-5, "{ticks:?} {turn}");
            assert_eq!((steps, targets, pick), (5, 5, Some(2)), "{ticks:?}");
        }
    }
    #[test]
    fn nothing_waits_through_a_pause() {
        let now = Intent { aim_delta: Vec2::ONE, weapon_step: 1, pick: Some(1), next_target: true, fire: true, ..Default::default() };
        let after = Intent::default().then(now).held_only().then(Intent::default());
        assert_eq!(after, Intent::default());
    }
    #[test]
    fn shoulder_steps_once_per_press() {
        let up = PadState::default();
        let down = PadState { next: true, ..up };
        assert_eq!(down.intent(&up).weapon_step, 1);
        assert_eq!(down.intent(&down).weapon_step, 0);
    }
}
