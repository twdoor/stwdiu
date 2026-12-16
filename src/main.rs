#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
#[cfg(target_os = "linux")]
use twome::desktop;
use twome::{APP_ID, Workspace};

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let vault = match first.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("--help" | "-h") => {
            println!("Usage: twome [--] [VAULT_FOLDER]\n       twome --version");
            #[cfg(target_os = "linux")]
            println!("       twome --install-desktop");
            return;
        }
        Some("--") => arguments.next(),
        Some("--version") if arguments.len() == 0 => {
            println!("twome {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        #[cfg(target_os = "linux")]
        Some("--install-desktop") if arguments.len() == 0 => {
            match desktop::install() {
                Ok(entry) => println!("{}", entry.display()),
                Err(error) => {
                    eprintln!("Install Twome desktop entry: {error:#}");
                    std::process::exit(1);
                }
            }
            return;
        }
        _ => first,
    };
    if arguments.next().is_some() {
        eprintln!("Usage: twome [VAULT_FOLDER]");
        std::process::exit(2);
    }
    let vault = vault.map(PathBuf::from);

    #[cfg(target_os = "linux")]
    if let Err(error) = desktop::refresh() {
        eprintln!("Refresh Twome desktop icon: {error:#}");
    }

    gpui_platform::application()
        .with_assets(ely_core::Assets)
        .run(move |cx: &mut App| {
            if let Err(error) = ely_core::init(cx) {
                eprintln!("Start Twome: {error:#}");
                cx.quit();
                return;
            }
            let bounds = Bounds::centered(None, size(px(1240.), px(810.)), cx);
            let window = cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("Twome".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(570.), px(510.))),
                    app_id: Some(APP_ID.into()),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| Workspace::new(vault, window, cx)),
            );
            if let Err(error) = window {
                eprintln!("Open Twome: {error:#}");
                cx.quit();
                return;
            }
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}
