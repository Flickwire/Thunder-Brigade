//! Plays the original's films: the company logos, the intro and the ending.
use crate::{Shell, mixer::Audio, render::{Batch, Camera, Layers, Renderer, Scene}};
use glam::{Mat4, Vec3, Vec4};
use thunder_brigade::assets::{film::Film, source::Source};
use sdl3::{event::Event as Sdl, keyboard::Keycode};
use std::time::{Duration, Instant};

/// What the original shows as it starts: its publisher, its developer, the intro.
pub const OPENING: [&str; 3] = ["imagic", "bluemoon", "intro"];
pub const ENDING: [&str; 1] = ["outro"];

enum Left { Over, Skipped, Quit }

/// The copy's own setting to go straight to the menu. It doesn't affect the ending.
pub fn no_opening(src: &Source) -> bool { src.read("tbrigade.ini").is_ok_and(|d| disabled(&String::from_utf8_lossy(&d))) }

fn disabled(ini: &str) -> bool {
    let mut ours = false;
    for l in ini.lines().map(str::trim) {
        if l.starts_with('[') { ours = l.to_ascii_lowercase().starts_with("[kamajullinid]"); }
        else if ours && let Some((k, v)) = l.split_once('=') && k.trim().eq_ignore_ascii_case("DisableIntro") {
            return v.split(';').next().unwrap().trim().parse::<i32>().is_ok_and(|n| n != 0);
        }
    }
    false
}

/// Skipping a logo goes straight to the last film, as in the original.
fn after(i: usize, count: usize, skipped: bool) -> usize { if skipped { (i + 1).max(count - 1) } else { i + 1 } }

/// Plays films in turn; false if the window was closed.
pub fn play(sh: &mut Shell, src: &Source, sound: &Audio, names: &[&str]) -> Result<bool, String> {
    sh.sdl.mouse().set_relative_mouse_mode(&sh.window, false);
    sh.sdl.mouse().show_cursor(false);
    let (mut i, mut open) = (0, true);
    while open && i < names.len() {
        let left = show(sh, src, sound, names[i])?;
        i = after(i, names.len(), matches!(left, Left::Skipped));
        open = !matches!(left, Left::Quit);
    }
    sound.film(None);
    sh.sdl.mouse().show_cursor(true);
    Ok(open)
}

/// The time since the start, kept in step with the sound. The sound's own
/// position moves in jumps, and stops if there's no speaker or it has ended.
struct Clock { start: Instant, heard: f32 }
impl Clock {
    fn at(&mut self, now: Instant, heard: f32) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        if heard <= self.heard { return t; }
        self.heard = heard;
        if (t - heard).abs() < 0.04 { return t; }
        self.start = now.checked_sub(Duration::from_secs_f32(heard)).unwrap_or(now);
        heard
    }
}

/// Where a picture goes to fill the screen without changing shape.
fn fit(w: f32, h: f32, pic: (usize, usize)) -> [f32; 4] {
    let (pw, ph) = (pic.0 as f32, pic.1 as f32);
    let k = (w / pw).min(h / ph);
    [(w - pw * k) / 2.0, (h - ph * k) / 2.0, pw * k, ph * k]
}

fn show(sh: &mut Shell, src: &Source, sound: &Audio, name: &str) -> Result<Left, String> {
    // Not every copy has films, and the CD's need a codec that isn't here yet.
    let Some(mut film) = src.read(&format!("movies/{name}.avi")).ok().and_then(|d| Film::open(d).ok()) else { return Ok(Left::Over) };
    let _gl = sh.context()?;
    let mut r = Renderer::new(sh.gl())?;
    let (pic, length, white) = ((film.w, film.h), film.seconds(), [0.5; 2]);
    sound.film(film.sound.take());
    let (mut clock, mut shown) = (Clock { start: Instant::now(), heard: 0.0 }, None);
    loop {
        for e in sh.events.poll_iter() { match e {
            Sdl::Quit { .. } => return Ok(Left::Quit),
            Sdl::KeyDown { keycode: Some(Keycode::Escape | Keycode::Return | Keycode::Space), repeat: false, .. } | Sdl::MouseButtonDown { .. } | Sdl::GamepadButtonDown { .. } => return Ok(Left::Skipped),
            Sdl::GamepadAdded { which, .. } if sh.pad.is_none() => sh.pad = sh.pads.open(which).ok(),
            Sdl::GamepadRemoved { which, .. } if sh.pad.as_ref().and_then(|p| p.id().ok()) == Some(which) => sh.pad = None,
            _ => {}
        } }
        let t = clock.at(Instant::now(), sound.film_time());
        if t >= length { return Ok(Left::Over); }
        // Pictures that are already late are decoded, as later ones build on
        // them, but not shown.
        let n = ((t * film.fps) as usize).min(film.len() - 1);
        if shown != Some(n) {
            let Ok(px) = film.frame(n) else { return Ok(Left::Over) };
            r.set_film(pic.0, pic.1, px)?;
            shown = Some(n);
        }
        let size = sh.window.size_in_pixels();
        let ([x, y, w, h], none, mut b) = (fit(size.0 as f32, size.1 as f32, pic), Batch::new(white), Batch::new(white));
        b.image(x, y, w, h, [0.0, 0.0, 1.0, 1.0], Vec4::ONE);
        let cam = Camera { eye: Vec3::ZERO, view: Mat4::IDENTITY, proj: Mat4::IDENTITY };
        r.draw(size, &cam, &Scene { fog: Vec3::ZERO, fade: (0.0, 1.0), light: 1.0, time: 0.0, beam: false, studio: false, lamps: vec![] }, None, &[], &Layers { fx: &none, glass: &none, hud: &b })?;
        sh.window.gl_swap_window();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skipping_a_logo_goes_to_the_intro() {
        let n = OPENING.len();
        assert_eq!([after(0, n, false), after(1, n, false), after(2, n, false)], [1, 2, 3]);
        assert_eq!([after(0, n, true), after(1, n, true), after(2, n, true)], [2, 2, 3]);
        assert_eq!(after(0, 1, true), 1);
    }
    #[test]
    fn the_copy_can_turn_the_opening_off() {
        assert!(disabled("[kamajullinid]\r\nEnableLogging=0\t; x\r\ndisableintro = 1\t\t; Skips intro AVIs\r\n"));
        assert!(!disabled("[kamajullinid]\nDisableIntro=0\t\t\t; Skips intro 1\n"));
        assert!(!disabled("[other]\nDisableIntro=1\n[kamajullinid]\nDisableSounds=1\n"));
        assert!(!disabled("") && !disabled("[kamajullinid]\nDisableIntro"));
    }
    #[test]
    fn pictures_keep_their_shape() {
        assert_eq!(fit(1280.0, 720.0, (512, 384)), [160.0, 0.0, 960.0, 720.0]);
        assert_eq!(fit(600.0, 800.0, (512, 384)), [0.0, 175.0, 600.0, 450.0]);
    }
    #[test]
    fn the_picture_follows_the_sound() {
        let start = Instant::now();
        let mut c = Clock { start, heard: 0.0 };
        let at = |ms| start + Duration::from_millis(ms);
        // Without sound, or with sound in step, time just passes.
        assert!((c.at(at(500), 0.0) - 0.5).abs() < 1e-4);
        assert!((c.at(at(1000), 0.98) - 1.0).abs() < 1e-4);
        // Late sound holds the picture back, and it carries on from there.
        assert!((c.at(at(2000), 1.5) - 1.5).abs() < 1e-4);
        assert!((c.at(at(2100), 1.5) - 1.6).abs() < 1e-4);
        assert!((c.at(at(9100), 0.0) - 8.6).abs() < 1e-3);
    }
}
