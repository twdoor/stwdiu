use std::path::Path;

use anyhow::{Context, Result, bail};
use gpui_mobile::{android::jni as platform, packages::file_selector};
use jni::objects::JValue;
use serde_json::{Value, json};
use twome::mobile_storage::{FolderItem, VaultProvider};

pub struct AndroidFolders;

fn request(args: Value) -> Result<Value> {
    let reply = platform::with_env(|env| {
        let activity = platform::activity(env)?;
        let payload = env
            .new_string(args.to_string())
            .map_err(|e| e.to_string())?;
        let result = env
            .call_method(
                &activity,
                jni::jni_str!("vaultRequest"),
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
        .context("Missing folder response")?
        .take())
}

impl VaultProvider for AndroidFolders {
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
}
