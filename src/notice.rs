//! Says why the game can't go on when there's no terminal to say it in. It draws
//! with SDL's own letters, as the original's come from the player's copy. SDL's
//! message box won't do: on Wayland it needs another program, and a controller
//! can't close it.
#[cfg(not(windows))]
use {sdl3::{event::Event, pixels::Color, render::FPoint}, std::time::{Duration, Instant}};

/// Letters in a line, and the size of one with the space below it.
#[cfg(any(test, not(windows)))]
const WIDE: usize = 60;
pub const LETTER: (f32, f32) = (8.0, 12.0);

/// Splits text into lines of `wide` letters. Whatever has no spaces is cut.
pub fn wrap(text: &str, wide: usize) -> Vec<String> {
    let mut out = vec![];
    for t in text.lines() {
        let mut line = String::new();
        for word in t.split(' ') {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > wide { out.push(std::mem::take(&mut line)); }
            if !line.is_empty() { line.push(' '); }
            for c in word.chars() {
                if line.chars().count() == wide { out.push(std::mem::take(&mut line)); }
                line.push(c);
            }
        }
        out.push(line);
    }
    out
}

/// Shows a message until a key, a button or the window's own cross is pressed.
/// On Windows a message box does this.
#[cfg(not(windows))]
pub fn show(text: &str) -> Result<(), String> {
    fn err(e: impl ToString) -> String { e.to_string() }
    let lines = wrap(&format!("{text}\n\nPress any key or button to close."), WIDE);
    let sdl = sdl3::init().map_err(err)?;
    let pads = sdl.gamepad().map_err(err)?;
    let window = sdl.video().map_err(err)?.window("Thunder Brigade", 1024, 576).resizable().high_pixel_density().build().map_err(err)?;
    let (mut canvas, mut events, mut open, begun) = (window.into_canvas(), sdl.event_pump().map_err(err)?, vec![], Instant::now());
    loop {
        for e in events.poll_iter() {
            match e {
                Event::Quit { .. } => return Ok(()),
                Event::GamepadAdded { which, .. } => open.extend(pads.open(which)),
                // The press that started the game mustn't close this.
                Event::KeyDown { .. } | Event::MouseButtonDown { .. } | Event::GamepadButtonDown { .. } if begun.elapsed() > Duration::from_millis(700) => return Ok(()),
                _ => {}
            }
        }
        let (w, h) = canvas.output_size().map_err(err)?;
        let (wide, tall) = (WIDE as f32 * LETTER.0, lines.len() as f32 * LETTER.1);
        let s = (w as f32 / (wide + 32.0)).min(h as f32 / (tall + 32.0));
        // Whole sizes look best, if it isn't too small for them.
        let s = if s >= 1.0 { s.floor() } else { s };
        canvas.set_scale(1.0, 1.0).map_err(err)?;
        canvas.set_draw_color(Color::RGB(12, 16, 28));
        canvas.clear();
        canvas.set_scale(s, s).map_err(err)?;
        canvas.set_draw_color(Color::RGB(225, 230, 240));
        let (x, y) = ((w as f32 / s - wide) / 2.0, (h as f32 / s - tall) / 2.0);
        for (i, l) in lines.iter().enumerate() { canvas.draw_debug_text(l, FPoint::new(x, y + i as f32 * LETTER.1)).map_err(err)?; }
        canvas.present();
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_text_is_split_between_words_or_cut() {
        let t = format!("{} b\n\nc {}", "a".repeat(WIDE - 1), "d".repeat(WIDE + 5));
        let l = wrap(&t, WIDE);
        assert_eq!(l[..4], ["a".repeat(WIDE - 1), "b".into(), String::new(), "c".into()]);
        assert_eq!(l[4..], ["d".repeat(WIDE), "d".repeat(5)]);
        assert!(l.iter().all(|l| l.chars().count() <= WIDE));
    }
}
