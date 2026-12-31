//! A process with the memory layout of osu!stable: song select, play, results. mem.rs reads it at these addresses.
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    use asdf_overlay_common::{event::{OverlayEvent as E, surface::*, window::{WindowEvent, input::*}}, ipc::*};
    use std::{fs, num::NonZeroU8, time::Duration};
    use tokio::{io::*, net::windows::named_pipe::ServerOptions, sync::mpsc, time::sleep};
    let dir = std::env::var("HUD_DATA").unwrap();
    if let Some(l) = std::env::args().nth(1) {
        fs::write(format!("{dir}\\link.txt"), l).unwrap();
        return;
    }
    std::thread::spawn(memory);
    let s = ServerOptions::new().first_pipe_instance(true).create(r"\\.\pipe\hud-selftest").unwrap();
    s.connect().await.unwrap();
    let (mut rx, mut tx) = split(s);
    let (q, mut out) = mpsc::unbounded_channel::<ServerToClientPacket>();
    tokio::spawn(async move {
        while let Some(p) = out.recv().await {
            let b = rmp_serde::to_vec(&p).unwrap();
            Frame { size: b.len() as _ }.write(&mut tx).await.unwrap();
            tx.write_all(&b).await.unwrap();
            tx.flush().await.unwrap();
        }
    });
    let q2 = q.clone();
    let log = format!("{dir}\\requests.txt");
    let _ = fs::remove_file(&log);
    tokio::spawn(async move {
        use std::io::Write;
        while let Ok(f) = Frame::read(&mut rx).await {
            let mut b = vec![0; f.size as usize];
            rx.read_exact(&mut b).await.unwrap();
            let r: ClientRequest = rmp_serde::from_slice(&b).unwrap();
            writeln!(fs::OpenOptions::new().create(true).append(true).open(&log).unwrap(), "{:?}", r.req).unwrap();
            if format!("{:?}", r.req).contains("block: false") {
                let q = q2.clone();
                tokio::spawn(async move {
                    sleep(Duration::from_millis(250)).await;
                    let _ = q.send(ServerToClientPacket::Event(E::InputBlockingEnded));
                });
            }
            let _ = q2.send(ServerToClientPacket::Response { id: r.id, payload: rmp_serde::to_vec(&Ok::<(), asdf_overlay_common::request::Error>(())).unwrap() });
        }
    });
    let ev = |e| { let _ = q.send(ServerToClientPacket::Event(e)); };
    let win = |i| E::Window { id: 7, event: WindowEvent::Input(i) };
    let key = |c: u8, on| win(InputEvent::Keyboard(KeyboardInput::Key { key: Key::new(NonZeroU8::new(c).unwrap(), false, NonZeroU8::new(1).unwrap()), state: if on { KeyInputState::Pressed } else { KeyInputState::Released } }));
    let cur = |x, y, event| win(InputEvent::Cursor(CursorInput { event, pos: InputPosition { x, y } }));
    let btn = |on| CursorEvent::Action { action: CursorAction::Left, state: if on { CursorInputState::Pressed { click_count: 1 } } else { CursorInputState::Released } };
    let snap = |n: &str| { let _ = fs::copy(format!("{dir}\\frame.raw"), format!("{dir}\\{n}.raw")); let _ = fs::copy(format!("{dir}\\frames.json"), format!("{dir}\\{n}.txt")); };
    let info = SurfaceInfo { api: SurfaceType::Direct3D9 { window_id: 7 }, gpu_id: GpuLuid { low: 0, high: 0 }, keyed_mutex: false };
    let ms = |n| sleep(Duration::from_millis(n));
    ev(E::Window { id: 7, event: WindowEvent::Added { width: 1600, height: 900 } });
    ev(E::Surface { id: 1, event: SurfaceEvent::Added { width: 1600, height: 900, info } });
    // Own steps instead of the usual ones: "wait 100", "key 16 1", "move 10 20", "leave 10 20", "down 10 20", "up 10 20", "wheel 10 20 -120", "snap name".
    if let Ok(steps) = fs::read_to_string(format!("{dir}\\steps.txt")) {
        for l in steps.lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            let n = |i: usize| w.get(i).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
            match w.first().copied().unwrap_or("") {
                "wait" => ms(n(1) as u64).await,
                "key" => ev(key(n(1) as u8, n(2) != 0)),
                "move" => ev(cur(n(1), n(2), CursorEvent::Move)),
                "leave" => ev(cur(n(1), n(2), CursorEvent::Leave)),
                "down" => ev(cur(n(1), n(2), btn(true))),
                "up" => ev(cur(n(1), n(2), btn(false))),
                "wheel" => ev(cur(n(1), n(2), CursorEvent::Scroll { axis: ScrollAxis::Y, delta: n(3) as i16 })),
                "snap" => snap(w[1]),
                _ => {}
            }
        }
        return;
    }
    ms(11000).await; snap("a_select");
    for (c, on) in [(16, true), (9, true), (9, true), (9, true), (9, false), (16, false)] { ev(key(c, on)); }
    ms(9000).await; snap("b_menu");
    ev(cur(150, 40, CursorEvent::Move)); ms(100).await;
    ev(cur(150, 40, btn(true))); ms(100).await;
    for i in 1..=20 { ev(cur(150 + i * 20, 40 + i * 10, CursorEvent::Move)); ms(20).await; }
    ev(cur(550, 240, btn(false))); ms(100).await;
    ev(cur(600, 500, CursorEvent::Move)); ms(100).await;
    for _ in 0..6 { ev(cur(600, 500, CursorEvent::Scroll { axis: ScrollAxis::Y, delta: -120 })); ms(60).await; }
    ev(key(116, true)); ev(key(116, false));
    ms(1500).await; snap("c_moved");
    ev(key(27, true)); ev(key(27, false));
    ms(700).await;
    ev(E::Surface { id: 2, event: SurfaceEvent::Added { width: 1280, height: 720, info } });
    ev(E::Surface { id: 1, event: SurfaceEvent::Destroyed });
    ms(3000).await; snap("d_resized");
    let combo = || for (c, on) in [(16, true), (9, true), (9, false), (16, false)] { ev(key(c, on)); };
    combo(); ms(400).await;
    combo(); ms(60).await;
    combo(); ms(1500).await; snap("e_reopened");
    ev(cur(1000, 235, CursorEvent::Move)); ms(150).await;
    ev(cur(1000, 235, btn(true))); ms(60).await;
    ev(cur(1000, 235, btn(false))); ms(1500).await; snap("f_clicked");
    sleep(Duration::from_secs(60)).await;
}

#[cfg(windows)]
fn memory() {
    use std::{thread::sleep, time::Duration};
    use windows::Win32::System::Memory::*;
    const SIZE: usize = 1 << 20;
    let start = (0x1000_0000usize..0x7000_0000).step_by(0x100_0000).find_map(|a| { let p = unsafe { VirtualAlloc(Some(a as _), SIZE, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) }; (!p.is_null()).then_some(p as usize) }).unwrap();
    let top = std::cell::Cell::new(start as u32 + 0x100);
    let alloc = |n: u32| { let a = top.get(); top.set(a + ((n + 15) & !15)); a };
    let w = |a: u32, b: &[u8]| unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), a as usize as *mut u8, b.len()) };
    let p = |a: u32, v: u32| w(a, &v.to_le_bytes());
    let code = |s: &str| { let a = alloc(0x100) + 0x40; w(a, &s.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap_or(0x11)).collect::<Vec<_>>()); a };
    let base = code("F8 01 74 04 83 65");
    let status = code("48 83 F8 04 73 1E");
    let time = code("5E 5F 5D C3 A1 ?? ?? ?? ?? 89 45 04");
    let rul = code("7D 15 A1 ?? ?? ?? ?? 85 C0");
    let mods = code("C8 FF ?? ?? ?? ?? ?? 81 0D ?? ?? ?? ?? ?? 08 00 00");
    let prof = code("FF 15 ?? ?? ?? ?? A1 ?? ?? ?? ?? 8B 48 54 33 D2");
    let rep = code("55 8B EC 80 3D ?? ?? ?? ?? 00 75 26 80 3D");
    let str = |at: u32, t: &str| { let u: Vec<u16> = t.encode_utf16().collect(); let a = alloc(8 + u.len() as u32 * 2); p(a + 4, u.len() as u32); w(a + 8, &u.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>()); p(at, a); };
    let (cs, ct, cm, cr) = (alloc(4), alloc(4), alloc(4), alloc(4));
    for (at, c) in [(status - 4, cs), (time + 5, ct), (mods + 9, cm), (rep + 0x46, cr)] { p(at, c); }
    let (bm, bp, u, up) = (alloc(0x140), alloc(4), alloc(0x100), alloc(4));
    p(base - 0xc, bp); p(bp, bm); p(prof + 7, up); p(up, u);
    for (o, t) in [(0x6c, "md5-4"), (0x90, "map.osu"), (0x24, "Velvet Static"), (0xac, "Extra"), (0x78, "900004 Demo - Velvet Static")] { str(bm + o, t); }
    p(bm + 0xc8, 5004); p(bm + 0xcc, 900004);
    str(u + 0x30, "Tester"); p(u + 0x84, 48000); p(u + 0x88, 4210);
    p(cs, 5);
    let (rs, r, g, s, hp, m, l, items) = (alloc(8), alloc(0x200), alloc(0x80), alloc(0xb0), alloc(0x30), alloc(0x10), alloc(0x10), alloc(0x2000));
    p(rul - 0xb, rs);
    p(g + 0x38, s); p(g + 0x40, hp); w(hp + 0x1c, &200f64.to_le_bytes()); p(s + 0x1c, m); str(s + 0x28, "Tester"); p(s + 0x38, l); p(l + 4, items);
    sleep(Duration::from_secs(18));
    p(rs + 4, r); p(r + 0x64, g); p(cs, 2);
    for n in 1..=600u32 {
        let n100 = n / 60;
        for (o, v) in [(0x8a, n - n100), (0x88, n100), (0x68, n)] { w(s + o, &(v as u16).to_le_bytes()); }
        p(items + 8 + 4 * (n - 1), if n % 2 == 0 { 9 } else { -9i32 as u32 }); p(l + 0xc, n);
        p(ct, n * 250); p(s + 0x78, n * 1000);
        sleep(Duration::from_millis(18));
    }
    p(r + 0x38, s); p(cs, 7);
    sleep(Duration::from_secs(3));
    p(cs, 5);
    sleep(Duration::from_secs(9));
    std::process::exit(0);
}
