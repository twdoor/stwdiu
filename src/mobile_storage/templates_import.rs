use super::*;
use crate::plugins::PluginRegistry;

const MAX_PLUGIN_DEPTH: usize = 4;
const MAX_PLUGIN_FILES: usize = 64;

fn allowed_plugin_file(name: &str) -> bool {
    !name.starts_with('.')
        && Path::new(name)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "toml" | "md" | "lua" | "css" | "txt" | "json"
                )
            })
}

fn copy_provider_plugin_dir(
    provider: &dyn VaultProvider,
    tree: &str,
    rel: &Path,
    dest: &Path,
    depth: usize,
    copied: &mut usize,
) -> Result<()> {
    ensure!(depth <= MAX_PLUGIN_DEPTH, "Plugin folder nesting is too deep");
    fs::create_dir_all(dest)?;
    match provider.list_plugin_files(tree, rel) {
        Ok(items) => {
            for item in items {
                if item.name.starts_with('.') {
                    continue;
                }
                let child_rel = if rel.as_os_str().is_empty() {
                    PathBuf::from(&item.name)
                } else {
                    rel.join(&item.name)
                };
                let child_dest = dest.join(&item.name);
                if item.folder {
                    copy_provider_plugin_dir(
                        provider,
                        tree,
                        &child_rel,
                        &child_dest,
                        depth + 1,
                        copied,
                    )?;
                } else if allowed_plugin_file(&item.name) {
                    *copied += 1;
                    ensure!(*copied <= MAX_PLUGIN_FILES, "Plugin folder contains too many files");
                    let contents = provider.read(tree, &child_rel)?;
                    fs::write(&child_dest, contents)?;
                }
            }
            Ok(())
        }
        Err(_) if rel.as_os_str().is_empty() => {
            // Fallback for simple providers that only support direct reads on known v1 files.
            for name in ["plugin.toml", "starter.md", "style.toml"] {
                if let Some(text) = provider.optional(tree, Path::new(name))? {
                    *copied += 1;
                    fs::write(dest.join(name), text)?;
                }
            }
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn verify_replaceable_plugin_dir(dir: &Path, depth: usize) -> Result<()> {
    ensure!(depth <= MAX_PLUGIN_DEPTH, "Existing plugin folder is nested too deeply");
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        let name_str = name.to_str().unwrap_or("");
        let ftype = item.file_type()?;
        if ftype.is_dir() && !name_str.starts_with('.') {
            verify_replaceable_plugin_dir(&item.path(), depth + 1)?;
        } else {
            ensure!(
                ftype.is_file() && allowed_plugin_file(name_str),
                "That plugin folder contains additional unrecognized files"
            );
        }
    }
    Ok(())
}

/// Import a v1 template or v2 Lua/addon plugin folder from the storage provider.
/// The selected source folder remains untouched, even when updating an existing copy.
pub(crate) fn import_template(provider: &dyn VaultProvider, config: &Path) -> Result<bool> {
    let Some(tree) = provider.pick_template_folder()? else {
        return Ok(false);
    };
    let staging = tempfile::tempdir_in(config)?;
    let source = staging.path().join("plugins/staged");
    let mut copied = 0usize;
    copy_provider_plugin_dir(provider, &tree, Path::new(""), &source, 0, &mut copied)?;

    let registry = PluginRegistry::load(staging.path(), None);
    if let Some(summary) = registry.error_summary() {
        anyhow::bail!("{summary}");
    }
    let plugin = registry
        .plugins
        .first()
        .context("No valid plugin.toml in the selected folder")?;
    let installed = config.join("plugins");
    fs::create_dir_all(&installed)?;
    let target = installed.join(&plugin.id);
    let backup = staging.path().join("previous");
    if target.try_exists()? {
        // Never replace a manually installed folder containing unrecognized files.
        verify_replaceable_plugin_dir(&target, 0)?;
        fs::rename(&target, &backup)?;
    }
    if let Err(error) = fs::rename(&source, &target) {
        if backup.try_exists()?
            && let Err(restore) = fs::rename(&backup, &target)
        {
            let _ = staging.keep();
            anyhow::bail!(
                "Could not restore the previous plugin at {}. {restore}",
                backup.display()
            );
        }
        return Err(error.into());
    }
    Ok(true)
}
