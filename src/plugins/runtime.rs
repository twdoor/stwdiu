use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use chrono::Local;
use mlua::{HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value, VmState};

use crate::{
    templates,
    vault::{Kind, Vault, portable_path, visible_path, word_count},
};

use super::{
    Permission, SettingValue,
    ui::{UiNode, UiTone, register_ui_module},
};

const LUA_MEMORY_LIMIT: usize = 16 * 1024 * 1024;
const LUA_INSTRUCTION_BUDGET: usize = 500_000;
const LUA_INSTRUCTION_STEP: u32 = 10_000;
const LUA_TIME_BUDGET: Duration = Duration::from_millis(300);

#[derive(Clone, Debug)]
pub(crate) struct DocumentSnapshot {
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) kind: Kind,
    pub(crate) text: String,
    pub(crate) words: usize,
    pub(crate) selection: Option<String>,
    pub(crate) selection_range: Option<(usize, usize)>,
    pub(crate) cursor: Option<usize>,
    pub(crate) template_id: Option<String>,
    pub(crate) tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PluginDiagnostic {
    pub(crate) line: Option<usize>,
    pub(crate) severity: UiTone,
    pub(crate) message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PluginEffect {
    Notify(String),
    InsertText(String),
    ReplaceSelection(String),
    SetDocumentText(String),
    CreateDocument {
        path: String,
        content: String,
        open: bool,
    },
    WriteDocument {
        path: String,
        content: String,
    },
    OpenDocument {
        path: String,
        beside: bool,
    },
    OpenView {
        plugin_id: String,
        view_id: String,
    },
    Diagnostics(Vec<PluginDiagnostic>),
}

pub(crate) struct CallInput<'a> {
    pub(crate) vault: Option<&'a Vault>,
    pub(crate) document: Option<&'a DocumentSnapshot>,
    pub(crate) settings: &'a BTreeMap<String, SettingValue>,
    pub(crate) state: &'a RefCell<BTreeMap<String, serde_json::Value>>,
}

pub(crate) struct CallOutput<T> {
    pub(crate) value: T,
    pub(crate) effects: Vec<PluginEffect>,
    pub(crate) state_changed: bool,
}

pub(crate) struct PluginRuntime {
    plugin_id: String,
    plugin_name: String,
    plugin_version: Option<String>,
    permissions: Vec<Permission>,
    lua: Lua,
}

impl PluginRuntime {
    pub(crate) fn load(
        plugin_id: String,
        plugin_name: String,
        plugin_version: Option<String>,
        permissions: Vec<Permission>,
        source: &str,
        chunk_name: &str,
    ) -> Result<Self> {
        let libs = StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH;
        let lua = Lua::new_with(libs, LuaOptions::default())
            .map_err(|err| anyhow!("Create Lua sandbox: {err}"))?;
        let _ = lua.set_memory_limit(LUA_MEMORY_LIMIT);

        // Strip file-loading globals even though `io`/`package` are excluded.
        let globals = lua.globals();
        for forbidden in ["dofile", "loadfile", "load", "require", "collectgarbage"] {
            let _ = globals.set(forbidden, Value::Nil);
        }

        let stwdiu = lua
            .create_table()
            .map_err(|err| anyhow!("Create stwdiu namespace: {err}"))?;
        let meta = lua.create_table().map_err(|err| anyhow!("{err}"))?;
        meta.set("id", plugin_id.as_str())
            .map_err(|err| anyhow!("{err}"))?;
        meta.set("name", plugin_name.as_str())
            .map_err(|err| anyhow!("{err}"))?;
        if let Some(ver) = &plugin_version {
            meta.set("version", ver.as_str())
                .map_err(|err| anyhow!("{err}"))?;
        }
        stwdiu.set("plugin", meta).map_err(|err| anyhow!("{err}"))?;
        stwdiu
            .set("ui", register_ui_module(&lua).map_err(|err| anyhow!("{err}"))?)
            .map_err(|err| anyhow!("{err}"))?;
        stwdiu
            .set("text", register_text_module(&lua).map_err(|err| anyhow!("{err}"))?)
            .map_err(|err| anyhow!("{err}"))?;
        stwdiu
            .set("time", register_time_module(&lua).map_err(|err| anyhow!("{err}"))?)
            .map_err(|err| anyhow!("{err}"))?;
        stwdiu
            .set("json", register_json_module(&lua).map_err(|err| anyhow!("{err}"))?)
            .map_err(|err| anyhow!("{err}"))?;
        globals
            .set("stwdiu", stwdiu)
            .map_err(|err| anyhow!("{err}"))?;

        let runtime = Self {
            plugin_id,
            plugin_name,
            plugin_version,
            permissions,
            lua,
        };

        runtime.with_guard(|| {
            runtime
                .lua
                .load(source)
                .set_name(chunk_name)
                .exec()
                .map_err(|err| anyhow!("{err}"))
        })
        .with_context(|| format!("Load script {chunk_name}"))?;

        Ok(runtime)
    }

    fn has_permission(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    fn with_guard<R>(&self, f: impl FnOnce() -> Result<R>) -> Result<R> {
        let steps = Arc::new(AtomicUsize::new(0));
        let started = Instant::now();
        let steps_hook = steps.clone();
        self.lua
            .set_hook(
                HookTriggers::new().every_nth_instruction(LUA_INSTRUCTION_STEP),
                move |_, _| {
                    let total = steps_hook
                        .fetch_add(LUA_INSTRUCTION_STEP as usize, Ordering::Relaxed)
                        + LUA_INSTRUCTION_STEP as usize;
                    if total > LUA_INSTRUCTION_BUDGET {
                        return Err(mlua::Error::RuntimeError(
                            "Plugin script exceeded instruction budget".into(),
                        ));
                    }
                    if started.elapsed() > LUA_TIME_BUDGET {
                        return Err(mlua::Error::RuntimeError(
                            "Plugin script exceeded execution time limit".into(),
                        ));
                    }
                    Ok(VmState::Continue)
                },
            )
            .map_err(|err| anyhow!("Install Lua execution guard: {err}"))?;
        let result = f();
        self.lua.remove_hook();
        result
    }

    fn invoke<R>(
        &self,
        handler: &str,
        input: &CallInput<'_>,
        call: impl FnOnce(&Lua, mlua::Function) -> Result<R>,
    ) -> Result<CallOutput<R>> {
        let effects = RefCell::new(Vec::<PluginEffect>::new());
        let state_dirty = Cell::new(false);
        let plugin_id = self.plugin_id.clone();
        let can_read_vault = self.has_permission(Permission::VaultRead);
        let can_write_vault = self.has_permission(Permission::VaultWrite);
        let can_write_editor = self.has_permission(Permission::EditorWrite);

        let value = self.with_guard(|| {
            self.lua.scope(|scope| {
                let stwdiu: Table = self
                    .lua
                    .globals()
                    .get("stwdiu")
                    .map_err(|err| mlua::Error::external(err))?;

                // Settings API
                let settings_tbl = self.lua.create_table()?;
                let settings_ref = input.settings;
                settings_tbl.set(
                    "get",
                    scope.create_function(move |lua, key: String| match settings_ref.get(&key) {
                        Some(SettingValue::String(s)) => Ok(Value::String(lua.create_string(s)?)),
                        Some(SettingValue::Number(n)) => Ok(Value::Number(*n)),
                        Some(SettingValue::Bool(b)) => Ok(Value::Boolean(*b)),
                        None => Ok(Value::Nil),
                    })?,
                )?;
                settings_tbl.set(
                    "all",
                    scope.create_function(move |lua, ()| {
                        let out = lua.create_table()?;
                        for (k, v) in settings_ref {
                            match v {
                                SettingValue::String(s) => out.set(k.as_str(), s.as_str())?,
                                SettingValue::Number(n) => out.set(k.as_str(), *n)?,
                                SettingValue::Bool(b) => out.set(k.as_str(), *b)?,
                            }
                        }
                        Ok(out)
                    })?,
                )?;
                stwdiu.set("settings", settings_tbl)?;

                // Persistent/in-memory state API
                let state_tbl = self.lua.create_table()?;
                let state_ref = input.state;
                state_tbl.set(
                    "get",
                    scope.create_function(move |lua, (key, default): (String, Option<Value>)| {
                        let guard = state_ref.borrow();
                        if let Some(val) = guard.get(&key) {
                            lua.to_value(val)
                        } else {
                            Ok(default.unwrap_or(Value::Nil))
                        }
                    })?,
                )?;
                let state_dirty_ref = &state_dirty;
                state_tbl.set(
                    "set",
                    scope.create_function(move |lua, (key, value): (String, Value)| {
                        let mut guard = state_ref.borrow_mut();
                        if value.is_nil() {
                            guard.remove(&key);
                        } else {
                            let json: serde_json::Value = lua.from_value(value)?;
                            guard.insert(key, json);
                        }
                        state_dirty_ref.set(true);
                        Ok(())
                    })?,
                )?;
                state_tbl.set(
                    "all",
                    scope.create_function(move |lua, ()| {
                        let guard = state_ref.borrow();
                        lua.to_value(&*guard)
                    })?,
                )?;
                stwdiu.set("state", state_tbl)?;

                // Active Document Snapshot
                if let Some(doc) = input.document {
                    let doc_tbl = self.lua.create_table()?;
                    doc_tbl.set("path", doc.path.as_str())?;
                    doc_tbl.set("title", doc.title.as_str())?;
                    doc_tbl.set("kind", kind_str(doc.kind))?;
                    doc_tbl.set("text", doc.text.as_str())?;
                    doc_tbl.set("words", doc.words)?;
                    if let Some(sel) = &doc.selection {
                        doc_tbl.set("selection", sel.as_str())?;
                    }
                    if let Some((start, end)) = doc.selection_range {
                        let range = self.lua.create_table()?;
                        range.set("start", start)?;
                        range.set("finish", end)?;
                        doc_tbl.set("selection_range", range)?;
                    }
                    if let Some(cursor) = doc.cursor {
                        doc_tbl.set("cursor", cursor)?;
                    }
                    if let Some(tid) = &doc.template_id {
                        doc_tbl.set("template_id", tid.as_str())?;
                    }
                    let tags = self.lua.create_table()?;
                    for (idx, tag) in doc.tags.iter().enumerate() {
                        tags.set(idx + 1, tag.as_str())?;
                    }
                    doc_tbl.set("tags", tags)?;
                    let headings = self.lua.create_table()?;
                    for (idx, (level, title, line)) in extract_headings(&doc.text).into_iter().enumerate() {
                        let h = self.lua.create_table()?;
                        h.set("level", level)?;
                        h.set("text", title)?;
                        h.set("line", line)?;
                        headings.set(idx + 1, h)?;
                    }
                    doc_tbl.set("headings", headings)?;
                    stwdiu.set("document", doc_tbl)?;
                } else {
                    stwdiu.set("document", Value::Nil)?;
                }

                // Vault API
                let vault_tbl = self.lua.create_table()?;
                let vault_ref = input.vault;
                let effects_ref = &effects;

                vault_tbl.set(
                    "name",
                    scope.create_function(move |_, ()| {
                        Ok(vault_ref.map(|v| {
                            v.root
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| v.root.display().to_string())
                        }))
                    })?,
                )?;

                vault_tbl.set(
                    "list",
                    scope.create_function(move |lua, filter: Option<Table>| {
                        if !can_read_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.read' is required to list vault documents".into(),
                            ));
                        }
                        let Some(vault) = vault_ref else {
                            return lua.create_table();
                        };
                        let kind_filter: Option<String> = filter
                            .as_ref()
                            .and_then(|t| t.get::<Option<String>>("kind").ok().flatten())
                            .map(|s| s.to_ascii_lowercase());
                        let template_filter: Option<String> = filter
                            .as_ref()
                            .and_then(|t| t.get::<Option<String>>("template").ok().flatten());
                        let folder_filter: Option<String> = filter
                            .as_ref()
                            .and_then(|t| t.get::<Option<String>>("folder").ok().flatten());
                        let tag_filter: Option<String> = filter
                            .as_ref()
                            .and_then(|t| t.get::<Option<String>>("tag").ok().flatten())
                            .map(|s| s.to_ascii_lowercase());

                        let out = lua.create_table()?;
                        let mut index = 1usize;
                        for (path, entry) in &vault.entries {
                            if vault.exported_copies.contains(path) {
                                continue;
                            }
                            let kind_name = kind_str(entry.kind);
                            if let Some(k) = &kind_filter
                                && k != kind_name
                            {
                                continue;
                            }
                            let path_str = portable_path(path);
                            if let Some(folder) = &folder_filter
                                && !path_str.starts_with(folder.as_str())
                            {
                                continue;
                            }
                            let tpl_id = templates::binding(&entry.text).map(|(id, _)| id);
                            if let Some(tf) = &template_filter
                                && tpl_id != Some(tf.as_str())
                            {
                                continue;
                            }
                            let tags = vault.tags(path);
                            if let Some(tag) = &tag_filter
                                && !tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
                            {
                                continue;
                            }
                            let item = lua.create_table()?;
                            item.set("path", path_str.as_ref())?;
                            item.set("title", entry.title.as_str())?;
                            item.set("kind", kind_name)?;
                            item.set("words", entry.draft_words)?;
                            if let Some(id) = tpl_id {
                                item.set("template_id", id)?;
                            }
                            let tag_tbl = lua.create_table()?;
                            for (ti, tag) in tags.iter().enumerate() {
                                tag_tbl.set(ti + 1, tag.as_str())?;
                            }
                            item.set("tags", tag_tbl)?;
                            out.set(index, item)?;
                            index += 1;
                        }
                        Ok(out)
                    })?,
                )?;

                let from = input.document.map(|doc| Path::new(&doc.path));
                vault_tbl.set(
                    "wikilink",
                    scope.create_function(move |_, path: String| {
                        if !can_read_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.read' is required to link vault documents".into(),
                            ));
                        }
                        let (Some(vault), Some(from)) = (vault_ref, from) else {
                            return Ok(None);
                        };
                        Ok(vault.wikilink(from, Path::new(&path)).ok())
                    })?,
                )?;

                vault_tbl.set(
                    "read",
                    scope.create_function(move |lua, path: String| {
                        if !can_read_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.read' is required to read vault documents".into(),
                            ));
                        }
                        let Some(vault) = vault_ref else {
                            return Ok(Value::Nil);
                        };
                        let key = Path::new(&path);
                        let Some(entry) = vault.entries.get(key) else {
                            return Ok(Value::Nil);
                        };
                        let doc = lua.create_table()?;
                        doc.set("path", portable_path(key).as_ref())?;
                        doc.set("title", entry.title.as_str())?;
                        doc.set("kind", kind_str(entry.kind))?;
                        doc.set("text", entry.text.as_str())?;
                        doc.set("words", entry.draft_words)?;
                        if let Some((id, _)) = templates::binding(&entry.text) {
                            doc.set("template_id", id)?;
                        }
                        let tags = lua.create_table()?;
                        for (i, t) in vault.tags(key).iter().enumerate() {
                            tags.set(i + 1, t.as_str())?;
                        }
                        doc.set("tags", tags)?;
                        Ok(Value::Table(doc))
                    })?,
                )?;

                vault_tbl.set(
                    "search",
                    scope.create_function(move |lua, (query, limit): (String, Option<usize>)| {
                        if !can_read_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.read' is required to search the vault".into(),
                            ));
                        }
                        let out = lua.create_table()?;
                        let Some(vault) = vault_ref else {
                            return Ok(out);
                        };
                        let needle = query.trim().to_ascii_lowercase();
                        if needle.is_empty() {
                            return Ok(out);
                        }
                        let max_hits = limit.unwrap_or(100).min(500);
                        let mut index = 1usize;
                        for (path, entry) in &vault.entries {
                            if vault.exported_copies.contains(path) {
                                continue;
                            }
                            let path_str = portable_path(path);
                            for (line_idx, line) in entry.text.lines().enumerate() {
                                if line.to_ascii_lowercase().contains(&needle) {
                                    let hit = lua.create_table()?;
                                    hit.set("path", path_str.as_ref())?;
                                    hit.set("title", entry.title.as_str())?;
                                    hit.set("line", line_idx + 1)?;
                                    hit.set("text", line.trim())?;
                                    out.set(index, hit)?;
                                    index += 1;
                                    if index > max_hits {
                                        return Ok(out);
                                    }
                                }
                            }
                        }
                        Ok(out)
                    })?,
                )?;

                vault_tbl.set(
                    "links",
                    scope.create_function(move |lua, path: String| {
                        if !can_read_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.read' is required to inspect links".into(),
                            ));
                        }
                        let out = lua.create_table()?;
                        let outgoing = lua.create_table()?;
                        let incoming = lua.create_table()?;
                        if let Some(vault) = vault_ref {
                            let target = Path::new(&path);
                            if vault.entries.contains_key(target) {
                                for (i, p) in vault.relations(target, 2).iter().enumerate() {
                                    outgoing.set(i + 1, portable_path(p).as_ref())?;
                                }
                                for (i, p) in vault.backlinks(target).iter().enumerate() {
                                    incoming.set(i + 1, portable_path(p).as_ref())?;
                                }
                            }
                        }
                        out.set("outgoing", outgoing)?;
                        out.set("incoming", incoming)?;
                        Ok(out)
                    })?,
                )?;

                vault_tbl.set(
                    "chapters",
                    scope.create_function(move |lua, path: String| {
                        if !can_read_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.read' is required to inspect chapters".into(),
                            ));
                        }
                        let out = lua.create_table()?;
                        let Some(vault) = vault_ref else {
                            return Ok(out);
                        };
                        let target = Path::new(&path);
                        if !vault.entries.contains_key(target) {
                            return Ok(out);
                        }
                        for (i, ch) in vault.chapters(target).into_iter().enumerate() {
                            let row = lua.create_table()?;
                            row.set("title", ch.title.as_str())?;
                            if let Some(ch_path) = &ch.path {
                                row.set("path", portable_path(ch_path).as_ref())?;
                                let words = vault
                                    .entries
                                    .get(ch_path)
                                    .map_or(0, |e| e.draft_words);
                                row.set("words", words)?;
                            } else {
                                row.set("words", 0usize)?;
                            }
                            out.set(i + 1, row)?;
                        }
                        Ok(out)
                    })?,
                )?;

                vault_tbl.set(
                    "stats",
                    scope.create_function(move |lua, ()| {
                        if !can_read_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.read' is required to read vault stats".into(),
                            ));
                        }
                        let stats = lua.create_table()?;
                        let mut total_words = 0usize;
                        let mut plain_words = 0usize;
                        let mut doc_count = 0usize;
                        let mut texts = 0usize;
                        let mut manuscripts = 0usize;
                        let mut outlines = 0usize;
                        let mut wikis = 0usize;
                        if let Some(vault) = vault_ref {
                            for (path, entry) in &vault.entries {
                                if vault.exported_copies.contains(path) {
                                    continue;
                                }
                                doc_count += 1;
                                total_words += entry.draft_words;
                                if templates::binding(&entry.text).is_none() {
                                    plain_words += entry.draft_words;
                                }
                                match entry.kind {
                                    Kind::Text => texts += 1,
                                    Kind::Manuscript => manuscripts += 1,
                                    Kind::Outline => outlines += 1,
                                    Kind::Wiki => wikis += 1,
                                }
                            }
                        }
                        stats.set("total_words", total_words)?;
                        stats.set("plain_words", plain_words)?;
                        stats.set("documents", doc_count)?;
                        stats.set("texts", texts)?;
                        stats.set("manuscripts", manuscripts)?;
                        stats.set("outlines", outlines)?;
                        stats.set("wikis", wikis)?;
                        Ok(stats)
                    })?,
                )?;

                vault_tbl.set(
                    "create",
                    scope.create_function(
                        move |_, (path, content, open): (String, String, Option<bool>)| {
                            if !can_write_vault {
                                return Err(mlua::Error::RuntimeError(
                                    "Permission 'vault.write' is required to create documents"
                                        .into(),
                                ));
                            }
                            validate_plugin_vault_path(&path)?;
                            effects_ref.borrow_mut().push(PluginEffect::CreateDocument {
                                path,
                                content,
                                open: open.unwrap_or(false),
                            });
                            Ok(())
                        },
                    )?,
                )?;

                vault_tbl.set(
                    "write",
                    scope.create_function(move |_, (path, content): (String, String)| {
                        if !can_write_vault {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'vault.write' is required to write documents".into(),
                            ));
                        }
                        validate_plugin_vault_path(&path)?;
                        effects_ref
                            .borrow_mut()
                            .push(PluginEffect::WriteDocument { path, content });
                        Ok(())
                    })?,
                )?;

                stwdiu.set("vault", vault_tbl)?;

                // Editor API
                let editor_tbl = self.lua.create_table()?;
                editor_tbl.set(
                    "insert",
                    scope.create_function(move |_, text: String| {
                        if !can_write_editor {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'editor.write' is required to edit text".into(),
                            ));
                        }
                        effects_ref.borrow_mut().push(PluginEffect::InsertText(text));
                        Ok(())
                    })?,
                )?;
                editor_tbl.set(
                    "replace_selection",
                    scope.create_function(move |_, text: String| {
                        if !can_write_editor {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'editor.write' is required to replace selection".into(),
                            ));
                        }
                        effects_ref
                            .borrow_mut()
                            .push(PluginEffect::ReplaceSelection(text));
                        Ok(())
                    })?,
                )?;
                editor_tbl.set(
                    "set_text",
                    scope.create_function(move |_, text: String| {
                        if !can_write_editor {
                            return Err(mlua::Error::RuntimeError(
                                "Permission 'editor.write' is required to replace document text"
                                    .into(),
                            ));
                        }
                        effects_ref
                            .borrow_mut()
                            .push(PluginEffect::SetDocumentText(text));
                        Ok(())
                    })?,
                )?;
                stwdiu.set("editor", editor_tbl)?;

                // App API
                let app_tbl = self.lua.create_table()?;
                let pid_for_view = plugin_id.clone();
                app_tbl.set(
                    "notify",
                    scope.create_function(move |_, message: String| {
                        effects_ref.borrow_mut().push(PluginEffect::Notify(message));
                        Ok(())
                    })?,
                )?;
                app_tbl.set(
                    "open",
                    scope.create_function(move |_, (path, beside): (String, Option<bool>)| {
                        effects_ref.borrow_mut().push(PluginEffect::OpenDocument {
                            path,
                            beside: beside.unwrap_or(false),
                        });
                        Ok(())
                    })?,
                )?;
                app_tbl.set(
                    "open_view",
                    scope.create_function(move |_, view_id: String| {
                        let (pid, vid) = match view_id.split_once(':') {
                            Some((p, v)) => (p.to_owned(), v.to_owned()),
                            None => (pid_for_view.clone(), view_id),
                        };
                        effects_ref.borrow_mut().push(PluginEffect::OpenView {
                            plugin_id: pid,
                            view_id: vid,
                        });
                        Ok(())
                    })?,
                )?;
                app_tbl.set(
                    "set_diagnostics",
                    scope.create_function(move |_, list: Table| {
                        let mut diags = Vec::new();
                        for entry in list.sequence_values::<Table>() {
                            let row = entry?;
                            let line = row.get::<Option<usize>>("line").ok().flatten();
                            let severity = row
                                .get::<Option<String>>("severity")
                                .ok()
                                .flatten()
                                .map(|s| UiTone::parse(&s))
                                .unwrap_or(UiTone::Warning);
                            let message = row.get::<String>("message").unwrap_or_default();
                            if !message.is_empty() {
                                diags.push(PluginDiagnostic {
                                    line,
                                    severity,
                                    message,
                                });
                            }
                        }
                        effects_ref
                            .borrow_mut()
                            .push(PluginEffect::Diagnostics(diags));
                        Ok(())
                    })?,
                )?;
                stwdiu.set("app", app_tbl)?;

                let func = resolve_handler(&self.lua, handler)
                    .map_err(|err| mlua::Error::RuntimeError(format!("{err:#}")))?;

                let result = call(&self.lua, func)
                    .map_err(|err| mlua::Error::RuntimeError(format!("{err:#}")));

                // Detach scoped tables before scope exits.
                let _ = stwdiu.set("settings", Value::Nil);
                let _ = stwdiu.set("state", Value::Nil);
                let _ = stwdiu.set("document", Value::Nil);
                let _ = stwdiu.set("vault", Value::Nil);
                let _ = stwdiu.set("editor", Value::Nil);
                let _ = stwdiu.set("app", Value::Nil);

                result
            })
            .map_err(|err| anyhow!("{err}"))
        })?;

        Ok(CallOutput {
            value,
            effects: effects.into_inner(),
            state_changed: state_dirty.get(),
        })
    }

    pub(crate) fn exec_command(
        &self,
        handler: &str,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<Option<String>>> {
        self.invoke(handler, input, |_, func| {
            let val: Value = func.call(()).map_err(|err| anyhow!("{err}"))?;
            match val {
                Value::String(s) => Ok(Some(s.to_str().map_err(|e| anyhow!("{e}"))?.to_owned())),
                _ => Ok(None),
            }
        })
    }

    pub(crate) fn render_view(
        &self,
        handler: &str,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<UiNode>> {
        self.invoke(handler, input, |_, func| {
            let val: Value = func.call(()).map_err(|err| anyhow!("{err}"))?;
            UiNode::from_lua_value(val)
        })
    }

    pub(crate) fn handle_view_action(
        &self,
        action: &str,
        payload: Option<&str>,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<()>> {
        self.invoke("on_action", input, |lua, func| {
            let arg = match payload {
                Some(p) => Value::String(lua.create_string(p).map_err(|e| anyhow!("{e}"))?),
                None => Value::Nil,
            };
            let _: Value = func
                .call((action, arg))
                .map_err(|err| anyhow!("{err}"))?;
            Ok(())
        })
    }

    pub(crate) fn render_block(
        &self,
        handler: &str,
        source: &str,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<UiNode>> {
        self.invoke(handler, input, |_, func| {
            let val: Value = func.call(source).map_err(|err| anyhow!("{err}"))?;
            UiNode::from_lua_value(val)
        })
    }

    pub(crate) fn run_hook(
        &self,
        handler: &str,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<()>> {
        self.invoke(handler, input, |_, func| {
            let _: Value = func.call(()).map_err(|err| anyhow!("{err}"))?;
            Ok(())
        })
    }

    #[allow(dead_code)]
    pub(crate) fn metadata(&self) -> (&str, &str, Option<&str>) {
        (&self.plugin_id, &self.plugin_name, self.plugin_version.as_deref())
    }
}

fn resolve_handler(lua: &Lua, path: &str) -> Result<mlua::Function> {
    let mut current: Value = Value::Table(lua.globals());
    for part in path.split('.') {
        let Value::Table(tbl) = current else {
            bail!("Handler '{path}' is not a function");
        };
        current = tbl
            .get::<Value>(part)
            .map_err(|err| anyhow!("Resolve handler '{path}': {err}"))?;
    }
    match current {
        Value::Function(func) => Ok(func),
        _ => bail!("Lua handler '{path}' not found or not a function"),
    }
}

fn validate_plugin_vault_path(path: &str) -> mlua::Result<()> {
    visible_path(path).map_err(|err| mlua::Error::RuntimeError(format!("Invalid vault path '{path}': {err}")))?;
    if !path.ends_with(".md") {
        return Err(mlua::Error::RuntimeError(format!(
            "Plugins may only create or edit .md files (got '{path}')"
        )));
    }
    Ok(())
}

fn kind_str(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "text",
        Kind::Manuscript => "manuscript",
        Kind::Outline => "outline",
        Kind::Wiki => "wiki",
    }
}

fn extract_headings(text: &str) -> Vec<(u8, String, usize)> {
    let mut headings = Vec::new();
    let mut in_fence = false;
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            headings.push((hashes as u8, trimmed[hashes + 1..].trim().to_owned(), idx + 1));
        }
    }
    headings
}

fn register_text_module(lua: &Lua) -> mlua::Result<Table> {
    let text = lua.create_table()?;

    text.set(
        "word_count",
        lua.create_function(|_, s: String| Ok(word_count(Path::new("doc.md"), "", &s)))?,
    )?;

    text.set(
        "sentence_count",
        lua.create_function(|_, s: String| {
            let count = s
                .split(['.', '!', '?'])
                .filter(|part| part.split_whitespace().next().is_some())
                .count();
            Ok(count)
        })?,
    )?;

    text.set(
        "reading_minutes",
        lua.create_function(|_, (s, wpm): (String, Option<f64>)| {
            let words = word_count(Path::new("doc.md"), "", &s) as f64;
            let rate = wpm.unwrap_or(230.0).max(50.0);
            Ok(((words / rate) * 10.0).round() / 10.0)
        })?,
    )?;

    text.set(
        "word_frequencies",
        lua.create_function(
            |lua, (s, min_len, limit): (String, Option<usize>, Option<usize>)| {
                let min_len = min_len.unwrap_or(4);
                let limit = limit.unwrap_or(12).min(100);
                let mut counts: HashMap<String, usize> = HashMap::new();
                for raw in s.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’') {
                    let word = raw
                        .trim_matches(|c: char| c == '\'' || c == '’')
                        .to_lowercase();
                    if word.chars().count() >= min_len {
                        *counts.entry(word).or_insert(0) += 1;
                    }
                }
                let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
                pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let out = lua.create_table()?;
                for (i, (word, count)) in pairs.into_iter().take(limit).enumerate() {
                    let row = lua.create_table()?;
                    row.set("word", word)?;
                    row.set("count", count)?;
                    out.set(i + 1, row)?;
                }
                Ok(out)
            },
        )?,
    )?;

    text.set(
        "slugify",
        lua.create_function(|_, s: String| {
            let mut out = String::new();
            let mut dash = false;
            for ch in s.chars() {
                if ch.is_alphanumeric() {
                    for lower in ch.to_lowercase() {
                        out.push(lower);
                    }
                    dash = false;
                } else if !dash && !out.is_empty() {
                    out.push('-');
                    dash = true;
                }
            }
            Ok(out.trim_end_matches('-').to_owned())
        })?,
    )?;

    text.set(
        "trim",
        lua.create_function(|_, s: String| Ok(s.trim().to_owned()))?,
    )?;

    text.set(
        "split_lines",
        lua.create_function(|lua, s: String| {
            let out = lua.create_table()?;
            for (i, line) in s.lines().enumerate() {
                out.set(i + 1, line)?;
            }
            Ok(out)
        })?,
    )?;

    Ok(text)
}

fn register_time_module(lua: &Lua) -> mlua::Result<Table> {
    let time = lua.create_table()?;
    time.set(
        "date",
        lua.create_function(|_, ()| Ok(Local::now().format("%Y-%m-%d").to_string()))?,
    )?;
    time.set(
        "time",
        lua.create_function(|_, ()| Ok(Local::now().format("%H:%M").to_string()))?,
    )?;
    time.set(
        "datetime",
        lua.create_function(|_, ()| Ok(Local::now().format("%Y-%m-%d %H:%M").to_string()))?,
    )?;
    time.set(
        "timestamp",
        lua.create_function(|_, ()| Ok(Local::now().timestamp()))?,
    )?;
    Ok(time)
}

fn register_json_module(lua: &Lua) -> mlua::Result<Table> {
    let json = lua.create_table()?;
    json.set(
        "encode",
        lua.create_function(|lua, val: Value| {
            let v: serde_json::Value = lua.from_value(val)?;
            serde_json::to_string(&v).map_err(|e| mlua::Error::RuntimeError(e.to_string()))
        })?,
    )?;
    json.set(
        "decode",
        lua.create_function(|lua, raw: String| {
            let v: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|e| mlua::Error::RuntimeError(e.to_string()))?;
            lua.to_value(&v)
        })?,
    )?;
    Ok(json)
}
