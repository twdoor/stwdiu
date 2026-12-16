use super::*;

/// Import only the declarative files the desktop loader understands. The
/// selected folder remains untouched, even when replacing a local copy.
pub(crate) fn import_template(provider: &dyn VaultProvider, config: &Path) -> Result<bool> {
    let Some(tree) = provider.pick_template_folder()? else {
        return Ok(false);
    };
    let staging = tempfile::tempdir_in(config)?;
    let source = staging.path().join("plugins/template");
    fs::create_dir_all(&source)?;
    for name in ["plugin.toml", "starter.md", "style.toml"] {
        let contents = provider.optional(&tree, Path::new(name))?;
        if let Some(text) = contents {
            fs::write(source.join(name), text)?;
        }
    }
    let (registry, errors) = templates::TemplateRegistry::load(staging.path());
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    let (_, template) = registry
        .local()
        .next()
        .context("No template in the selected folder")?;
    let installed = config.join("plugins");
    fs::create_dir_all(&installed)?;
    let target = installed.join(template.id.as_ref());
    let backup = staging.path().join("previous");
    if target.try_exists()? {
        // Never replace a manually installed folder containing extra files.
        for item in fs::read_dir(&target)? {
            let item = item?;
            ensure!(
                item.file_type()?.is_file()
                    && matches!(
                        item.file_name().to_str(),
                        Some("plugin.toml" | "starter.md" | "style.toml")
                    ),
                "That template folder contains additional files"
            );
        }
        fs::rename(&target, &backup)?;
    }
    if let Err(error) = fs::rename(&source, &target) {
        if backup.try_exists()?
            && let Err(restore) = fs::rename(&backup, &target)
        {
            let _ = staging.keep();
            anyhow::bail!(
                "Could not restore the previous template at {}. {restore}",
                backup.display()
            );
        }
        return Err(error.into());
    }
    Ok(true)
}
