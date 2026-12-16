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
    let Some(platform) = jni::shared_platform() else {
        log::error!("Could not start the Android platform");
        return;
    };
    let Some(files) = app.internal_data_path() else {
        log::error!("Android did not provide a private files directory");
        return;
    };
    Application::with_platform(platform.into_rc())
        .with_assets(ely_core::Assets)
        .run(move |cx| {
            if let Err(error) = ely_core::init(cx) {
                log::error!("Start Twome: {error:#}");
                cx.quit();
                return;
            }
            if let Err(error) = cx.open_window(WindowOptions::default(), move |window, cx| {
                cx.new(|cx| {
                    twome::Workspace::mobile(
                        files,
                        std::sync::Arc::new(storage::AndroidFolders),
                        window,
                        cx,
                    )
                })
            }) {
                log::error!("Open Twome: {error:#}");
                cx.quit();
            }
        });
}
