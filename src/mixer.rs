//! Mixes effects, speech and music in software, so it can also be recorded.
use glam::Vec3;
use thunder_brigade::assets::source::Later;
use thunder_brigade::{assets::{audio::{self, Sound}, cach::Archive}, sim::{forward, right}};
use crate::options::Options;
use lewton::inside_ogg::OggStreamReader;
use std::{collections::HashMap, io::Cursor, sync::{Arc, Mutex}};

pub const RATE: u32 = 48000;
/// As many as the original plays at once.
const VOICES: usize = 10;

struct Voice { sound: Arc<Sound>, at: f64, speed: f64, gain: [f32; 2] }
fn ratio(db: f32) -> f32 { 10f32.powf(db / 20.0) }
/// `ogg` is absent for music from the CD, which is all in `buf` already.
struct Music { ogg: Option<OggStreamReader<Cursor<Vec<u8>>>>, data: Vec<u8>, buf: Sound, at: f64 }

/// `levels` are for effects, music and speech, from 0 to 1.
pub struct Mixer { voices: Vec<Voice>, speech: Option<Voice>, engine: Option<Voice>, hums: Vec<(u64, Voice)>, music: Option<Music>, film: Option<Voice>, pub paused: bool, levels: [f32; 3],
    /// How many times speech and music were asked for, so that only the newest is
    /// used, and whether speech is still being read.
    asked: [u32; 2], coming: bool }
impl Default for Mixer { fn default() -> Self { Mixer { voices: vec![], speech: None, engine: None, hums: vec![], music: None, film: None, paused: false, levels: [1.0; 3], asked: [0; 2], coming: false } } }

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
        // Starting over has to bring some sound, or it would go on for ever.
        let mut over = false;
        for f in out.chunks_exact_mut(2) {
            while self.at as usize + 1 >= self.buf.samples.len() / self.buf.channels {
                let Some(ogg) = &mut self.ogg else { if self.buf.samples.len() < 8 { return false; } self.at = 0.0; continue };
                // Keep the last frame, so that packets join up smoothly.
                let used = self.at as usize;
                self.buf.samples.drain(..(used * self.buf.channels).min(self.buf.samples.len()));
                self.at -= used as f64;
                match ogg.read_dec_packet_itl() {
                    Ok(Some(p)) => { over &= p.is_empty(); self.buf.samples.extend(p) }
                    Ok(None) if !over => match OggStreamReader::new(Cursor::new(self.data.clone())) { Ok(o) => (*ogg, over) = (o, true), Err(_) => return false },
                    _ => return false,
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
        // Music steps back while someone is talking.
        let [effects, music, speech] = self.levels;
        if self.film.as_mut().is_some_and(|v| !v.add(out, 0.6 * effects, false)) { self.film = None; }
        let level = music * if self.speech.is_some() { 0.22 } else { 0.42 };
        if self.music.as_mut().is_some_and(|m| !m.add(out, level)) { self.music = None; }
        if self.paused { return; }
        self.voices.retain_mut(|v| v.add(out, 0.6 * effects, false));
        if self.speech.as_mut().is_some_and(|v| !v.add(out, speech, false)) { self.speech = None; }
        if let Some(e) = &mut self.engine { e.add(out, 0.6 * effects, true); }
        for h in &mut self.hums { h.1.add(out, 0.6 * effects, true); }
        for s in out { *s = s.clamp(-1.0, 1.0); }
    }
}

/// The game's side: looks sounds up and places them around the listener.
pub struct Audio { pub mixer: Arc<Mutex<Mixer>>, sounds: HashMap<String, Arc<Sound>>,
    /// Waits for files to be read, for recordings that must come out the same.
    pub wait: bool }

impl Audio {
    pub fn load(a: &Archive) -> Self {
        let sounds = a.names.keys().filter_map(|n| Some((n.clone(), Arc::new(audio::effect(a.named(n).ok()?).ok()?)))).collect();
        Audio { mixer: Arc::default(), sounds, wait: false }
    }
    fn with(&self, f: impl FnOnce(&mut Mixer)) { if let Ok(mut m) = self.mixer.lock() { f(&mut m) } }
    /// A sound without a place, such as the player's own guns.
    pub fn play(&self, name: &str, gain: f32) { if let Some(s) = self.sounds.get(name) { self.start(s, [gain * ratio(s.level); 2]); } }
    fn start(&self, s: &Arc<Sound>, gain: [f32; 2]) {
        self.with(|m| {
            m.voices.push(Voice::new(s.clone(), gain));
            // The loudest ones are kept.
            if m.voices.len() > VOICES && let Some(i) = (0..m.voices.len()).min_by(|&a, &b| { let g = |i: usize| m.voices[i].gain[0] + m.voices[i].gain[1]; g(a).total_cmp(&g(b)) }) { m.voices.remove(i); }
        });
    }
    /// How loud a sound is on each side, by the original's rules.
    fn placed(s: &Sound, at: Vec3, ear: Vec3, yaw: f32, db: f32) -> [f32; 2] {
        let to = at - ear;
        let mut level = s.level + db - 3.0 - 20.0 * (to.length() / s.range).max(1.0).log10();
        let flat = Vec3::new(to.x, 0.0, to.z).normalize_or(forward(yaw, 0.0));
        let from_right = flat.dot(right(yaw)).clamp(-1.0, 1.0).acos().to_degrees();
        // Quieter from behind.
        if flat.dot(forward(yaw, 0.0)) < 0.0 { level -= 6.0 * (1.0 - (from_right - 90.0).abs() / 90.0); }
        let balance = 20.0 * (1.0 / (0.125 + 0.75 * from_right / 180.0) - 1.0).log10();
        [ratio(level - balance.max(0.0)), ratio(level + balance.min(0.0))]
    }
    pub fn play_at(&self, name: &str, at: Vec3, ear: Vec3, yaw: f32, db: f32) {
        let Some(s) = self.sounds.get(name) else { return };
        let gain = Self::placed(s, at, ear, yaw, db);
        if gain[0].max(gain[1]) > 0.002 { self.start(s, gain); }
    }
    /// Sounds that go on for as long as they are asked for, each with its own key.
    pub fn hums(&self, list: &[(u64, &str, Vec3, f32)], ear: Vec3, yaw: f32) {
        self.with(|m| {
            m.hums.retain(|h| list.iter().any(|l| l.0 == h.0));
            for (key, name, at, db) in list {
                let Some(s) = self.sounds.get(*name) else { continue };
                let gain = Self::placed(s, *at, ear, yaw, *db);
                match m.hums.iter_mut().find(|h| h.0 == *key) { Some(h) => h.1.gain = gain, None => m.hums.push((*key, Voice::new(s.clone(), gain))) }
            }
        });
    }
    /// Speaks, instead of whatever was being said; `None` only stops that.
    /// Says something, once it has been read; or stops talking.
    pub fn say(&self, wav: Option<Later>) {
        self.with(|m| m.coming = wav.is_some());
        self.fetch(0, wav, |w| Some(Voice::new(Arc::new(audio::wav(&w).ok()?), [1.0; 2])), |m, v| { m.coming = false; std::mem::replace(&mut m.speech, v) });
    }
    pub fn talking(&self) -> bool { self.mixer.lock().is_ok_and(|m| m.coming || m.speech.is_some()) }
    /// Volumes as the player set them. Half way sounds half as loud.
    pub fn levels(&self, o: &Options) { let v = [o.effects, o.music, o.voice].map(|v| (v as f32 / 100.0).powi(2)); self.with(|m| m.levels = v); }
    pub fn music(&self, ogg: Option<Later>) { self.fetch(1, ogg, Music::new, |m, t| std::mem::replace(&mut m.music, t)); }
    /// Reads and unpacks a file away from the game, which would miss frames waiting
    /// for the disk. It's then put in place, if nothing newer was asked for.
    fn fetch<T: Send + 'static>(&self, kind: usize, file: Option<Later>, unpack: fn(Vec<u8>) -> Option<T>, put: fn(&mut Mixer, Option<T>) -> Option<T>) {
        let mut mine = 0;
        self.with(|m| { m.asked[kind] += 1; mine = m.asked[kind]; });
        let mixer = self.mixer.clone();
        let place = move |new: Option<T>| {
            // What it replaces is let go of after the mixer, which can't wait long.
            let _old = mixer.lock().ok().map(|mut m| if m.asked[kind] == mine { put(&mut m, new) } else { new });
        };
        let Some(f) = file else { return place(None) };
        let work = move || place(f.read().ok().and_then(unpack));
        match std::thread::Builder::new().name("sound file".into()).spawn(work) {
            Ok(t) => if self.wait { let _ = t.join(); },
            Err(e) => { eprintln!("{e}"); self.with(|m| m.coming = false); }
        }
    }
    /// The player's own engine, by the kind of tank and how hard it works, from 0
    /// to 1. `None` stops it.
    pub fn engine(&self, on: Option<(&str, f32)>) {
        let Some((kind, effort)) = on else { self.with(|m| m.engine = None); return };
        let (name, level) = match kind {
            "TTS" | "MTS" | "UTS1" | "UTS1+" => ("Engine03", -20.0),
            "TTS+" | "MTB" | "UTS2" => ("Engine05", -15.0),
            "TTB1" | "TTB2" | "MTH1" | "UTB" => ("Engine06", -7.0),
            "TTD" | "MTD" | "UTH" | "UTD" => ("Engine02", 0.0),
            _ => ("Engine01", -10.0),
        };
        let Some(s) = self.sounds.get(name) else { return };
        self.with(|m| {
            let e = m.engine.get_or_insert_with(|| Voice::new(s.clone(), [1.0; 2]));
            e.speed = s.rate as f64 / RATE as f64 * (0.8 + 0.4 * effort as f64);
            e.gain = [ratio(level + s.level) * (0.4 + 0.6 * effort); 2];
        });
    }
    /// Silences everything else, and plays a film's sound if it has any.
    pub fn film(&self, s: Option<Sound>) { self.with(|m| *m = Mixer { film: s.map(|s| Voice::new(Arc::new(s), [1.0; 2])), levels: m.levels, ..Default::default() }); }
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

/// The open sound output. The sdl3 crate frees the callback before it closes the
/// stream, while SDL's thread may still be mixing; halting it first waits for that.
pub struct Speaker<C: sdl3::audio::AudioCallback<f32>>(pub sdl3::audio::AudioStreamWithCallback<C>);
impl<C: sdl3::audio::AudioCallback<f32>> Drop for Speaker<C> { fn drop(&mut self) { let _ = self.0.pause(); } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_the_sound_waits_for_the_mixing() {
        use std::{sync::atomic::{AtomicBool, Ordering::SeqCst}, thread::sleep, time::Duration};
        #[derive(Default)]
        struct Seen { busy: AtomicBool, cut_off: AtomicBool }
        struct Slow(Arc<Seen>);
        impl sdl3::audio::AudioCallback<f32> for Slow {
            fn callback(&mut self, _: &mut sdl3::audio::AudioStream, _: i32) {
                let seen = self.0.clone();
                seen.busy.store(true, SeqCst);
                sleep(Duration::from_millis(100));
                seen.busy.store(false, SeqCst);
            }
        }
        impl Drop for Slow { fn drop(&mut self) { self.0.cut_off.store(self.0.busy.load(SeqCst), SeqCst); } }
        sdl3::hint::set("SDL_AUDIO_DRIVER", "dummy");
        let sdl = sdl3::init().unwrap();
        let spec = sdl3::audio::AudioSpec { freq: Some(RATE as i32), channels: Some(2), format: Some(sdl3::audio::AudioFormat::f32_sys()) };
        let seen = Arc::new(Seen::default());
        let s = Speaker(sdl.audio().unwrap().open_playback_stream(&spec, Slow(seen.clone())).unwrap());
        s.0.resume().unwrap();
        while !seen.busy.load(SeqCst) { sleep(Duration::from_millis(1)); }
        drop(s);
        assert!(!seen.cut_off.load(SeqCst));
    }
    #[test]
    fn voices_pan_play_once_and_end() {
        let s = Arc::new(Sound { rate: RATE, channels: 1, samples: vec![16384; 11], ..Default::default() });
        let mut m = Mixer { voices: vec![Voice::new(s.clone(), [1.0, 0.5])], ..Default::default() };
        let mut out = [0.0; 40];
        m.mix(&mut out);
        assert!((out[0] - 0.3).abs() < 1e-5 && (out[1] - 0.15).abs() < 1e-5);
        assert!(out[20..].iter().all(|v| *v == 0.0) && m.voices.is_empty());
        let mut m = Mixer { voices: vec![Voice::new(s, [1.0; 2])], levels: [0.25, 1.0, 1.0], ..Default::default() };
        m.mix(&mut out);
        assert!((out[0] - 0.075).abs() < 1e-5);
    }
    /// Vorbis headers, as silent as can be, and no sound after them.
    fn headers_only() -> Vec<u8> {
        // Fields of so many bits, lowest first.
        let bits = |f: &[(u32, u32)]| { let (mut v, mut n) = (vec![], 0); for &(x, len) in f { for i in 0..len { if n % 8 == 0 { v.push(0u8); } *v.last_mut().unwrap() |= ((x >> i & 1) as u8) << (n % 8); n += 1; } } v };
        let head = |kind: u8, rest: Vec<u8>| [vec![kind], b"vorbis".to_vec(), rest].concat();
        let ident = head(1, [&[0; 4][..], &[1], &8000u32.to_le_bytes(), &[0; 12], &[0xB8, 1]].concat());
        let comment = head(3, [&[0; 8][..], &[1]].concat());
        // One each of codebook, time, floor, residue, mapping and mode.
        let setup = head(5, bits(&[(0, 8), (0x564342, 24), (1, 16), (2, 24), (0, 1), (0, 1), (0, 5), (0, 5), (0, 4), (0, 6), (0, 16),
            (0, 6), (1, 16), (0, 5), (0, 2), (1, 4), (0, 6), (0, 16), (0, 24), (0, 24), (0, 24), (0, 6), (0, 8), (0, 3), (0, 1),
            (0, 6), (0, 16), (0, 1), (0, 1), (0, 2), (0, 8), (0, 8), (0, 8), (0, 6), (0, 1), (0, 16), (0, 16), (0, 8), (1, 1)]));
        let page = |flags: u8, seq: u32, packets: &[&[u8]]| {
            let mut p = [&b"OggS\0"[..], &[flags], &[0; 8], &1u32.to_le_bytes(), &seq.to_le_bytes(), &[0; 4], &[packets.len() as u8]].concat();
            p.extend(packets.iter().map(|x| x.len() as u8));
            p.extend(packets.concat());
            let crc = p.iter().fold(0u32, |c, &b| (0..8).fold(c ^ (b as u32) << 24, |c, _| c << 1 ^ (0x04C1_1DB7 * (c >> 31))));
            p[22..26].copy_from_slice(&crc.to_le_bytes());
            p
        };
        [page(2, 0, &[&ident]), page(4, 1, &[&comment, &setup])].concat()
    }
    #[test]
    fn music_without_any_sound_stops() {
        let mut m = Music::new(headers_only()).expect("good headers");
        assert!(!m.add(&mut [0.0; 8], 1.0));
    }
    #[test]
    fn films_play_alone_and_tell_the_time() {
        let sound = || Sound { rate: RATE / 2, channels: 1, samples: vec![16384; 101], ..Default::default() };
        let a = Audio { mixer: Arc::default(), sounds: HashMap::new(), wait: false };
        a.with(|m| { m.speech = Some(Voice::new(Arc::new(sound()), [1.0; 2])); m.paused = true; });
        a.film(Some(sound()));
        let mut out = [0.0; 200];
        a.with(|m| m.mix(&mut out));
        assert!(out.iter().all(|v| (v - 0.3).abs() < 1e-5));
        assert!((a.film_time() - 100.0 / RATE as f32).abs() < 1e-6);
        for _ in 0..2 { a.with(|m| m.mix(&mut out)); }
        assert!(out.iter().all(|v| *v == 0.0) && a.film_time() == 0.0);
    }
    #[test]
    fn files_are_read_meanwhile_and_the_newest_wins() {
        let dir = std::env::temp_dir().join(format!("thunder-brigade-speech-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // One sample a second, so that the rate tells them apart.
        let wav = |rate: u32| { let mut d = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec(); d.extend(rate.to_le_bytes()); d.extend((rate * 2).to_le_bytes()); d.extend(b"\x02\0\x10\0data"); d.extend(2000u32.to_le_bytes()); d.extend([0; 2000]); d };
        for r in [8000, 11025] { std::fs::write(dir.join(format!("{r}.wav")), wav(r)).unwrap(); }
        let src = thunder_brigade::assets::source::Source::open(&dir).unwrap();
        let a = Audio { mixer: Arc::default(), sounds: HashMap::new(), wait: false };
        let said = || a.mixer.lock().unwrap().speech.as_ref().map(|v| v.sound.rate);
        let settle = || for _ in 0..500 { if !a.mixer.lock().unwrap().coming { break; } std::thread::sleep(std::time::Duration::from_millis(2)); };
        for _ in 0..50 {
            a.say(src.later("8000.wav").ok());
            assert!(a.talking());
            a.say(src.later("11025.wav").ok());
            settle();
            assert_eq!(said(), Some(11025));
        }
        // Silence can't be undone by something that was still being read.
        a.say(src.later("8000.wav").ok());
        a.say(None);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(said().is_none() && !a.talking());
        a.say(src.later("missing.wav").ok());
        assert!(!a.talking());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
