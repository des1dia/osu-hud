use crate::{
    analyzer::*,
    config::Layout,
    library::{Library, Status},
    mods::*,
    osudb::*,
    recommend::*,
    session::{End, Session},
    feed::Data,
    wm::{HEAD, Pin, Win, Wm},
};
use egui::{Rect, pos2, vec2};
use std::fs;

#[derive(Default)]
struct W(Vec<u8>);
impl W {
    fn b(&mut self, b: impl AsRef<[u8]>) -> &mut Self {
        self.0.extend_from_slice(b.as_ref());
        self
    }
    fn i(&mut self, v: i32) -> &mut Self {
        self.b(v.to_le_bytes())
    }
    fn s(&mut self, s: &str) -> &mut Self {
        if s.is_empty() {
            return self.b([0]);
        }
        self.b([11]);
        let mut n = s.len();
        while n > 127 {
            self.b([(n & 127) as u8 | 128]);
            n >>= 7;
        }
        self.b([n as u8]).b(s)
    }
}
fn db(ids: &[i32], version: i32) -> Vec<u8> {
    let mut w = W::default();
    w.i(version).i(ids.len() as i32).b([0; 9]).s("Tester").i(ids.len() as i32);
    for id in ids {
        if version < 20191106 {
            w.i(0);
        }
        w.s("A").s("").s(&format!("Песня {id}")).s("").s("C").s("Insane").s("a.mp3").s(&format!("m{id}")).s("map.osu").b([4]).b([0; 6]).b([0; 8]);
        for d in [9f32, 4., 5., 8.] {
            w.b(d.to_le_bytes());
        }
        w.b(1.4f64.to_le_bytes());
        for mode in 0..4 {
            w.i(if mode == 0 { 2 } else { 0 });
            for (m, s) in [(0, 5f32), (64, 7.)].iter().filter(|_| mode == 0) {
                w.b([8]).i(*m);
                if version >= 20250107 { w.b([12]).b(s.to_le_bytes()) } else { w.b([13]).b((*s as f64).to_le_bytes()) };
            }
        }
        w.i(200).i(240_000).i(0).i(2);
        w.b((60000f64 / 180.).to_le_bytes()).b(0f64.to_le_bytes()).b([1]).b((-100f64).to_le_bytes()).b(500f64.to_le_bytes()).b([0]);
        w.i(*id).i(id * 10).i(0).b([9; 4]).b([0; 2]).b([0; 4]).b([0]).s("").s("tags").b([0; 2]).s("").b([1]).b((621_355_968_000_000_000 + (1_500_000_000 + *id as i64) * 10_000_000).to_le_bytes()).b([0]).s(&format!("{} A - S", id * 10)).b([0; 8 + 5 + 4 + 1]);
    }
    w.i(5);
    w.0
}
fn tmp(n: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("hud-{n}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    d
}

#[test]
fn osu_db() {
    for v in [20250115, 20240101, 20180101] {
        let d = parse_osu(&db(&[1, 2], v)).unwrap();
        assert!(d.supporter && d.player == "Tester" && d.maps.len() == 2);
        let m = &d.maps[1];
        assert_eq!((m.id, m.set, m.bpm, m.length, &*m.title, m.stars, m.last), (2, 20, 180., 240, "Песня 2", [5., 0., 7., 7. * 1.07], 1_500_000_002));
    }
    let b = db(&[1], 20250115);
    for n in 0..b.len() - 4 {
        assert!(parse_osu(&b[..n]).is_err(), "{n}");
    }
}
#[test]
fn mods_effect() {
    let e = effective(9., 8., 180., 90, DT);
    assert_eq!((e.ar, e.od, e.bpm, e.length), (10.33, 9.78, 270., 60.));
    let e = effective(9., 8., 180., 90, HR);
    assert_eq!((e.ar, e.od), (10., 10.));
    assert_eq!(name(HD | NC | DT | 1), "HDNC");
    assert_eq!(Class::of(HD | DT | NC), Some(Class::DT));
}
fn new_map(id: i32, set: i32) -> String {
    let mut t = format!("osu file format v14\n\n[General]\nAudioFilename: Song.mp3\nMode: 0\n\n[Metadata]\nTitle:New\nArtist:A\nCreator:C\nVersion:x\nTags:stream\nBeatmapID:{id}\nBeatmapSetID:{set}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,300,4,2,1,50,1,0\n\n[HitObjects]\n");
    for i in 0..30 {
        t += &format!("{},{},{},1,0\n", if i % 2 == 0 { 100 } else { 400 }, 100 + i * 5, 300 + i * 300);
    }
    t
}
#[test]
fn library_flow() {
    let d = tmp("lib");
    let (songs, dl) = (d.join("Songs"), d.join("dl"));
    fs::create_dir_all(songs.join("10 A - S")).unwrap();
    fs::create_dir_all(&dl).unwrap();
    fs::write(songs.join("10 A - S/map.osu"), "x").unwrap();
    fs::write(d.join("osu!.db"), db(&[1, 3], 20250115)).unwrap();
    let mut l = Library::open(d.clone(), Some(dl.clone()));
    assert_eq!(l.check(10), Status::Installed);
    assert_eq!(l.check(30), Status::Missing, "the folder is gone, the database still has it");
    assert_eq!(l.check(20), Status::Missing);
    // A browser makes an empty file first.
    fs::write(dl.join("20 A - S.osz"), "").unwrap();
    assert_eq!(l.check(20), Status::Missing);
    let map = new_map(77, 20);
    let osz = crate::zip::write(&[("a [x].osu".into(), map.clone().into()), ("Song.mp3".into(), vec![1])]);
    fs::write(dl.join("20 A - S.osz"), &osz).unwrap();
    assert_eq!(l.check(20), Status::Downloaded);
    fs::write(songs.join("20 A - S.osz"), &osz).unwrap();
    assert_eq!(l.check(20), Status::InSongs);
    assert_eq!((l.full().len(), l.source(20, 77, "")), (1, Some(songs.join("20 A - S.osz"))));
    fs::remove_file(songs.join("20 A - S.osz")).unwrap();
    fs::remove_file(dl.join("20 A - S.osz")).unwrap();
    // osu! unpacks the map: first the folder, then the map, then the song. It is not installed before the end.
    let dir = songs.join("20 A - S");
    fs::create_dir(&dir).unwrap();
    assert!(l.changed());
    assert_eq!(l.rescan(), 1);
    assert_eq!((l.status(20), l.waits()), (Status::Missing, true));
    fs::write(dir.join("a [x].osu"), &map).unwrap();
    l.rescan();
    assert_eq!((l.status(20), l.osu_file(77, ""), l.source(20, 77, "")), (Status::Missing, None, None));
    fs::write(dir.join("Song.mp3"), [1]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(l.changed());
    let v = l.version;
    l.rescan();
    assert!(l.version > v && !l.changed() && !l.waits());
    // osu!.db still knows nothing about it, but everything is here.
    let file = dir.join("a [x].osu");
    assert_eq!((l.status(20), l.osu_file(77, ""), l.source(20, 77, "")), (Status::Installed, Some(file.clone()), Some(file.clone())));
    assert_eq!(crate::library::auto_file(file.clone(), 77), Some(file.clone()));
    let m = l.by_md5(&format!("{:x}", md5::compute(&map))).unwrap();
    assert_eq!((&*m.title, &*m.version, m.set, m.circles, m.length, m.bpm), ("New", "x", 20, 30, 9, 200.));
    assert!(m.stars[0] > 0.5 && m.stars[2] > m.stars[0]);
    let v = l.version;
    l.rescan();
    assert_eq!(l.version, v, "nothing new");
    // osu! was closed: now the map is in the database, once.
    fs::write(d.join("osu!.db"), db(&[1, 2, 3], 20250115)).unwrap();
    assert!(l.changed());
    l.rescan();
    assert_eq!((l.status(20), l.db.maps.iter().filter(|m| m.set == 20).count()), (Status::Installed, 1), "osu! wrote the list after the folder, so the list is right");
    fs::remove_file(&file).unwrap();
    assert_eq!(crate::library::auto_file(file, 77), None);
    // Another program adds a difficulty to a map that osu! knows.
    std::thread::sleep(std::time::Duration::from_millis(30));
    fs::write(dir.join("?"), &map).unwrap();
    fs::write(dir.join("b.osu"), new_map(78, 20)).unwrap();
    l.rescan();
    assert_eq!((l.status(20), l.osu_file(78, ""), l.db.maps.len()), (Status::Installed, Some(dir.join("b.osu")), 4));
    // A folder that was left after the map was deleted, and a map whose song never came.
    let (left, mute) = (songs.join("40 A - S"), songs.join("50 A - S"));
    fs::create_dir(&left).unwrap();
    fs::create_dir(&mute).unwrap();
    fs::write(mute.join("m.osu"), new_map(5, 50)).unwrap();
    l.rescan();
    assert_eq!((l.status(40), l.status(50), l.waits()), (Status::Missing, Status::Missing, true));
    for f in [&left, &mute] {
        fs::File::open(f).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(600)).unwrap();
    }
    l.rescan();
    assert_eq!((l.status(40), l.status(50), l.waits()), (Status::Missing, Status::Installed, false));
    assert_eq!(l.source(50, 5, "").and_then(|f| crate::library::auto_file(f, 5)), None, "no autoplay without a song");
    fs::write(d.join("osu!.me.cfg"), "# osu!\r\nUsername = x\r\nPassword = BeatmapDirectory = y\r\nBeatmapDirectory = Other\r\nSkin = a=b \r\nSkinSamples = 1\r\n").unwrap();
    assert!(Library::open(d.clone(), None).songs.ends_with("Other"));
    let got = crate::library::settings(&d);
    assert_eq!((got.len(), &*got["Skin"]), (2, "a=b"), "the login and other lines are skipped: {got:?}");
    fs::remove_dir_all(d).unwrap();
}
fn sc(id: i32, pp: f32, aim: f32, speed: f32) -> Score {
    Score { id, pp, acc: 98., stars: 5., ar: 9.3, od: 8.5, bpm: 180., length: 100, calc: Some(Calc { stars: 5., aim, speed, ss: pp * 1.1, fc: pp, pp }), ..Default::default() }
}
fn tops() -> Vec<Score> {
    (0..20).map(|i| sc(1000 + i, 300. - i as f32, 2.8, 1.95)).chain((0..6).map(|i| sc(2000 + i, 150. - i as f32, 2.2, 2.4))).collect()
}
#[test]
fn analysis() {
    let a = analyze(&tops()).unwrap();
    let v = |s| a.skills.iter().find(|k| k.skill == s).unwrap().value;
    assert_eq!((v(Aim), v(Speed), v(Stamina)), (Some(100), Some(50), None));
    assert_eq!(a.weak[0], Speed);
    assert!(a.weak.iter().all(|w| !a.strong.contains(w)));
    assert!(analyze(&tops()[..4]).is_none());
    let t = [sc(1, 100., 1., 1.), sc(2, 90., 1., 1.)];
    assert_eq!(gain(&t, 1, 80.), 0.);
    assert!((gain(&t, 1, 110.) - 10.).abs() < 1e-3);
}
#[test]
fn plans() {
    let a = analyze(&tops()).unwrap();
    let mut q = Query { goal: Goal::Weak, pool: Pool::All, round: 0, want: Want::with(Some(HD | DT)) };
    let mut p = plan(&a, None, &q);
    assert_eq!(p.focus.names(), "Speed");
    assert_eq!(search_text(&p, p.focus), "stars>=3.03 stars<=3.52 bpm>=113");
    p.mods = 0;
    assert!(search_text(&p, Some(Stamina).into()).ends_with("length>=110"));
    q.want.skills.flip(Aim);
    q.want.skills.flip(Stamina);
    q.want.set(Field::Stars, Some((5., 6.)));
    q.want.set(Field::Length, Some((0., 300.)));
    let p2 = plan(&a, None, &q);
    assert_eq!((p2.focus.names().as_str(), p2.lo, p2.hi), ("Aim + Stamina", 5., 6.));
    assert_eq!(search_text(&p2, p2.focus), "stars>=3.52 stars<=4.23 length<=450", "own length instead of the usual one for stamina");
    q.want = Want::default();
    q.goal = Goal::Warm;
    assert_eq!(plan(&a, None, &q).max_len, Some(180.));
}
#[test]
fn session_flow() {
    let d = |st: i32, t: f32, score: f64, who: &str, pp: f32| -> Data {
        serde_json::from_value(serde_json::json!({"state": {"number": st}, "profile": {"name": "P", "pp": pp, "globalRank": 500}, "beatmap": {"checksum": "a", "title": "T", "time": {"live": t}}, "play": {"playerName": who, "score": score, "accuracy": 97, "hits": {"300": (score / 10.) as u32, "0": 0}, "pp": {"current": score / 10.}}})).unwrap()
    };
    let mut s = Session::new(0.);
    for x in [d(5, 0., 0., "P", 1000.), d(2, 0., 0., "P", 1000.), d(2, 20000., 500., "P", 1000.), d(2, 100., 0., "P", 1000.), d(2, 30000., 900., "P", 1000.)] {
        s.feed(&x, 1.);
    }
    assert!(s.feed(&d(7, 30000., 900., "P", 1012.), 60.));
    assert_eq!(s.plays.iter().map(|p| p.end).collect::<Vec<_>>(), [End::Retry, End::Pass]);
    assert_eq!(s.pp_gain(), Some(12.));
    for x in [d(2, 0., 0., "Other", 1.), d(2, 9000., 900., "Other", 1.), d(5, 0., 0., "P", 1.), d(2, 0., 0., "P", 1.), d(2, 900., 20., "P", 1.), d(5, 0., 0., "P", 1.)] {
        s.feed(&x, 61.);
    }
    assert_eq!(s.plays.len(), 2);
}
#[test]
fn windows() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx);
    let scr = vec2(1600., 900.);
    let r = |x, y, w, h| Rect::from_min_size(pos2(x, y), vec2(w, h));
    let mut wm = Wm::new(vec![Win::new("a", "A", r(300., 200., 400., 300.), vec2(200., 100.)), Win::new("b", "B", r(1000., 200., 300., 300.), vec2(200., 100.))], scr, &Layout::default());
    let mut t = 0.;
    let mut frame = |wm: &mut Wm, ev: Vec<egui::Event>| {
        t += 0.05;
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Default::default(), scr)), time: Some(t), events: ev, ..Default::default() };
        let _ = ctx.run_ui(raw, |ui| (0..2).for_each(|i| wm.show(ui.ctx(), i, true, 0.9, |ui| { ui.label("x"); })));
    };
    (0..3).for_each(|_| frame(&mut wm, vec![]));
    let btn = |p: egui::Pos2, pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let mv = egui::Event::PointerMoved;
    let mut drag = |wm: &mut Wm, a: egui::Pos2, b: egui::Pos2| {
        frame(wm, vec![mv(a)]);
        frame(wm, vec![btn(a, true)]);
        frame(wm, vec![mv(a.lerp(b, 0.5))]);
        frame(wm, vec![mv(b)]);
        frame(wm, vec![btn(b, false)]);
        for _ in 0..12 {
            frame(wm, vec![]);
        }
    };
    drag(&mut wm, pos2(350., 215.), pos2(450., 265.));
    assert_eq!(wm.wins[0].rect, r(400., 250., 400., 300.));
    drag(&mut wm, pos2(450., 265.), pos2(655., 265.));
    assert_eq!(wm.wins[0].rect.max.x, 1000., "snapped to the neighbour");
    drag(&mut wm, pos2(620., 265.), pos2(25., 20.));
    assert_eq!(wm.wins[0].rect.min, pos2(0., 0.), "snapped to the corner");
    drag(&mut wm, pos2(397., 297.), pos2(497., 347.));
    assert_eq!(wm.wins[0].rect.size(), vec2(500., 350.));
    drag(&mut wm, pos2(498., 348.), pos2(10., 10.));
    assert_eq!(wm.wins[0].rect.size(), vec2(200., 100.), "not below the minimum");
    let max = |w: &Win| w.rect.right_top() + vec2(-42., 16.);
    let p = max(&wm.wins[0]);
    drag(&mut wm, p, p);
    assert_eq!(wm.wins[0].rect, crate::wm::full(scr));
    assert_eq!(wm.layout()["a"].w, 200.);
    drag(&mut wm, pos2(800., 10.), pos2(800., 400.));
    assert_eq!(wm.wins[0].rect.size(), vec2(200., 100.));
    let p = wm.wins[1].rect.right_top() + vec2(-98., 16.);
    drag(&mut wm, p, p);
    let at = wm.wins[1].rect.right_top();
    assert_eq!(wm.wins[1].pin, Pin::Off);
    let q = at + vec2(-112. + 60., HEAD + 4. + 6. + 42. + 5. + 20.);
    drag(&mut wm, q, q);
    assert!(wm.wins[1].pin == Pin::Menus, "{:?}", wm.wins[1].pin);
    let p = at + vec2(-70., 16.);
    drag(&mut wm, p, p);
    assert!(wm.wins[1].rolled);
    let l = Layout { wins: wm.layout(), ..Default::default() };
    let again = Wm::new(vec![Win::new("b", "B", r(0., 0., 1., 1.), vec2(200., 100.))], scr, &l);
    assert_eq!(again.wins[0].rect, wm.wins[1].rect);
    wm.resize(vec2(1280., 720.));
    assert!(wm.wins.iter().all(|w| w.rect.min.x >= 0. && w.rect.min.y <= 720. - 32.));
}
#[test]
fn a_fail_ends_early() {
    let text: String = (0..20).map(|i| format!("256,192,{},1,0,0:0:0:0:\n", 1000 + i * 500)).collect();
    let map = format!("osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,50,1,0\n\n[HitObjects]\n{text}");
    let left = |end: i64| {
        let mut m = crate::judge::Map::load(map.as_bytes(), 0).unwrap();
        let f: Vec<_> = (0..=end / 10).map(|i| crate::osr::Frame { t: i * 10, x: 0., y: 0., keys: 0 }).collect();
        crate::review::fit(&mut m, &f);
        m.objs.len()
    };
    // The last note is at 10.5 s. A replay may stop a little earlier than the map.
    assert_eq!([left(11_000), left(10_000), left(5_300), left(500)], [20, 20, 9, 20]);
}
