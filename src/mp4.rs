//! Writes H.264 and AAC into an .mp4 file. The codecs are built in.
use anyhow::{Context, Result, anyhow};
use fdk_aac::enc as aac;
use openh264::{
    OpenH264API, Timestamp,
    encoder::{Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, Profile, RateControlMode, UsageType, VuiConfig},
    formats::YUVSlices,
};
use std::{
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
};

pub const RATE: usize = 48000;
const AAC: usize = 1024;

#[derive(Default)]
struct Samples {
    size: Vec<u32>,
    at: Vec<u64>,
    key: Vec<u32>,
}
pub struct Writer {
    f: BufWriter<File>,
    pos: u64,
    w: usize,
    h: usize,
    fps: u32,
    enc: Encoder,
    yuv: Vec<u8>,
    video: Samples,
    sps: Vec<u8>,
    pps: Vec<u8>,
    aac: Option<aac::Encoder>,
    pcm: Vec<i16>,
    audio: Samples,
    asc: Vec<u8>,
    delay: u32,
    heard: u64,
}
/// The lowest H.264 level for this picture size and frame rate, by macroblocks per second. The encoder does not count above 60 fps.
fn level(w: usize, h: usize, fps: u32) -> u8 {
    let rate = w.div_ceil(16) * h.div_ceil(16) * fps as usize;
    [(108_000, 31), (216_000, 32), (245_760, 40), (522_240, 42), (589_824, 50), (983_040, 51)].iter().find(|l| rate <= l.0).map_or(52, |l| l.1)
}

impl Writer {
    /// `qp`: the loss, 18 is hard to see, 26 is a small file.
    pub fn new(path: &Path, w: usize, h: usize, fps: u32, sound: bool, qp: i32) -> Result<Self> {
        // No bitrate control: it saves bits on fast parts, and that is where small objects lag behind and leave dots.
        // The detection of a still background does the same. Every frame gets the same quality instead.
        let cfg = EncoderConfig::new()
            .rate_control_mode(RateControlMode::Off)
            .background_detection(false)
            .adaptive_quantization(false)
            .max_frame_rate(FrameRate::from_hz(fps as f32))
            .usage_type(UsageType::CameraVideoRealTime)
            .skip_frames(false)
            .intra_frame_period(IntraFramePeriod::from_num_frames(fps * 4))
            .profile(Profile::High)
            .vui(VuiConfig::bt709());
        let mut enc = Encoder::with_api_config(OpenH264API::from_source(), cfg).map_err(|e| anyhow!("video encoder: {e}"))?;
        steady(&mut enc, w, h, qp)?;
        let mut a = None;
        let (mut asc, mut delay) = (vec![], 0);
        if sound {
            let e = aac::Encoder::new(aac::EncoderParams { bit_rate: aac::BitRate::Cbr(192_000), sample_rate: RATE as u32, transport: aac::Transport::Raw, channels: aac::ChannelMode::Stereo, audio_object_type: aac::AudioObjectType::Mpeg4LowComplexity }).map_err(|e| anyhow!("audio encoder: {e}"))?;
            let i = e.info().map_err(|e| anyhow!("audio encoder: {e}"))?;
            (asc, delay) = (i.confBuf[..i.confSize as usize].to_vec(), i.nDelay);
            a = Some(e);
        }
        let mut f = BufWriter::with_capacity(1 << 20, File::create(path).context("cannot create the video file")?);
        // 64-bit mdat size: the file can be larger than 4 GB.
        let head = [&bx(b"ftyp", &[&b"isom"[..], &[0, 0, 2, 0], b"isomiso2avc1mp41"].concat())[..], &[0, 0, 0, 1], b"mdat", &[0; 8]].concat();
        f.write_all(&head)?;
        Ok(Self { f, pos: head.len() as u64, w, h, fps, enc, yuv: vec![0; w * h * 3 / 2], video: Default::default(), sps: vec![], pps: vec![], aac: a, pcm: vec![], audio: Default::default(), asc, delay, heard: 0 })
    }
    fn put(&mut self, b: &[u8]) -> Result<u64> {
        let at = self.pos;
        self.f.write_all(b).context("cannot write the video file")?;
        self.pos += b.len() as u64;
        Ok(at)
    }
    /// RGBA, rows from bottom to top, as OpenGL gives them.
    pub fn frame(&mut self, rgba: &[u8]) -> Result<()> {
        let (w, h) = (self.w, self.h);
        to_yuv(rgba, w, h, &mut self.yuv);
        // The very frames that the encoder gets, to compare with what comes out.
        #[cfg(any(test, feature = "demo"))]
        if let Some(p) = std::env::var_os("HUD_YUV") {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p)?;
            f.write_all(&self.yuv)?;
        }
        let (y, c) = self.yuv.split_at(w * h);
        let (u, v) = c.split_at(w * h / 4);
        let n = self.video.size.len() as u64;
        let out = self.enc.encode_at(&YUVSlices::new((y, u, v), (w, h), (w, w / 2, w / 2)), Timestamp::from_millis(n * 1000 / self.fps as u64)).map_err(|e| anyhow!("video encoder: {e}"))?;
        let key = matches!(out.frame_type(), FrameType::IDR | FrameType::I);
        let raw = out.to_vec();
        let mut b = Vec::with_capacity(raw.len() + 16);
        for nal in nals(&raw) {
            match nal[0] & 31 {
                7 => {
                    self.sps = nal.to_vec();
                    self.sps[3] = self.sps[3].max(level(w, h, self.fps));
                }
                8 => self.pps = nal.to_vec(),
                _ => {
                    b.extend((nal.len() as u32).to_be_bytes());
                    b.extend(nal);
                }
            }
        }
        if b.is_empty() {
            anyhow::bail!("video encoder dropped a frame");
        }
        let at = self.put(&b)?;
        self.video.size.push(b.len() as u32);
        self.video.at.push(at);
        if key {
            self.video.key.push(self.video.size.len() as u32);
        }
        Ok(())
    }
    pub fn sound(&mut self, s: &[[f32; 2]]) -> Result<()> {
        if self.aac.is_none() {
            return Ok(());
        }
        self.heard += s.len() as u64;
        self.pcm.extend(s.iter().flatten().map(|v| (v.clamp(-1., 1.) * 32767.) as i16));
        self.pack()
    }
    fn pack(&mut self) -> Result<()> {
        let mut out = [0u8; 8192];
        while self.pcm.len() >= AAC * 2 {
            let i = self.aac.as_ref().unwrap().encode(&self.pcm[..AAC * 2], &mut out).map_err(|e| anyhow!("audio encoder: {e}"))?;
            self.pcm.drain(..i.input_consumed.max(1));
            if i.output_size > 0 {
                let at = self.put(&out[..i.output_size])?;
                self.audio.size.push(i.output_size as u32);
                self.audio.at.push(at);
            }
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<()> {
        if self.aac.is_some() {
            // Silence at the end pushes out what the codec still holds.
            let n = self.pcm.len();
            self.pcm.resize(n + (self.delay as usize + AAC * 2) * 2, 0);
            self.pack()?;
        }
        let end = self.pos;
        let m = self.moov();
        self.f.write_all(&m)?;
        let start = 32 + 16;
        self.f.seek(SeekFrom::Start(start - 8))?;
        self.f.write_all(&(end - (start - 16)).to_be_bytes())?;
        self.f.flush().context("cannot write the video file")
    }
    fn moov(&self) -> Vec<u8> {
        const MS: u64 = 1000;
        let frames = self.video.size.len() as u64;
        let len = frames * MS / self.fps as u64;
        let mut mvhd = vec![0; 12];
        mvhd.extend((MS as u32).to_be_bytes());
        mvhd.extend((len as u32).to_be_bytes());
        mvhd.extend([0, 1, 0, 0, 1, 0]);
        mvhd.extend([0; 10]);
        mvhd.extend(MATRIX);
        mvhd.extend([0; 24]);
        mvhd.extend(3u32.to_be_bytes());
        let mut body = bx(b"mvhd", &mvhd);
        let (w, h) = (self.w as u16, self.h as u16);
        let mut avcc = vec![1, self.sps[1], self.sps[2], self.sps[3], 0xff, 0xe1];
        avcc.extend((self.sps.len() as u16).to_be_bytes());
        avcc.extend(&self.sps);
        avcc.push(1);
        avcc.extend((self.pps.len() as u16).to_be_bytes());
        avcc.extend(&self.pps);
        // The High profile also names its colors: 4:2:0 with 8 bits.
        avcc.extend([0xfd, 0xf8, 0xf8, 0]);
        let mut e = vec![0, 0, 0, 0, 0, 0, 0, 1];
        e.extend([0; 16]);
        e.extend(w.to_be_bytes());
        e.extend(h.to_be_bytes());
        e.extend([0, 72, 0, 0, 0, 72, 0, 0, 0, 0, 0, 0, 0, 1]);
        e.extend([0; 32]);
        e.extend([0, 24, 0xff, 0xff]);
        e.extend(bx(b"avcC", &avcc));
        e.extend(bx(b"colr", b"nclx\0\x01\0\x01\0\x01\0"));
        let vmhd = bx(b"vmhd", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let scale = self.fps * 256;
        body.extend(track(1, len, (w, h), scale, frames * 256, 256, &vmhd, b"vide", &bx(b"avc1", &e), &self.video, true, None));
        if self.aac.is_some() && !self.audio.size.is_empty() {
            let dec = [&[0x40, 0x15, 0, 0, 0][..], &192_000u32.to_be_bytes(), &192_000u32.to_be_bytes(), &[5, self.asc.len() as u8], &self.asc].concat();
            let es = [&[0, 1, 0, 4, dec.len() as u8][..], &dec, &[6, 1, 2]].concat();
            let esds = [&[0, 0, 0, 0, 3, es.len() as u8][..], &es].concat();
            let mut e = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 16, 0, 0, 0, 0];
            e.extend(((RATE as u32) << 16).to_be_bytes());
            e.extend(bx(b"esds", &esds));
            let smhd = bx(b"smhd", &[0; 8]);
            let heard = self.heard * MS / RATE as u64;
            body.extend(track(2, heard, (0, 0), RATE as u32, (self.audio.size.len() * AAC) as u64, AAC as u32, &smhd, b"soun", &bx(b"mp4a", &e), &self.audio, false, Some(self.delay)));
        }
        bx(b"moov", &body)
    }
}
/// The same quality for every frame. The library can do that, but its Rust side has no setting for it, and the encoder takes it only after the first frame.
fn steady(e: &mut Encoder, w: usize, h: usize, qp: i32) -> Result<()> {
    use openh264_sys2::{ENCODER_OPTION_SVC_ENCODE_PARAM_EXT as PARAMS, SEncParamExt};
    let black = vec![16u8; w * h * 3 / 2];
    let (y, c) = black.split_at(w * h);
    let (u, v) = c.split_at(w * h / 4);
    e.encode(&YUVSlices::new((y, u, v), (w, h), (w, w / 2, w / 2))).map_err(|e| anyhow!("video encoder: {e}"))?;
    let mut p = SEncParamExt::default();
    // SAFETY: both calls take a pointer to this very struct and do not keep it.
    unsafe {
        let a = e.raw_api();
        anyhow::ensure!(a.get_option(PARAMS, (&raw mut p).cast()) == 0, "video encoder: no settings");
        p.sSpatialLayers[0].iDLayerQp = qp;
        // CABAC: the same picture in a smaller file.
        p.iEntropyCodingModeFlag = 1;
        anyhow::ensure!(a.set_option(PARAMS, (&raw mut p).cast()) == 0, "video encoder: the quality was not taken");
    }
    e.force_intra_frame();
    Ok(())
}
const MATRIX: [u8; 36] = {
    let mut m = [0; 36];
    (m[1], m[17], m[32]) = (1, 1, 0x40);
    m
};
fn bx(t: &[u8; 4], b: &[u8]) -> Vec<u8> {
    [&(b.len() as u32 + 8).to_be_bytes()[..], t, b].concat()
}
#[allow(clippy::too_many_arguments)]
fn track(id: u32, ms: u64, size: (u16, u16), scale: u32, len: u64, step: u32, media: &[u8], kind: &[u8; 4], entry: &[u8], s: &Samples, video: bool, skip: Option<u32>) -> Vec<u8> {
    let list = |t: &[u8; 4], n: usize, it: &mut dyn Iterator<Item = Vec<u8>>| bx(t, &[&[0; 4][..], &(n as u32).to_be_bytes(), &it.collect::<Vec<_>>().concat()].concat());
    let u = |v: u32| v.to_be_bytes().to_vec();
    let mut tkhd = vec![0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0];
    tkhd.extend(u(id));
    tkhd.extend([0; 4]);
    tkhd.extend(u(ms as u32));
    tkhd.extend([0; 12]);
    tkhd.extend(if video { [0; 4] } else { [1, 0, 0, 0] });
    tkhd.extend(MATRIX);
    tkhd.extend(u((size.0 as u32) << 16));
    tkhd.extend(u((size.1 as u32) << 16));
    let mdhd = [&[0; 12][..], &u(scale), &u(len as u32), &[0x55, 0xc4, 0, 0]].concat();
    let hdlr = [&[0; 8][..], kind, &[0; 12], concat!("osu! HUD ", env!("CARGO_PKG_VERSION"), "\0").as_bytes()].concat();
    let n = s.size.len();
    let mut stbl = bx(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], entry].concat());
    stbl.extend(list(b"stts", 1, &mut [[u(n as u32), u(step)].concat()].into_iter()));
    if video {
        stbl.extend(list(b"stss", s.key.len(), &mut s.key.iter().map(|k| u(*k))));
    }
    stbl.extend(list(b"stsc", 1, &mut [[u(1), u(1), u(1)].concat()].into_iter()));
    stbl.extend(bx(b"stsz", &[&[0; 8][..], &u(n as u32), &s.size.iter().flat_map(|k| k.to_be_bytes()).collect::<Vec<_>>()].concat()));
    stbl.extend(list(b"co64", n, &mut s.at.iter().map(|k| k.to_be_bytes().to_vec())));
    let dinf = bx(b"dinf", &bx(b"dref", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &bx(b"url ", &[0, 0, 0, 1])].concat()));
    let minf = [media, &dinf, &bx(b"stbl", &stbl)].concat();
    let mdia = [bx(b"mdhd", &mdhd), bx(b"hdlr", &hdlr), bx(b"minf", &minf)].concat();
    let mut out = bx(b"tkhd", &tkhd);
    if let Some(d) = skip {
        // The codec starts with some silence. Skip it, or the sound falls behind.
        out.extend(bx(b"edts", &list(b"elst", 1, &mut [[u(ms as u32), u(d), vec![0, 1, 0, 0]].concat()].into_iter())));
    }
    out.extend(bx(b"mdia", &mdia));
    bx(b"trak", &out)
}
fn nals(b: &[u8]) -> Vec<&[u8]> {
    let mut at = vec![];
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i..i + 3] == [0, 0, 1] {
            at.push((i, i + 3));
            i += 3;
        } else {
            i += 1;
        }
    }
    let ends = at.iter().skip(1).map(|a| a.0).chain([b.len()]);
    at.iter().zip(ends).map(|(a, e)| {
        let mut e = e;
        while e > a.1 && b[e - 1] == 0 {
            e -= 1;
        }
        &b[a.1..e]
    }).filter(|n| !n.is_empty()).collect()
}
fn to_yuv(rgba: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let (y, c) = out.split_at_mut(w * h);
    let (u, v) = c.split_at_mut(w * h / 4);
    let n = 4;
    let rows = (h / 2).div_ceil(n);
    std::thread::scope(|s| {
        for (k, ((y, u), v)) in y.chunks_mut(rows * 2 * w).zip(u.chunks_mut(rows * w / 2)).zip(v.chunks_mut(rows * w / 2)).enumerate() {
            s.spawn(move || {
                for (j, ((y, u), v)) in y.chunks_exact_mut(w * 2).zip(u.chunks_exact_mut(w / 2)).zip(v.chunks_exact_mut(w / 2)).enumerate() {
                    let top = (k * rows + j) * 2;
                    let line = |r: usize| &rgba[(h - 1 - r) * w * 4..][..w * 4];
                    let (a, b) = (line(top), line(top + 1));
                    let (ya, yb) = y.split_at_mut(w);
                    for (src, dst) in [(a, ya), (b, yb)] {
                        for (p, o) in src.as_chunks::<4>().0.iter().zip(dst) {
                            *o = ((p[0] as i32 * 11966 + p[1] as i32 * 40254 + p[2] as i32 * 4064 + (16 << 16) + 32768) >> 16) as u8;
                        }
                    }
                    for (i, (u, v)) in u.iter_mut().zip(v).enumerate() {
                        let q = |c: usize| (a[i * 8 + c] as i32 + a[i * 8 + 4 + c] as i32 + b[i * 8 + c] as i32 + b[i * 8 + 4 + c] as i32) >> 2;
                        let (r, g, b) = (q(0), q(1), q(2));
                        *u = ((-6596 * r - 22189 * g + 28785 * b + (128 << 16) + 32768) >> 16) as u8;
                        *v = ((28785 * r - 26145 * g - 2640 * b + (128 << 16) + 32768) >> 16) as u8;
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Vertical videos: the largest size too.
    #[test]
    fn vertical() {
        let p = std::env::temp_dir().join(format!("hud-tall-{}.mp4", std::process::id()));
        for (w, h) in [(1080, 1920), (1440, 2560)] {
            let mut f = Writer::new(&p, w, h, 60, false, 24).unwrap();
            for n in 0..3u8 {
                f.frame(&vec![n * 60; w * h * 4]).unwrap();
            }
            f.finish().unwrap();
            assert!(std::fs::metadata(&p).unwrap().len() > 1000);
        }
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn levels() {
        assert_eq!([(1280, 720, 30), (1280, 720, 60), (1920, 1080, 60), (1920, 1080, 120), (2560, 1440, 60), (2560, 1440, 120)].map(|(w, h, f)| level(w, h, f)), [31, 32, 42, 51, 51, 52]);
    }
    #[test]
    fn plays_elsewhere() {
        let p = std::env::temp_dir().join("hud-test.mp4");
        let (w, h) = (640, 360);
        let mut o = Writer::new(&p, w, h, 30, true, 20).unwrap();
        for n in 0..90 {
            let img: Vec<u8> = (0..w * h).flat_map(|i| if i / w >= h / 2 { [200, 30, (n * 2) as u8, 255] } else { [20, 40, 210, 255] }).collect();
            o.frame(&img).unwrap();
            let s: Vec<[f32; 2]> = (0..1600).map(|i| if n * 1600 + i >= 48000 && n * 1600 + i < 48480 { [0.8, 0.8] } else { [0., 0.] }).collect();
            o.sound(&s).unwrap();
        }
        o.finish().unwrap();
        let run = |a: &[&str]| std::process::Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&p).args(a).output();
        let Ok(r) = run(&["-map", "0:v", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]) else { return };
        assert!(r.stderr.is_empty(), "{}", String::from_utf8_lossy(&r.stderr));
        assert_eq!(r.stdout.len(), 90 * w * h * 3);
        let px = |x: usize, y: usize| &r.stdout[(y * w + x) * 3..][..3];
        assert!(px(300, 50)[0] > 180 && px(300, 50)[2] < 40, "{:?}", px(300, 50));
        assert!(px(300, 300)[2] > 190 && px(300, 300)[0] < 40, "{:?}", px(300, 300));
        let a = run(&["-map", "0:a", "-f", "s16le", "-"]).unwrap();
        assert!(a.stderr.is_empty(), "{}", String::from_utf8_lossy(&a.stderr));
        let at = a.stdout.as_chunks::<4>().0.iter().position(|c| i16::from_le_bytes([c[0], c[1]]).abs() > 8000).unwrap() as i64;
        assert!((at - 48000).abs() < 100, "sound is off: {at}");
    }
    /// Encodes /tmp/film.rgba from the test in export.rs.
    #[test]
    fn film() {
        use std::io::Read;
        let Some(out) = std::env::var_os("HUD_ENC") else { return };
        let (w, h) = (1280, 720);
        let mut f = std::fs::File::open("/tmp/film.rgba").unwrap();
        let mut o = Writer::new(Path::new(&out), w, h, 60, false, std::env::var("QP").map_or(20, |q| q.parse().unwrap())).unwrap();
        let mut b = vec![0; w * h * 4];
        let t = std::time::Instant::now();
        while f.read_exact(&mut b).is_ok() {
            o.frame(&b).unwrap();
        }
        println!("{:.0} fps", o.video.size.len() as f32 / t.elapsed().as_secs_f32());
        o.finish().unwrap();
    }
    #[test]
    fn bench() {
        if std::env::var_os("HUD_BENCH").is_none() {
            return;
        }
        for (w, h) in [(1280, 720), (1920, 1080)] {
            let p = std::env::temp_dir().join("hud-bench.mp4");
            let mut o = Writer::new(&p, w, h, 60, true, 20).unwrap();
            let t = std::time::Instant::now();
            for n in 0..120usize {
                let mut img = vec![20u8; w * h * 4];
                for k in 0..12 {
                    let (cx, cy, r) = ((k * 137 + n * (k + 3)) % w, (k * 211 + n * 5) % h, 60 + k * 6);
                    for y in cy.saturating_sub(r)..(cy + r).min(h) {
                        for x in cx.saturating_sub(r)..(cx + r).min(w) {
                            let d = (x.abs_diff(cx).pow(2) + y.abs_diff(cy).pow(2)) as f32;
                            if d < (r * r) as f32 {
                                img[(y * w + x) * 4..][..3].copy_from_slice(&[(d / 40.) as u8, 90, (x * 3) as u8]);
                            }
                        }
                    }
                }
                o.frame(&img).unwrap();
            }
            println!("{h}p: {:.0} fps", 120. / t.elapsed().as_secs_f32());
            o.finish().unwrap();
        }
    }
}
