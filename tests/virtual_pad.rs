//! Drives the real SDL gamepad path with a virtual controller.
use thunder_brigade::input::{PadState, read_pad, steam_handle};
use sdl3_sys::{gamepad::*, joystick::*};

#[test]
fn virtual_controller_reaches_intent() {
    unsafe { std::env::set_var("SDL_VIDEO_DRIVER", "dummy") };
    let sdl = sdl3::init().unwrap();
    let pads = sdl.gamepad().unwrap();
    let mut desc = SDL_VirtualJoystickDesc::default();
    desc.r#type = SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16;
    desc.naxes = SDL_GAMEPAD_AXIS_COUNT.0 as u16;
    desc.nbuttons = SDL_GAMEPAD_BUTTON_COUNT.0 as u16;
    let id = unsafe { SDL_AttachVirtualJoystick(&desc) };
    assert_ne!(id.0, 0);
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
}
