// Sürüm derlemesinde arkada boş bir konsol penceresi açılmasın.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod clipimage;
mod complete;
mod keymap;
mod boxdraw;
mod editor;
mod git;
mod history;
mod i18n;
mod input;
mod keys;
mod settings;
mod shell;
mod syntax;
mod terminal;
mod theme;
mod workspace;

use std::path::PathBuf;

use gpui::{App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};

use settings::Settings;
use workspace::Workspace;

/// Çökme olursa nedeni `%APPDATA%\reyminal\crash.log` dosyasına yazılır (pencereli
/// uygulamanın konsolu yok; yoksa iz kaybolur).
fn install_crash_log() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = settings::Settings::config_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let trace = std::backtrace::Backtrace::force_capture();
            let entry = format!("--- {secs} ---\n{info}\n{trace}\n");
            use std::io::Write as _;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
                let _ = f.write_all(entry.as_bytes());
            }
        }
        default(info);
    }));
}

fn main() {
    install_crash_log();
    // Kullanım: reyminal [klasör] [-e komut...]
    // Klasör verilirse o klasörün oturumu açılır (yoksa eklenir); verilmezse son oturum.
    // `-e` ile ilk sekmede kabuk açılınca bir komut çalışır.
    let mut args = std::env::args().skip(1);
    let mut initial_dir = None;
    let mut command = None;
    while let Some(arg) = args.next() {
        if arg == "-e" {
            command = Some(args.by_ref().collect::<Vec<_>>().join(" "));
        } else if initial_dir.is_none() && std::path::Path::new(&arg).is_dir() {
            initial_dir = Some(PathBuf::from(arg).canonicalize().unwrap_or_default());
        }
    }
    // canonicalize Windows'ta \\?\ öneki ekler; kullanıcıya görünen yolda istemiyoruz.
    let initial_dir = initial_dir.filter(|p| !p.as_os_str().is_empty()).map(|p| {
        let s = p.to_string_lossy();
        PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
    });

    Application::new().run(move |cx: &mut App| {
        // Hack yazı tipi programın içinde gelir (MIT / Bitstream Vera lisansı, assets/fonts).
        let _ = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Hack-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Hack-Bold.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Hack-Italic.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Hack-BoldItalic.ttf").as_slice()),
        ]);
        cx.set_global(Settings::load());
        Settings::watch(cx);

        let bounds = Bounds::centered(None, size(px(1200.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Reyminal".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_min_size: Some(size(px(560.), px(320.))),
            app_id: Some("Reyminal".into()),
            ..Default::default()
        };

        cx.open_window(options, |window, cx| {
            cx.new(|cx| Workspace::new(initial_dir.clone(), command.clone(), window, cx))
        })
        .expect("pencere açılamadı");

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
