#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
#[cfg(target_os = "linux")]
use stwdiu::desktop;
use stwdiu::{APP_ID, Workspace};

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let vault = match first.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("--help" | "-h") => {
            println!("Usage: stwdiu [--] [VAULT_FOLDER]\n       stwdiu --version");
            #[cfg(target_os = "linux")]
            println!("       stwdiu --install-desktop");
            return;
        }
        Some("--") => arguments.next(),
        Some("--version") if arguments.len() == 0 => {
            println!("stwdiu {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        #[cfg(target_os = "linux")]
        Some("--install-desktop") if arguments.len() == 0 => {
            match desktop::install() {
                Ok(entry) => println!("{}", entry.display()),
                Err(error) => {
                    eprintln!("Install Stwdiu desktop entry: {error:#}");
                    std::process::exit(1);
                }
            }
            return;
        }
        _ => first,
    };
    if arguments.next().is_some() {
        eprintln!("Usage: stwdiu [VAULT_FOLDER]");
        std::process::exit(2);
    }
    let vault = vault.map(PathBuf::from);

    #[cfg(target_os = "linux")]
    if let Err(error) = desktop::refresh() {
        eprintln!("Refresh Stwdiu desktop icon: {error:#}");
    }

    gpui_platform::application()
        .with_assets(stwdiu_ui::Assets)
        .run(move |cx: &mut App| {
            if let Err(error) = stwdiu_ui::init(cx) {
                eprintln!("Start Stwdiu: {error:#}");
                cx.quit();
                return;
            }
            let bounds = Bounds::centered(None, size(px(1240.), px(810.)), cx);
            let open = cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("Stwdiu".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(570.), px(510.))),
                    app_id: Some(APP_ID.into()),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| Workspace::new(vault, window, cx)),
            );
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.spawn(async move |cx| {
                if let Err(error) = open.await {
                    eprintln!("Open Stwdiu: {error:#}");
                    cx.update(|cx| cx.quit());
                    return;
                }
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}
