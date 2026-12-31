//! Sound. Three independent voices (player, replay, preview), each with its own volume. Slowing down keeps the pitch (WSOLA).
use parking_lot::Mutex;
use std::{
    collections::VecDeque,
    io::Cursor,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Track {
    rate: AtomicU64,
    chunks: Mutex<Vec<Arc<[i16]>>>,
    frames: AtomicU64,
    done: AtomicBool,
    stop: AtomicBool,
    pub failed: AtomicBool,
}
const CHUNK: usize = 1 << 15;
impl Track {
    pub fn open(path: &Path) -> Arc<Self> {
        let p = path.to_owned();
        Self::spawn(move || std::fs::read(p).ok())
    }
    pub fn spawn(get: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) -> Arc<Self> {
        let t = Arc::new(Self::default());
        let k = t.clone();
        std::thread::spawn(move || {
            let mut buf: Vec<i16> = Vec::with_capacity(CHUNK * 2);
            let flush = |b: &mut Vec<i16>| {
                k.chunks.lock().push(b.as_slice().into());
                k.frames.fetch_add(b.len() as u64 / 2, Ordering::Release);
                b.clear();
            };
            let ok = get().is_some_and(|b| {
                decode(b, |rate, l, r| {
                    k.rate.store(rate as u64, Ordering::Release);
                    let q = |v: f32| (v.clamp(-1., 1.) * 32767.) as i16;
                    buf.extend([q(l), q(r)]);
                    if buf.len() == CHUNK * 2 {
                        flush(&mut buf);
                    }
                    !k.stop.load(Ordering::Relaxed)
                })
            });
            if !buf.is_empty() {
                flush(&mut buf);
            }
            k.failed.store(!ok, Ordering::Release);
            k.done.store(true, Ordering::Release);
        });
        t
    }
    pub fn len(&self) -> (f64, bool) {
        let r = self.rate.load(Ordering::Acquire).max(1);
        (self.frames.load(Ordering::Acquire) as f64 / r as f64, self.done.load(Ordering::Acquire))
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
fn decode(b: Vec<u8>, mut f: impl FnMut(u32, f32, f32) -> bool) -> bool {
    use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
    let s = MediaSourceStream::new(Box::new(Cursor::new(b)), Default::default());
    let Ok(p) = symphonia::default::get_probe().format(&Hint::new(), s, &FormatOptions::default(), &MetadataOptions::default()) else { return false };
    let mut fmt = p.format;
    let Some(t) = fmt.default_track() else { return false };
    let id = t.id;
    let Ok(mut dec) = symphonia::default::get_codecs().make(&t.codec_params, &DecoderOptions::default()) else { return false };
    let (mut buf, mut any): (Option<SampleBuffer<f32>>, _) = (None, false);
    while let Ok(pk) = fmt.next_packet() {
        if pk.track_id() != id {
            continue;
        }
        let a = match dec.decode(&pk) {
            Ok(a) => a,
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let (spec, cap) = (*a.spec(), a.capacity() as u64);
        if buf.as_ref().is_none_or(|b| b.capacity() < cap as usize * spec.channels.count()) {
            buf = Some(SampleBuffer::new(cap, spec));
        }
        let b = buf.as_mut().unwrap();
        b.copy_interleaved_ref(a);
        let n = spec.channels.count().max(1);
        for c in b.samples().chunks_exact(n) {
            any = true;
            if !f(spec.rate, c[0], c[if n > 1 { 1 } else { 0 }]) {
                return any;
            }
        }
    }
    any
}

pub struct Sample {
    rate: f32,
    pcm: Vec<[f32; 2]>,
}
impl Sample {
    #[cfg(test)]
    pub fn frames(&self) -> usize {
        self.pcm.len()
    }
    pub fn decode(b: Vec<u8>) -> Option<Self> {
        let (mut rate, mut pcm) = (44100., vec![]);
        decode(b, |r, a, b| {
            rate = r as f32;
            pcm.push([a, b]);
            pcm.len() < 48000 * 8
        });
        (!pcm.is_empty()).then_some(Self { rate, pcm })
    }
    pub fn click(freq: f32, ms: f32, noise: f32, gain: f32) -> Self {
        let n = (44.1 * ms) as usize;
        let mut seed = 12345u32;
        let pcm = (0..n)
            .map(|i| {
                let t = i as f32 / 44100.;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = (seed >> 16) as f32 / 32768. - 1.;
                let e = (-t * 1000. / ms * 6.).exp() * (i as f32 / 20.).min(1.);
                let v = ((t * freq * std::f32::consts::TAU).sin() * (1. - noise) + r * noise) * e * gain;
                [v, v]
            })
            .collect();
        Self { rate: 44100., pcm }
    }
    pub fn silent() -> Self {
        Self { rate: 44100., pcm: vec![[0.; 2]] }
    }
}
#[derive(Clone)]
pub struct Cue {
    pub t: f64,
    pub sample: Arc<Sample>,
    pub vol: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Player = 0,
    Replay = 1,
    Preview = 2,
}
#[derive(Default)]
struct Stretch {
    ready: VecDeque<[f32; 2]>,
    tail: Vec<[f32; 2]>,
    at: Option<f64>,
}
struct Voice {
    track: Option<Arc<Track>>,
    pos: f64,
    playing: bool,
    speed: f64,
    pitch: f64,
    vol: f32,
    cue_vol: f32,
    cues: Arc<[Cue]>,
    next: usize,
    stretch: Stretch,
}
impl Default for Voice {
    fn default() -> Self {
        Self { track: None, pos: 0., playing: false, speed: 1., pitch: 1., vol: 1., cue_vol: 1., cues: Arc::new([]), next: 0, stretch: Default::default() }
    }
}
struct Shot {
    s: Arc<Sample>,
    i: f64,
    wait: usize,
    vol: f32,
}
struct Mix {
    rate: f64,
    v: [Voice; 3],
    shots: Vec<Shot>,
    stamp: Instant,
    /// How long after a chunk is handed over its end is heard, seconds.
    delay: f64,
    /// The thread that holds the sound device: it sleeps while nothing plays.
    keeper: Option<std::thread::Thread>,
}
const HOP: usize = 1024;

struct Src<'a> {
    c: parking_lot::MutexGuard<'a, Vec<Arc<[i16]>>>,
    rate: f64,
}
impl Src<'_> {
    fn at(&self, i: i64) -> [f32; 2] {
        if i < 0 {
            return [0.; 2];
        }
        let i = i as usize;
        match self.c.get(i / CHUNK).and_then(|c| c.get(i % CHUNK * 2..i % CHUNK * 2 + 2)) {
            Some(s) => [s[0] as f32 / 32768., s[1] as f32 / 32768.],
            None => [0.; 2],
        }
    }
    fn get(&self, t: f64) -> [f32; 2] {
        let x = t * self.rate;
        let (i, k) = (x.floor(), (x - x.floor()) as f32);
        let (a, b) = (self.at(i as i64), self.at(i as i64 + 1));
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
    }
}
impl Voice {
    fn render(&mut self, out: &mut [[f32; 2]], rate: f64, shots: &mut Vec<Shot>) {
        if !self.playing {
            return;
        }
        let step = self.speed / rate;
        let end = self.pos + step * out.len() as f64;
        while let Some(c) = self.cues.get(self.next).filter(|c| c.t < end) {
            if c.t >= self.pos && shots.len() < 48 {
                shots.push(Shot { s: c.sample.clone(), i: 0., wait: ((c.t - self.pos) / step) as usize, vol: c.vol * self.cue_vol });
            }
            self.next += 1;
        }
        if let Some(t) = &self.track {
            let src = Src { c: t.chunks.lock(), rate: t.rate.load(Ordering::Acquire).max(1) as f64 };
            if (self.speed / self.pitch - 1.).abs() < 1e-3 {
                self.stretch = Default::default();
                for (i, o) in out.iter_mut().enumerate() {
                    let s = src.get(self.pos + step * i as f64);
                    o[0] += s[0] * self.vol;
                    o[1] += s[1] * self.vol;
                }
            } else {
                let st = &mut self.stretch;
                while st.ready.len() < out.len() {
                    block(st, &src, self.pos, self.speed, self.pitch, rate);
                }
                for o in out.iter_mut() {
                    let s = st.ready.pop_front().unwrap();
                    o[0] += s[0] * self.vol;
                    o[1] += s[1] * self.vol;
                }
            }
        }
        self.pos = end;
    }
}
/// The next piece of stretched sound: looks for the place that continues the previous one best.
fn block(st: &mut Stretch, src: &Src, pos: f64, speed: f64, pitch: f64, rate: f64) {
    let one = pitch / rate;
    // The middle of a grain must land on the right moment, not its start.
    let ideal = pos + (st.ready.len() + HOP) as f64 * speed / rate - HOP as f64 * one;
    let mut at = ideal;
    if st.at.is_some() && st.tail.len() == HOP {
        let score = |d: i32| {
            let a = ideal + d as f64 * one;
            (0..HOP).step_by(8).map(|i| {
                let (x, y) = (src.get(a + i as f64 * one), st.tail[i]);
                (x[0] + x[1] - y[0] - y[1]).abs()
            }).sum::<f32>()
        };
        let best = |r: &mut dyn Iterator<Item = i32>| r.map(|d| (score(d) * (1. + d.abs() as f32 / 4096.) + d.abs() as f32 * 1e-4, d)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
        let c = best(&mut (-512..=512).step_by(16));
        at += best(&mut (c - 14..=c + 14).step_by(2)) as f64 * one;
    }
    for i in 0..HOP {
        let k = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / HOP as f32).cos();
        let (s, t) = (src.get(at + i as f64 * one), st.tail.get(i).copied());
        let t = t.unwrap_or(s);
        st.ready.push_back([t[0] + (s[0] - t[0]) * k, t[1] + (s[1] - t[1]) * k]);
    }
    st.tail = (HOP..HOP * 2).map(|i| src.get(at + i as f64 * one)).collect();
    st.at = Some(at);
}
impl Mix {
    fn busy(&self) -> bool {
        !self.shots.is_empty() || self.v.iter().any(|v| v.playing)
    }
    fn fill(&mut self, out: &mut [[f32; 2]]) {
        out.fill([0.; 2]);
        for v in &mut self.v {
            v.render(out, self.rate, &mut self.shots);
        }
        let rate = self.rate;
        self.shots.retain_mut(|s| {
            for o in out.iter_mut().skip(std::mem::take(&mut s.wait).min(1 << 20)) {
                let i = s.i as usize;
                let Some(a) = s.s.pcm.get(i) else { return false };
                let b = s.s.pcm.get(i + 1).unwrap_or(&[0.; 2]);
                let k = s.i.fract() as f32;
                o[0] += (a[0] + (b[0] - a[0]) * k) * s.vol;
                o[1] += (a[1] + (b[1] - a[1]) * k) * s.vol;
                s.i += s.s.rate as f64 / rate;
            }
            true
        });
        for o in out.iter_mut().flatten() {
            if o.abs() > 0.8 {
                *o = o.signum() * (0.8 + 0.2 * ((o.abs() - 0.8) / 0.2).tanh());
            }
        }
        self.stamp = Instant::now();
    }
}

#[derive(Clone)]
pub struct Audio(Arc<Mutex<Mix>>);
impl Audio {
    pub fn new() -> Self {
        let m = Arc::new(Mutex::new(Mix { rate: 48000., v: Default::default(), shots: vec![], stamp: Instant::now(), delay: 0.03, keeper: None }));
        let k = m.clone();
        let t = std::thread::Builder::new().name("audio".into()).spawn(move || run(&k)).unwrap();
        m.lock().keeper = Some(t.thread().clone());
        Self(m)
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn offline() -> Self {
        Self(Arc::new(Mutex::new(Mix { rate: 48000., v: Default::default(), shots: vec![], stamp: Instant::now(), delay: 0., keeper: None })))
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn render(&self, out: &mut [[f32; 2]]) {
        self.0.lock().fill(out);
    }
    fn with<R>(&self, s: Slot, f: impl FnOnce(&mut Voice) -> R) -> R {
        f(&mut self.0.lock().v[s as usize])
    }
    pub fn load(&self, s: Slot, t: Option<Arc<Track>>) {
        self.with(s, |v| {
            if let Some(o) = &v.track {
                o.cancel();
            }
            *v = Voice { track: t, vol: v.vol, cue_vol: v.cue_vol, ..Default::default() };
        });
        self.0.lock().shots.clear();
    }
    pub fn cues(&self, s: Slot, c: Vec<Cue>) {
        self.with(s, |v| {
            v.next = c.partition_point(|c| c.t < v.pos);
            v.cues = c.into();
        });
    }
    pub fn play(&self, s: Slot, on: bool) {
        let t = self.pos(s);
        self.with(s, |v| {
            if v.playing && !on {
                // Stop exactly where the sound is heard now.
                v.pos = t;
                v.next = v.cues.partition_point(|c| c.t < t);
                v.stretch = Default::default();
            }
            v.playing = on;
        });
        if let (true, Some(t)) = (on, &self.0.lock().keeper) {
            t.unpark();
        }
    }
    pub fn playing(&self, s: Slot) -> bool {
        self.with(s, |v| v.playing)
    }
    pub fn seek(&self, s: Slot, t: f64) {
        self.with(s, |v| {
            v.pos = t;
            v.next = v.cues.partition_point(|c| c.t < t);
            v.stretch = Default::default();
        });
    }
    pub fn speed(&self, s: Slot, speed: f64, pitch: f64) {
        self.with(s, |v| {
            if (v.speed, v.pitch) != (speed, pitch) {
                (v.speed, v.pitch, v.stretch) = (speed, pitch, Default::default());
            }
        });
    }
    pub fn volume(&self, s: Slot, music: f32, cues: f32) {
        self.with(s, |v| (v.vol, v.cue_vol) = (music, cues));
    }
    pub fn pos(&self, s: Slot) -> f64 {
        let m = self.0.lock();
        let v = &m.v[s as usize];
        if v.playing { v.pos + (m.stamp.elapsed().as_secs_f64().min(m.delay + 0.03) - m.delay) * v.speed } else { v.pos }
    }
}

/// Holds the sound device, but only while something plays: an open device keeps the computer awake. Without a device time still runs.
fn run(m: &Arc<Mutex<Mix>>) {
    #[cfg(windows)]
    let mut told = String::new();
    loop {
        while !m.lock().busy() {
            std::thread::park_timeout(Duration::from_secs(1));
        }
        #[cfg(windows)]
        match device(m) {
            Ok(()) => continue,
            Err(e) if told != e.to_string() => {
                told = e.to_string();
                crate::config::log(&format!("Sound: {e}"));
            }
            Err(_) => {}
        }
        let end = Instant::now() + Duration::from_secs(5);
        let mut buf = vec![[0.; 2]; 480];
        while Instant::now() < end {
            {
                let mut m = m.lock();
                if !m.busy() {
                    break;
                }
                m.rate = 48000.;
                m.fill(&mut buf);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
#[cfg(windows)]
fn device(m: &Arc<Mutex<Mix>>) -> anyhow::Result<()> {
    use anyhow::Context;
    use cpal::{FromSample, SampleFormat, SizedSample, traits::*};
    let broken = Arc::new(AtomicBool::new(false));
    let d = cpal::default_host().default_output_device().context("no output device")?;
    let c = d.default_output_config()?;
    let (ch, rate) = (c.channels() as usize, c.sample_rate());
    m.lock().rate = rate as f64;
    fn build<T: SizedSample + FromSample<f32>>(d: &cpal::Device, c: cpal::StreamConfig, ch: usize, m: Arc<Mutex<Mix>>, broken: Arc<AtomicBool>) -> Result<cpal::Stream, cpal::Error> {
        let mut buf: Vec<[f32; 2]> = vec![];
        d.build_output_stream(
            c,
            move |out: &mut [T], i: &cpal::OutputCallbackInfo| {
                buf.resize(out.len() / ch, [0.; 2]);
                let t = i.timestamp();
                let wait = t.playback.duration_since(t.callback).as_secs_f64();
                {
                    let mut m = m.lock();
                    m.fill(&mut buf);
                    let d = (wait + buf.len() as f64 / m.rate).clamp(0., 0.25);
                    m.delay += (d - m.delay) * 0.1;
                }
                for (o, s) in out.chunks_mut(ch).zip(&buf) {
                    for (i, o) in o.iter_mut().enumerate() {
                        *o = T::from_sample(if ch == 1 { (s[0] + s[1]) / 2. } else if i < 2 { s[i] } else { 0. });
                    }
                }
            },
            move |_| broken.store(true, Ordering::Relaxed),
            None,
        )
    }
    let (f, c) = (c.sample_format(), c.config());
    let s = match f {
        SampleFormat::F32 => build::<f32>(&d, c, ch, m.clone(), broken.clone())?,
        SampleFormat::I16 => build::<i16>(&d, c, ch, m.clone(), broken.clone())?,
        SampleFormat::I32 => build::<i32>(&d, c, ch, m.clone(), broken.clone())?,
        f => anyhow::bail!("unknown format {f}"),
    };
    s.play()?;
    let mut quiet = 0;
    // A device that was unplugged or changed is opened again by the caller.
    while !broken.load(Ordering::Relaxed) && quiet < 20 {
        std::thread::sleep(Duration::from_millis(500));
        quiet = if m.lock().busy() { 0 } else { quiet + 1 };
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn wav(rate: u32, secs: f32, f: impl Fn(f32) -> f32) -> Vec<u8> {
        let n = (rate as f32 * secs) as u32;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n * 2).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend([2, 0, 16, 0]);
        b.extend(b"data");
        b.extend((n * 2).to_le_bytes());
        (0..n).for_each(|i| b.extend(((f(i as f32 / rate as f32) * 32767.) as i16).to_le_bytes()));
        b
    }
    fn mix() -> Mix {
        Mix { rate: 48000., v: Default::default(), shots: vec![], stamp: Instant::now(), delay: 0.03, keeper: None }
    }
    fn track(b: Vec<u8>) -> Arc<Track> {
        let t = Track::spawn(move || Some(b));
        while !t.len().1 {
            std::thread::sleep(Duration::from_millis(2));
        }
        t
    }
    fn freq(o: &[[f32; 2]]) -> f32 {
        o.windows(2).filter(|w| w[0][0] <= 0. && w[1][0] > 0.).count() as f32 / (o.len() as f32 / 48000.)
    }
    #[test]
    fn speed_keeps_pitch() {
        let t = track(wav(44100, 4., |t| (t * 440. * std::f32::consts::TAU).sin() * 0.5));
        assert!((t.len().0 - 4.).abs() < 0.01);
        for (speed, pitch, want) in [(1., 1., 440.), (0.5, 1., 440.), (1.5, 1., 440.), (1.5, 1.5, 660.), (0.25, 1., 440.)] {
            let mut m = mix();
            m.v[1] = Voice { track: Some(t.clone()), playing: true, speed, pitch, ..Default::default() };
            let mut all = vec![];
            for _ in 0..100 {
                let mut o = [[0.; 2]; 480];
                m.fill(&mut o);
                all.extend(o);
            }
            let f = freq(&all[4800..]);
            assert!((f - want).abs() < 8., "{speed}: {f}");
            assert!((m.v[1].pos - speed).abs() < 1e-6);
            let peak = all[4800..].iter().fold(0f32, |a, s| a.max(s[0]));
            assert!((0.4..0.62).contains(&peak), "{speed}: {peak}");
        }
    }
    #[test]
    fn voices_are_separate() {
        let t = track(wav(48000, 1., |_| 0.5));
        let mut m = mix();
        for i in 0..2 {
            m.v[i] = Voice { track: Some(t.clone()), playing: true, ..Default::default() };
        }
        m.v[1].vol = 0.;
        let mut o = [[0.; 2]; 480];
        m.fill(&mut o);
        assert!((o[100][0] - 0.5).abs() < 0.01);
        m.v[0].vol = 0.;
        m.v[1].cues = vec![Cue { t: 0.015, sample: Arc::new(Sample { rate: 48000., pcm: vec![[0.3; 2]; 10] }), vol: 1. }].into();
        m.fill(&mut o);
        let first = o.iter().position(|s| s[0] > 0.1).unwrap();
        assert!((239..=240).contains(&first) && o.iter().filter(|s| s[0] > 0.1).count() == 10);
    }
    #[test]
    fn silence_around() {
        let t = track(wav(48000, 0.1, |_| 0.5));
        let mut m = mix();
        m.v[1] = Voice { track: Some(t), playing: true, pos: -0.005, ..Default::default() };
        let mut o = [[0.; 2]; 480];
        m.fill(&mut o);
        assert!(o[200][0] == 0. && o[300][0] > 0.4);
        (0..20).for_each(|_| m.fill(&mut o));
        assert!(o[0][0] == 0. && m.v[1].pos > 0.2);
        assert!(track(b"junk".to_vec()).failed.load(Ordering::Relaxed));
    }
}

type Pcm = Vec<[f32; 2]>;
/// The whole file at once.
pub fn pcm(b: Vec<u8>) -> Option<(u32, Pcm)> {
    let (mut rate, mut out) = (44100, vec![]);
    decode(b, |r, a, b| {
        rate = r;
        out.push([a, b]);
        true
    });
    (!out.is_empty()).then_some((rate, out))
}
/// Changes the speed. With `pitch` the tone changes too, like on a turntable; without it the tone stays (WSOLA).
pub fn retime(x: &[[f32; 2]], speed: f64, pitch: bool) -> Pcm {
    let n = (x.len() as f64 / speed) as usize;
    if (speed - 1.).abs() < 1e-6 {
        return x.to_vec();
    }
    let get = |i: i64| if i < 0 { [0.; 2] } else { x.get(i as usize).copied().unwrap_or([0.; 2]) };
    if pitch {
        return (0..n)
            .map(|i| {
                let at = i as f64 * speed;
                let (k, t) = (at.floor() as i64, (at - at.floor()) as f32);
                let [a, b, c, d] = [get(k - 1), get(k), get(k + 1), get(k + 2)];
                std::array::from_fn(|j| b[j] + 0.5 * t * (c[j] - a[j] + t * (2. * a[j] - 5. * b[j] + 4. * c[j] - d[j] + t * (3. * (b[j] - c[j]) + d[j] - a[j]))))
            })
            .collect();
    }
    let mono: Vec<f32> = x.iter().map(|s| s[0] + s[1]).collect();
    let one = |i: i64| if i < 0 { 0. } else { mono.get(i as usize).copied().unwrap_or(0.) };
    let hits = onsets(&mono);
    let mut out = Vec::with_capacity(n + HOP);
    let mut last: Option<i64> = None;
    while out.len() < n {
        // The middle of a grain, not its start, must land on the right moment. Otherwise the music is a few ms early.
        let ideal = ((out.len() + HOP) as f64 * speed) as i64 - HOP as i64;
        let mut at = ideal;
        // A drum hit goes exactly where it belongs, and every grain that holds it agrees on the place. Otherwise it would drift by 10 ms or sound twice.
        let index = |t: usize| hits.partition_point(|h| (h.0 as f64) < t as f64 * speed);
        let (a, b) = (index(out.len()), index(out.len() + HOP * 2));
        let hit = hits[a..b].iter().max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((e, _)) = hit {
            at = out.len() as i64 + *e as i64 - (*e as f64 / speed).round() as i64;
        } else if let Some(t) = last {
            let score = |d: i64| (0..HOP as i64).step_by(4).map(|i| (one(ideal + d + i) - one(t + i)).abs()).sum::<f32>();
            // In silence all places are equally good: stay near the right moment.
            let best = |r: &mut dyn Iterator<Item = i64>| r.map(|d| (score(d) * (1. + d.abs() as f32 / 4096.) + d.abs() as f32 * 1e-4, d)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
            let c = best(&mut (-512..=512).step_by(8));
            at += best(&mut (c - 7..=c + 7));
            // Neither the past hit nor the next one may sound in this grain.
            at = at.max(a.checked_sub(1).map_or(i64::MIN, |i| hits[i].0 as i64 + 256)).min(hits.get(b).map_or(i64::MAX, |h| h.0 as i64 - 2 * HOP as i64));
        }
        for i in 0..HOP as i64 {
            let k = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / HOP as f32).cos();
            let s = get(at + i);
            let t = last.map_or(s, |t| get(t + i));
            out.push([t[0] + (s[0] - t[0]) * k, t[1] + (s[1] - t[1]) * k]);
        }
        last = Some(at + HOP as i64);
    }
    out.truncate(n);
    out
}
/// Sudden jumps of high-frequency energy: where they are and how strong.
fn onsets(x: &[f32]) -> Vec<(usize, f32)> {
    const W: usize = 128;
    let e: Vec<f32> = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).collect::<Vec<_>>().chunks(W).map(|c| c.iter().sum()).collect();
    let floor = e.iter().sum::<f32>() / e.len().max(1) as f32 * 0.2 + 1e-6;
    let jump = |i: usize| e[i] / (e[i.saturating_sub(10)..i].iter().sum::<f32>() / 10. + floor);
    let mut out: Vec<(usize, f32)> = vec![];
    for i in 1..e.len() {
        let j = jump(i);
        if j < 4. {
            continue;
        }
        match out.last_mut() {
            Some(l) if i * W - l.0 < HOP => {
                if j > l.1 * 1.5 {
                    *l = (i * W, j);
                }
            }
            _ => out.push((i * W, j)),
        }
    }
    out
}
/// osu! takes MP3 and OGG as map music, but not WAV.
pub fn ogg(rate: u32, x: &[[f32; 2]]) -> anyhow::Result<Vec<u8>> {
    use std::num::NonZero;
    let (Some(rate), Some(two)) = (NonZero::new(rate), NonZero::new(2)) else { anyhow::bail!("no sample rate") };
    let mut out = vec![];
    let mut e = vorbis_rs::VorbisEncoderBuilder::new_with_serial(rate, two, &mut out, fastrand::i32(..));
    e.bitrate_management_strategy(vorbis_rs::VorbisBitrateManagementStrategy::QualityVbr { target_quality: 0.5 });
    let mut e = e.build()?;
    for c in x.chunks(4096) {
        let [l, r]: [Vec<f32>; 2] = std::array::from_fn(|i| c.iter().map(|s| s[i]).collect());
        e.encode_audio_block([l, r])?;
    }
    e.finish()?;
    Ok(out)
}
#[cfg(test)]
#[test]
fn retime_keeps_time() {
    let f = |i: usize| [(i as f32 * 440. * std::f32::consts::TAU / 44100.).sin() * if (i / 11025).is_multiple_of(2) { 1. } else { 0.1 }; 2];
    let x: Pcm = (0..88200).map(f).collect();
    for (speed, pitch) in [(0.75, false), (1.3, false), (1.3, true)] {
        let y = retime(&x, speed, pitch);
        assert_eq!(y.len(), (88200. / speed) as usize);
        let zero = y.windows(2).filter(|w| w[0][0] < 0. && w[1][0] >= 0.).count() as f64 / y.len() as f64 * 44100.;
        let want = if pitch { 440. * speed } else { 440. };
        assert!((zero - want).abs() < 14., "{speed}: {zero}");
        // The loud part ended at 0.25 s.
        let loud = |a: f64, b: f64| y[(a / speed * 44100.) as usize..(b / speed * 44100.) as usize].iter().fold(0f32, |m, v| m.max(v[0].abs()));
        assert!(loud(0.15, 0.225) > 0.8 && loud(0.285, 0.42) < 0.3, "{speed}");
    }
}
/// Clicks must stay under the notes: checks the drift of the stretched sound and of the encoder.
#[cfg(test)]
#[test]
fn clicks_stay_in_time() {
    let mut seed = 1u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        [((seed >> 16) as f32 / 32768. - 1.) * 0.03; 2]
    };
    let mut x: Pcm = (0..44100 * 20).map(|_| noise()).collect();
    let marks: Vec<usize> = (1..60).map(|i| i * 14000 + i * i * 7 % 900).collect();
    for m in &marks {
        for i in 0..900 {
            x[m + i] = [x[m + i][0] + 0.7 * (-(i as f32) / 200.).exp() * (i as f32 * 0.25).sin(); 2];
        }
    }
    for (speed, pitch) in [(0.75, false), (0.9, false), (1.2, false), (1.5, false), (1.2, true), (1., false)] {
        let (_, y) = pcm(ogg(44100, &retime(&x, speed, pitch)).unwrap()).unwrap();
        let mut off: Vec<f64> = marks.iter().filter_map(|m| {
            let c = (*m as f64 / speed) as usize;
            let a = c.saturating_sub(2500);
            let part = &y[a..(c + 2500).min(y.len())];
            let max = part.iter().fold(0f32, |m, v| m.max(v[0].abs()));
            let i = part.iter().position(|v| v[0].abs() > max * 0.3)?;
            Some(((a + i) as f64 - c as f64) / 44.1)
        }).collect();
        off.sort_by(f64::total_cmp);
        println!("{speed} {pitch}: {:.1} {:.1} {:.1} ms", off[0], off[off.len() / 2], off[off.len() - 1]);
        assert!(off[0] > -3. && off[off.len() - 1] < 3., "{speed}: {off:?}");
    }
}
