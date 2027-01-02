#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod analyzer;
mod api;
mod audio;
mod auto;
mod cloud;
mod collections;
mod config;
mod desktop;
mod ends;
mod engine;
mod export;
mod feed;
mod find;
mod form;
mod game;
mod genre;
mod images;
#[cfg(windows)]
mod inject;
mod info;
#[cfg_attr(not(windows), allow(unused))]
mod keys;
mod home;
mod launcher;
mod library;
mod look;
mod maps;
mod mem;
mod mods;
mod mp4;
mod judge;
mod kit;
mod jump;
mod nostalgia;
mod notice;
mod osr;
mod osudb;
mod pools;
mod pp;
mod practice;
mod recommend;
mod review;
mod reps;
mod trends;
mod player;
mod session;
mod signs;
mod skin;
mod song;
mod send;
mod share;
mod social;
mod setup;
#[cfg(test)]
mod tests;
mod trainer;
mod training;
mod update;
mod tags;
mod theme;
mod ui;
mod win;
mod view;
mod web;
#[cfg(any(windows, test))]
mod wheel;
mod wm;
mod zip;

use config::{Config, Mode};

fn main() -> anyhow::Result<()> {
    std::panic::set_hook(Box::new(|e| {
        config::log(&format!("Crash: {e}"));
        // Without the main thread there is no overlay: do not stay in the background.
        if std::thread::current().name() == Some("main") {
            win::exit();
        }
    }));
    if std::env::args().any(|a| a == "--watch") {
        win::watch();
        return Ok(());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "demo")]
    if let Ok(o) = std::env::var("HUD_EXPORT") {
        export::by_hand(&args, &o);
        return Ok(());
    }
    if !args.iter().any(|a| a == "--overlay") {
        // One launcher is enough: if it is already running, it does the work.
        let start = std::time::Instant::now();
        loop {
            if win::tell(&args) {
                return Ok(());
            }
            // It may be starting right now.
            if !win::launcher_open() || start.elapsed().as_secs() > 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        if let Err(e) = launcher::run(launcher::Open::parse(&args)) {
            config::log(&format!("Launcher: {e:#}"));
        }
        win::exit();
    }
    let Some(quit) = win::Quit::create() else { return Ok(()) };
    // The previous log stays: it shows how the last run ended.
    let _ = std::fs::rename(config::data_dir().join("log.txt"), config::data_dir().join("log-old.txt"));
    std::thread::spawn(move || {
        quit.wait();
        win::exit();
    });
    let cfg: Config = config::load("config.json");
    let hub = engine::Hub::start(cfg);
    share::serve();
    let r = match hub.cfg.mode {
        #[cfg(windows)]
        Mode::Inject => inject::run(hub),
        #[cfg(not(windows))]
        Mode::Inject => desktop::run(hub),
        Mode::Desktop => desktop::run(hub),
    };
    config::log(&format!("HUD stopped: the overlay window is closed {}", r.err().map_or(String::new(), |e| format!("({e:#})"))));
    win::exit()
}
