use std::{
    ffi::c_void,
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context as TaskContext, Poll, Waker},
};

use anyhow::{Context, Result, bail};
use gpui_mobile::{android::jni as platform, packages::file_selector};
use jni::objects::JValue;
use serde_json::{Value, json};
use stwdiu::mobile_storage::{AndroidInstaller, FolderItem, InstallerApp, VaultProvider};

static HARDWARE_KEYBOARD: AtomicBool = AtomicBool::new(false);
static KEYBOARD_CHANGE: Mutex<(u64, Option<Waker>)> = Mutex::new((0, None));

fn set_hardware_keyboard(connected: bool) {
    let prev = HARDWARE_KEYBOARD.swap(connected, Ordering::AcqRel);
    if prev != connected {
        let mut state = KEYBOARD_CHANGE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        state.0 = state.0.wrapping_add(1);
        if let Some(waker) = state.1.take() {
            waker.wake();
        }
    }
}

pub fn hardware_keyboard_epoch() -> u64 {
    KEYBOARD_CHANGE
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .0
}

pub fn wait_hardware_keyboard_change(seen: u64) -> impl Future<Output = u64> {
    struct Wait(u64);
    impl Future for Wait {
        type Output = u64;
        fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<u64> {
            let mut state = KEYBOARD_CHANGE
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if state.0 != self.0 {
                Poll::Ready(state.0)
            } else {
                state.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
    Wait(seen)
}

pub fn sync_hardware_keyboard() {
    let connected = platform::with_env(|env| {
        let activity = platform::activity(env)?;
        let value = env
            .call_method(
                &activity,
                jni::jni_str!("hasHardwareKeyboard"),
                jni::jni_sig!("()Z"),
                &[],
            )
            .and_then(|v| v.z())
            .map_err(|e| {
                env.exception_clear();
                e.to_string()
            })?;
        Ok(value)
    })
    .unwrap_or(false);
    set_hardware_keyboard(connected);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_org_twdoor_twome_TwomeActivity_nativeHardwareKeyboard(
    _env: *mut c_void,
    _class: *mut c_void,
    connected: u8,
) {
    set_hardware_keyboard(connected != 0);
}

pub struct AndroidFolders;

fn request(args: Value) -> Result<Value> {
    activity_request(args, false)
}

fn update_request(args: Value) -> Result<Value> {
    activity_request(args, true)
}

fn activity_request(args: Value, update: bool) -> Result<Value> {
    let reply = platform::with_env(|env| {
        let activity = platform::activity(env)?;
        let payload = env
            .new_string(args.to_string())
            .map_err(|e| e.to_string())?;
        let result = env
            .call_method(
                &activity,
                if update {
                    jni::jni_str!("updateRequest")
                } else {
                    jni::jni_str!("vaultRequest")
                },
                jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                &[JValue::Object(&payload)],
            )
            .and_then(|v| v.l())
            .map_err(|e| {
                env.exception_clear();
                e.to_string()
            })?;
        Ok(platform::get_string(env, &result))
    })
    .map_err(anyhow::Error::msg)?;
    let mut reply: Value = serde_json::from_str(&reply)?;
    if let Some(message) = reply["error"].as_str() {
        bail!("{message}");
    }
    Ok(reply
        .get_mut("value")
        .context("Missing activity response")?
        .take())
}

impl VaultProvider for AndroidFolders {
    fn open_external_url(&self, url: &str) -> Result<()> {
        update_request(json!({"op":"openUrl","url":url}))?;
        Ok(())
    }

    fn http_get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let response = update_request(json!({"op":"httpGet","url":url,"maxBytes":max_bytes}))?;
        Ok(serde_json::from_value::<String>(response)?.into_bytes())
    }

    fn apk_installers(&self) -> Result<Vec<InstallerApp>> {
        Ok(serde_json::from_value(update_request(
            json!({"op":"apkInstallers"}),
        )?)?)
    }

    fn request_install_permission(&self) -> Result<bool> {
        Ok(serde_json::from_value(update_request(
            json!({"op":"permission"}),
        )?)?)
    }

    fn download_file(&self, url: &str, destination: &Path, max_bytes: usize) -> Result<String> {
        Ok(serde_json::from_value(update_request(json!({
            "op":"downloadFile","url":url,"destination":destination,"maxBytes":max_bytes
        }))?)?)
    }

    fn install_apk(&self, apk: &Path, version: &str, mode: AndroidInstaller) -> Result<()> {
        update_request(json!({
            "op":"installApk",
            "apk":apk,
            "version":version,
            "mode":mode.value()
        }))?;
        Ok(())
    }

    fn check_access(&self, tree: &str) -> Result<()> {
        request(json!({"op":"access", "tree":tree}))?;
        Ok(())
    }

    fn pick_template_folder(&self) -> Result<Option<String>> {
        // Read a one-time copy. Only linked vaults request persistent access.
        file_selector::get_directory_path(None).map_err(anyhow::Error::msg)
    }

    fn pick_image(&self, destination: &Path) -> Result<bool> {
        let options = file_selector::OpenFileOptions {
            accept_type_groups: vec![file_selector::TypeGroup {
                mime_types: vec!["image/*".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let Some(file) = file_selector::open_file(&options).map_err(anyhow::Error::msg)? else {
            return Ok(false);
        };
        request(json!({"op":"pickedImage","uri":file.path,"cache":destination}))?;
        Ok(true)
    }

    fn read_image(&self, tree: &str, path: &Path, destination: &Path) -> Result<()> {
        request(json!({"op":"readImage","tree":tree,"path":path,"cache":destination}))?;
        Ok(())
    }

    fn create_image(&self, tree: &str, path: &Path, source: &Path) -> Result<()> {
        request(json!({"op":"createImage","tree":tree,"path":path,"cache":source}))?;
        Ok(())
    }

    fn export_file(&self, tree: &str, path: &Path, source: &Path, mime: &str) -> Result<()> {
        request(json!({"op":"exportFile","tree":tree,"path":path,"cache":source,"mime":mime}))?;
        Ok(())
    }

    fn pick(&self) -> Result<Option<(String, String)>> {
        let Some(tree) = file_selector::get_directory_path(None).map_err(anyhow::Error::msg)?
        else {
            return Ok(None);
        };
        let name = request(json!({"op":"link", "tree":tree}))?;
        Ok(Some((tree, serde_json::from_value(name)?)))
    }

    fn list(&self, tree: &str, path: &Path) -> Result<Vec<FolderItem>> {
        Ok(serde_json::from_value(request(
            json!({"op":"list", "tree":tree, "path":path}),
        )?)?)
    }

    fn list_plugin_files(&self, tree: &str, path: &Path) -> Result<Vec<FolderItem>> {
        Ok(serde_json::from_value(request(
            json!({"op":"listPlugin", "tree":tree, "path":path}),
        )?)?)
    }

    fn read(&self, tree: &str, path: &Path) -> Result<String> {
        Ok(serde_json::from_value(request(
            json!({"op":"read", "tree":tree, "path":path}),
        )?)?)
    }

    fn optional(&self, tree: &str, path: &Path) -> Result<Option<String>> {
        Ok(serde_json::from_value(request(
            json!({"op":"optional", "tree":tree, "path":path}),
        )?)?)
    }

    fn trash(&self, tree: &str, path: &Path) -> Result<()> {
        request(json!({"op":"trash","tree":tree,"path":path}))?;
        Ok(())
    }

    fn read_listed(&self, tree: &str, path: &Path) -> Result<String> {
        Ok(serde_json::from_value(request(
            json!({"op":"read", "tree":tree, "path":path, "listed":true}),
        )?)?)
    }

    fn write(&self, tree: &str, path: &Path, expected: Option<&str>, text: &str) -> Result<()> {
        request(json!({
            "op": if expected.is_some() { "write" } else { "create" },
            "tree":tree, "path":path, "expected":expected, "text":text
        }))?;
        Ok(())
    }

    fn remove(&self, tree: &str, path: &Path, expected: &str) -> Result<()> {
        request(json!({"op":"remove","tree":tree,"path":path,"expected":expected}))?;
        Ok(())
    }

    fn create_folder(&self, tree: &str, path: &Path) -> Result<()> {
        request(json!({"op":"mkdir", "tree":tree, "path":path}))?;
        Ok(())
    }

    fn forget(&self, tree: &str) -> Result<()> {
        request(json!({"op":"forget", "tree":tree}))?;
        Ok(())
    }

    fn sync_system_bars(&self, dark: bool, bg_rgb: u32) {
        let light_bars = !dark;
        let argb = (0xFF00_0000u32 | (bg_rgb & 0x00FF_FFFF)) as i32;
        let _ = platform::with_env(|env| {
            let activity = platform::activity(env)?;
            let _ = env.call_method(
                &activity,
                jni::jni_str!("setSystemBars"),
                jni::jni_sig!("(ZI)V"),
                &[JValue::Bool(light_bars), JValue::Int(argb)],
            );
            env.exception_clear();
            Ok(())
        });
    }

    fn take_pending_pick(&self) -> Result<Option<(String, String)>> {
        let pending = platform::with_env(|env| {
            let activity = platform::activity(env)?;
            let result = env
                .call_method(
                    &activity,
                    jni::jni_str!("takePendingTreePick"),
                    jni::jni_sig!("()Ljava/lang/String;"),
                    &[],
                )
                .and_then(|v| v.l())
                .map_err(|e| {
                    env.exception_clear();
                    e.to_string()
                })?;
            if result.is_null() {
                return Ok(None);
            }
            let uri = platform::get_string(env, &result);
            Ok((!uri.is_empty()).then_some(uri))
        })
        .map_err(anyhow::Error::msg)?;
        let Some(tree) = pending else {
            return Ok(None);
        };
        let name = request(json!({"op":"link", "tree":tree}))?;
        Ok(Some((tree, serde_json::from_value(name)?)))
    }

    fn has_hardware_keyboard(&self) -> bool {
        HARDWARE_KEYBOARD.load(Ordering::Acquire)
    }
}
