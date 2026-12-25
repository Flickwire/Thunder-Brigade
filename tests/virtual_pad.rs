//! Drives the real SDL gamepad path with virtual controllers.
use thunder_brigade::{input::{PadState, read_pad, steam_handle}, pads::Pads};
use sdl3::{EventPump, gamepad::Gamepad};
use sdl3_sys::{gamepad::*, joystick::*};
use std::{ffi::c_void, sync::atomic::{AtomicU32, Ordering::SeqCst}};

/// The strength of each controller's rumble, as last set.
static SHAKING: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
unsafe extern "C" fn rumble(n: *mut c_void, low: u16, _: u16) -> bool { SHAKING[n as usize].store(low as u32, SeqCst); true }

fn attach(n: usize) -> (SDL_JoystickID, *mut SDL_Joystick) {
    let mut desc = SDL_VirtualJoystickDesc::default();
    desc.r#type = SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16;
    desc.naxes = SDL_GAMEPAD_AXIS_COUNT.0 as u16;
    desc.nbuttons = SDL_GAMEPAD_BUTTON_COUNT.0 as u16;
    desc.userdata = n as *mut c_void;
    desc.Rumble = Some(rumble);
    unsafe {
        let id = SDL_AttachVirtualJoystick(&desc);
        assert_ne!(id.0, 0);
        (id, SDL_OpenJoystick(id))
    }
}

#[test]
fn virtual_controller_reaches_intent() {
    unsafe { std::env::set_var("SDL_VIDEO_DRIVER", "dummy") };
    let sdl = sdl3::init().unwrap();
    let pads = sdl.gamepad().unwrap();
    let (id, _) = attach(0);
    let pad = pads.open(id.into()).unwrap();
    let joy = unsafe { SDL_GetGamepadJoystick(pad.raw()) };
    unsafe {
        SDL_SetJoystickVirtualAxis(joy, SDL_GAMEPAD_AXIS_LEFTY.0, -32768);
        SDL_SetJoystickVirtualAxis(joy, SDL_GAMEPAD_AXIS_RIGHTX.0, 32767);
        SDL_SetJoystickVirtualAxis(joy, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER.0, 32767);
        SDL_SetJoystickVirtualButton(joy, SDL_GAMEPAD_BUTTON_SOUTH.0, true);
        SDL_SetJoystickVirtualButton(joy, SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER.0, true);
    }
    pads.update();
    let i = read_pad(&pad).intent(&PadState::default());
    assert!(i.drive.y > 0.99 && i.drive.x.abs() < 0.01, "{i:?}");
    assert!(i.aim_rate.x > 0.99 && i.fire && i.lift == 1.0 && i.weapon_step == 1, "{i:?}");
    assert_eq!(steam_handle(&pad), 0);
    unsafe { SDL_DetachVirtualJoystick(id) };
    drop(pad);
    // In the same test, as SDL may only be used from one thread.
    let mut events = sdl.event_pump().unwrap();
    events.poll_iter().count();
    the_one_used_last_is_followed(Pads::new(pads), &mut events);
}

fn the_one_used_last_is_followed(mut pads: Pads, events: &mut EventPump) {
    // Handles what SDL has to say; true if the followed controller was unplugged.
    let mut pump = |pads: &mut Pads| {
        unsafe { SDL_UpdateJoysticks() };
        events.poll_iter().fold(false, |gone, e| pads.event(&e) || gone)
    };
    let button = |j, b: SDL_GamepadButton, down| unsafe { assert!(SDL_SetJoystickVirtualButton(j, b.0, down)) };
    let axis = |j, a: SDL_GamepadAxis, v| unsafe { assert!(SDL_SetJoystickVirtualAxis(j, a.0, v)) };
    let active = |pads: &Pads| pads.active().and_then(|p: &Gamepad| p.id().ok()).map(|i| sdl3::sys::joystick::SDL_JoystickID::from(i).0);
    let (south, east) = (SDL_GAMEPAD_BUTTON_SOUTH, SDL_GAMEPAD_BUTTON_EAST);
    let ((a, ja), (b, jb)) = (attach(0), attach(1));
    pump(&mut pads);
    assert_eq!(active(&pads), Some(a.0));
    let mut was = PadState::default();
    let mut read = |pads: &mut Pads| {
        let now = pads.read(&mut was).unwrap();
        let before = std::mem::replace(&mut was, now);
        (now.climb, now.climb && !before.climb)
    };
    // A button held on the first, then pressed on the second too: a new press.
    button(ja, south, true);
    pump(&mut pads);
    assert_eq!(read(&mut pads), (true, true));
    pads.rumble(1000, 1000, 5000);
    assert_eq!(SHAKING[0].load(SeqCst), 1000);
    button(jb, south, true);
    pump(&mut pads);
    assert_eq!((active(&pads), SHAKING[0].load(SeqCst)), (Some(b.0), 0));
    assert_eq!((read(&mut pads), read(&mut pads)), ((true, true), (true, false)));
    pads.rumble(2000, 2000, 5000);
    assert_eq!((SHAKING[0].load(SeqCst), SHAKING[1].load(SeqCst)), (0, 2000));
    // Drift and small movements take nothing over; a clear one does, once.
    axis(ja, SDL_GAMEPAD_AXIS_LEFTX, 9000);
    pump(&mut pads);
    assert_eq!(active(&pads), Some(b.0));
    axis(ja, SDL_GAMEPAD_AXIS_LEFTX, -30000);
    pump(&mut pads);
    assert_eq!(active(&pads), Some(a.0));
    // What was already down on it isn't pressed again.
    assert_eq!(read(&mut pads), (true, false));
    button(jb, east, true);
    axis(ja, SDL_GAMEPAD_AXIS_LEFTX, -29000);
    pump(&mut pads);
    assert_eq!(active(&pads), Some(b.0));
    axis(ja, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER, 32767);
    pump(&mut pads);
    assert_eq!(active(&pads), Some(a.0));
    // Losing another changes nothing; losing the followed one moves on.
    let (c, _) = attach(0);
    pump(&mut pads);
    assert_eq!(active(&pads), Some(a.0));
    unsafe { SDL_DetachVirtualJoystick(c) };
    assert!(!pump(&mut pads));
    assert_eq!(active(&pads), Some(a.0));
    unsafe { SDL_DetachVirtualJoystick(a) };
    assert!(pump(&mut pads));
    assert_eq!(active(&pads), Some(b.0));
    // The button still held on it from before isn't a new press.
    assert_eq!(read(&mut pads), (true, false));
    unsafe { SDL_DetachVirtualJoystick(b) };
    assert!(pump(&mut pads));
    assert!(pads.active().is_none() && pads.read(&mut was).is_none());
}
