//! Mixes effects, speech and music in software, so it can also be recorded.
use glam::Vec3;
use thunder_brigade::{assets::{audio::{self, Sound}, cach::Archive}, sim::right};
use lewton::inside_ogg::OggStreamReader;
use std::{collections::HashMap, io::Cursor, sync::{Arc, Mutex}};

pub const RATE: u32 = 48000;
const VOICES: usize = 40;

struct Voice { sound: Arc<Sound>, at: f64, speed: f64, gain: [f32; 2] }
/// `ogg` is absent for music from the CD, which is all in `buf` already.
struct Music { ogg: Option<OggStreamReader<Cursor<Vec<u8>>>>, data: Vec<u8>, buf: Sound, at: f64 }

#[derive(Default)]
pub struct Mixer { voices: Vec<Voice>, speech: Option<Voice>, engine: Option<Voice>, music: Option<Music>, film: Option<Voice>, pub paused: bool }

impl Voice {
    fn new(sound: Arc<Sound>, gain: [f32; 2]) -> Self { Voice { speed: sound.rate as f64 / RATE as f64, sound, at: 0.0, gain } }
    /// Adds this voice to the mix; false once it has ended.
    fn add(&mut self, out: &mut [f32], level: f32, repeat: bool) -> bool {
        let n = self.sound.samples.len() / self.sound.channels;
        if n < 2 { return false; }
        for f in out.chunks_exact_mut(2) {
            if self.at >= (n - 1) as f64 { if !repeat { return false; } self.at %= (n - 1) as f64; }
            let s = sample(&self.sound, self.at);
            for c in 0..2 { f[c] += s[c] * self.gain[c] * level; }
            self.at += self.speed;
        }
        true
    }
}

fn sample(s: &Sound, at: f64) -> [f32; 2] {
    let (i, t, ch) = (at as usize, at.fract() as f32, s.channels);
    let get = |c: usize| { let (a, b) = (s.samples[i * ch + c] as f32, s.samples[(i + 1) * ch + c] as f32); (a + (b - a) * t) / 32768.0 };
    let l = get(0);
    [l, if ch > 1 { get(1) } else { l }]
}

impl Music {
    fn new(data: Vec<u8>) -> Option<Self> {
        if data.starts_with(b"RIFF") { return Some(Music { ogg: None, buf: audio::wav(&data).ok()?, data: vec![], at: 0.0 }); }
        let ogg = OggStreamReader::new(Cursor::new(data.clone())).ok()?;
        let buf = Sound { rate: ogg.ident_hdr.audio_sample_rate, channels: ogg.ident_hdr.audio_channels as usize, ..Default::default() };
        (1..=2).contains(&buf.channels).then_some(Music { ogg: Some(ogg), data, buf, at: 0.0 })
    }
    fn add(&mut self, out: &mut [f32], level: f32) -> bool {
        let step = self.buf.rate as f64 / RATE as f64;
        for f in out.chunks_exact_mut(2) {
            while self.at as usize + 1 >= self.buf.samples.len() / self.buf.channels {
                let Some(ogg) = &mut self.ogg else { if self.buf.samples.len() < 8 { return false; } self.at = 0.0; continue };
                // Keep the last frame, so that packets join up smoothly.
                let used = self.at as usize;
                self.buf.samples.drain(..(used * self.buf.channels).min(self.buf.samples.len()));
                self.at -= used as f64;
                match ogg.read_dec_packet_itl() {
                    Ok(Some(p)) => self.buf.samples.extend(p),
                    Ok(None) => match OggStreamReader::new(Cursor::new(self.data.clone())) { Ok(o) => *ogg = o, Err(_) => return false },
                    Err(_) => return false,
                }
            }
            let s = sample(&self.buf, self.at);
            for c in 0..2 { f[c] += s[c] * level; }
            self.at += step;
        }
        true
    }
}

impl Mixer {
    /// Fills interleaved stereo.
    pub fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        if self.film.as_mut().is_some_and(|v| !v.add(out, 0.6, false)) { self.film = None; }
        // Music steps back while someone is talking.
        let level = if self.speech.is_some() { 0.22 } else { 0.42 };
        if self.music.as_mut().is_some_and(|m| !m.add(out, level)) { self.music = None; }
        if self.paused { return; }
        self.voices.retain_mut(|v| v.add(out, 0.6, false));
        if self.speech.as_mut().is_some_and(|v| !v.add(out, 1.0, false)) { self.speech = None; }
        if let Some(e) = &mut self.engine { e.add(out, 0.16, true); }
        for s in out { *s = s.clamp(-1.0, 1.0); }
    }
}

/// The game's side: looks sounds up and places them around the listener.
pub struct Audio { pub mixer: Arc<Mutex<Mixer>>, sounds: HashMap<String, Arc<Sound>> }

impl Audio {
    pub fn load(a: &Archive) -> Self {
        let sounds = a.names.keys().filter_map(|n| Some((n.clone(), Arc::new(audio::effect(a.named(n).ok()?).ok()?)))).collect();
        Audio { mixer: Arc::default(), sounds }
    }
    fn with(&self, f: impl FnOnce(&mut Mixer)) { if let Ok(mut m) = self.mixer.lock() { f(&mut m) } }
    pub fn play(&self, name: &str, gain: f32) { self.start(name, [gain; 2]); }
    fn start(&self, name: &str, gain: [f32; 2]) {
        let Some(s) = self.sounds.get(name) else { return };
        self.with(|m| { if m.voices.len() >= VOICES { m.voices.remove(0); } m.voices.push(Voice::new(s.clone(), gain)); });
    }
    pub fn play_at(&self, name: &str, at: Vec3, ear: Vec3, yaw: f32) {
        let Some(s) = self.sounds.get(name) else { return };
        let (d, full) = (at.distance(ear), (s.range / 64.0).clamp(40.0, 400.0));
        let gain = full / d.max(full);
        if gain < 0.04 { return; }
        let pan = (at - ear).normalize_or_zero().dot(right(yaw)) * 0.7 * (d / 30.0).min(1.0);
        self.start(name, [gain * (1.0 - pan).min(1.0), gain * (1.0 + pan).min(1.0)]);
    }
    pub fn say(&self, wav: Option<Vec<u8>>) { if let Some(s) = wav.and_then(|w| audio::wav(&w).ok()) { self.with(|m| m.speech = Some(Voice::new(Arc::new(s), [1.0; 2]))); } }
    pub fn music(&self, ogg: Option<Vec<u8>>) { let t = ogg.and_then(Music::new); self.with(|m| m.music = t); }
    /// `effort` 0 to 1 sets the pitch; `None` stops the engine.
    pub fn engine(&self, effort: Option<f32>) {
        let Some(s) = self.sounds.get("Engine01") else { return };
        self.with(|m| match effort {
            None => m.engine = None,
            Some(e) => { let base = s.rate as f64 / RATE as f64; m.engine.get_or_insert_with(|| Voice::new(s.clone(), [1.0; 2])).speed = base * (0.8 + 0.6 * e as f64); }
        });
    }
    /// Silences everything else, and plays a film's sound if it has any.
    pub fn film(&self, s: Option<Sound>) { self.with(|m| *m = Mixer { film: s.map(|s| Voice::new(Arc::new(s), [1.0; 2])), ..Default::default() }); }
    /// How far into the film's sound we are, in seconds; 0 once it's over.
    pub fn film_time(&self) -> f32 { self.mixer.lock().ok().and_then(|m| m.film.as_ref().map(|v| (v.at / v.sound.rate as f64) as f32)).unwrap_or(0.0) }
    pub fn pause(&self, on: bool) { self.with(|m| m.paused = on); }
}

pub struct Out(pub Arc<Mutex<Mixer>>, pub Vec<f32>);
impl sdl3::audio::AudioCallback<f32> for Out {
    fn callback(&mut self, stream: &mut sdl3::audio::AudioStream, want: i32) {
        self.1.resize(want.max(0) as usize & !1, 0.0);
        if let Ok(mut m) = self.0.lock() { m.mix(&mut self.1); }
        let _ = stream.put_data_f32(&self.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voices_pan_play_once_and_end() {
        let s = Arc::new(Sound { rate: RATE, channels: 1, samples: vec![16384; 11], ..Default::default() });
        let mut m = Mixer { voices: vec![Voice::new(s, [1.0, 0.5])], ..Default::default() };
        let mut out = [0.0; 40];
        m.mix(&mut out);
        assert!((out[0] - 0.3).abs() < 1e-5 && (out[1] - 0.15).abs() < 1e-5);
        assert!(out[20..].iter().all(|v| *v == 0.0) && m.voices.is_empty());
    }
    #[test]
    fn films_play_alone_and_tell_the_time() {
        let sound = || Sound { rate: RATE / 2, channels: 1, samples: vec![16384; 101], ..Default::default() };
        let a = Audio { mixer: Arc::default(), sounds: HashMap::new() };
        a.with(|m| { m.speech = Some(Voice::new(Arc::new(sound()), [1.0; 2])); m.paused = true; });
        a.film(Some(sound()));
        let mut out = [0.0; 200];
        a.with(|m| m.mix(&mut out));
        assert!(out.iter().all(|v| (v - 0.3).abs() < 1e-5));
        assert!((a.film_time() - 100.0 / RATE as f32).abs() < 1e-6);
        for _ in 0..2 { a.with(|m| m.mix(&mut out)); }
        assert!(out.iter().all(|v| *v == 0.0) && a.film_time() == 0.0);
    }
}
