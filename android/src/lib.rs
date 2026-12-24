#![cfg(target_os = "android")]

mod storage;

use android_activity::AndroidApp;
use gpui_mobile::{
    android::{init_logger, jni},
    gpui::{AppContext, Application, WindowOptions},
};

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    init_logger();
    jni::install_panic_hook();
    jni::init_platform(&app);
    storage::sync_hardware_keyboard();
    let Some(platform) = jni::shared_platform() else {
        log::error!("Could not start the Android platform");
        return;
    };
    let Some(files) = app.internal_data_path() else {
        log::error!("Android did not provide a private files directory");
        return;
    };
    Application::with_platform(platform.into_rc())
        .with_assets(stwdiu_ui::Assets)
        .run(move |cx| {
            if let Err(error) = stwdiu_ui::init(cx) {
                log::error!("Start Stwdiu: {error:#}");
                cx.quit();
                return;
            }
            let open = cx.open_window(WindowOptions::default(), move |window, cx| {
                let mut seen = storage::hardware_keyboard_epoch();
                let workspace = cx.new(|cx| {
                    stwdiu::Workspace::mobile(
                        files,
                        std::sync::Arc::new(storage::AndroidFolders),
                        window,
                        cx,
                    )
                });
                let weak = workspace.downgrade();
                cx.spawn(async move |cx| {
                    loop {
                        seen = storage::wait_hardware_keyboard_change(seen).await;
                        if weak
                            .update(cx, |view, cx| view.sync_hardware_keyboard(cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                workspace
            });
            cx.spawn(async move |cx| {
                if let Err(error) = open.await {
                    log::error!("Open Stwdiu: {error:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
