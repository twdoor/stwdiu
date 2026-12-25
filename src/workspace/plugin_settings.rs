use contwr::icons::resolve_icon;
use contwr::theme::corner_radius;
use contwr::controls::IconButton;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::panel_message;
use contwr::layout::row;
use contwr::layout::small_label;
use std::collections::BTreeMap;

use contwr::controls::{Button, ButtonVariant, InputEvent, Scrollbar, Switch, TextInput};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    Axis, ClickEvent, Context, Div, Entity, FontWeight, ListAlignment, ListOffset, ListState, Role,
    Subscription, Window, div, list, prelude::*, px,
};

use super::{
    Workspace,
    context_menu::Action,
    settings::Tab,
};
use crate::{
    config,
    plugins::{
        Plugin, PluginSource, SettingKind, SettingValue, ViewPlacement,
        catalog::{self, CatalogPlugin},
    },
};

const ROW_HEIGHT: f32 = 56.;
const VISIBLE_ROWS: usize = 8;
const MAX_HEIGHT: f32 = ROW_HEIGHT * VISIBLE_ROWS as f32;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Installed,
    Updates,
}

pub(super) struct Browser {
    filter: Filter,
    list: ListState,
    expanded: Option<String>,
    inputs: BTreeMap<String, Entity<TextInput>>,
    input_subs: Vec<Subscription>,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            filter: Filter::All,
            list: ListState::new(0, ListAlignment::Top, px(MAX_HEIGHT)),
            expanded: None,
            inputs: BTreeMap::new(),
            input_subs: Vec::new(),
        }
    }
}

impl Browser {
    pub(super) fn collapse(&mut self) {
        if self.expanded.take().is_some() {
            self.inputs.clear();
            self.input_subs.clear();
            self.list.remeasure();
        }
    }

    pub(super) fn reset_results(&mut self) {
        self.collapse();
        self.list.reset(0);
    }
}

// Only carry indices into the lazy list. Catalog entries include a potentially
// large file manifest, and installed plugins own their Lua runtimes.
#[derive(Default, Clone, Copy)]
struct Item {
    local: Option<usize>,
    official: Option<usize>,
}

struct Info<'a> {
    local: Option<&'a Plugin>,
    official: Option<&'a CatalogPlugin>,
    id: &'a str,
    name: &'a str,
    description: &'a str,
    author: Option<&'a str>,
    icon: Option<&'a str>,
    update: bool,
}

impl Item {
    fn info(self, view: &Workspace) -> Info<'_> {
        let local = self.local.map(|i| &view.plugins.plugins[i]);
        let official = self
            .official
            .map(|i| &view.plugin_catalog.as_ref().unwrap().plugins[i]);
        let (id, name, description, author, icon) = if let Some(p) = local {
            (
                &p.id,
                &p.name,
                &p.description,
                p.author.as_deref(),
                p.icon.as_deref(),
            )
        } else {
            let p = official.unwrap();
            (
                &p.id,
                &p.name,
                &p.description,
                p.author.as_deref(),
                p.icon.as_deref(),
            )
        };
        let update = local.zip(official).is_some_and(|(installed, entry)| {
            installed.source == PluginSource::Global
                && catalog::has_update(
                    installed.plugin_version.as_deref(),
                    entry.plugin_version.as_deref(),
                )
        });
        Info {
            local,
            official,
            id,
            name,
            description,
            author,
            icon,
            update,
        }
    }
}

#[derive(Default)]
struct Results {
    items: Vec<Item>,
    total: usize,
    installed: usize,
    updates: usize,
}

impl Workspace {
    fn plugin_results(&self, query: &str) -> Results {
        let mut merged = BTreeMap::<&str, Item>::new();
        for (index, plugin) in self.plugins.plugins.iter().enumerate() {
            merged.entry(&plugin.id).or_default().local = Some(index);
        }
        if self.official_plugins_enabled
            && let Some(catalog) = &self.plugin_catalog
        {
            for (index, entry) in catalog.plugins.iter().enumerate() {
                merged.entry(&entry.id).or_default().official = Some(index);
            }
        }

        let query = query.trim().to_lowercase();
        let mut results = Results::default();
        for item in merged.into_values() {
            let p = item.info(self);
            if !query.is_empty() {
                let text = [p.name, p.id, p.description, p.author.unwrap_or_default()]
                    .join(" ")
                    .to_lowercase();
                if !query.split_whitespace().all(|word| text.contains(word)) {
                    continue;
                }
            }
            results.total += 1;
            results.installed += usize::from(p.local.is_some());
            results.updates += usize::from(p.update);
            let show = match self.plugin_browser.filter {
                Filter::All => true,
                Filter::Installed => p.local.is_some(),
                Filter::Updates => p.update,
            };
            if show {
                results.items.push(item);
            }
        }
        results
            .items
            .sort_by_cached_key(|item| item.info(self).name.to_lowercase());
        results
    }

    pub(super) fn plugins_settings(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let query = self.form_input.read(cx).text();
        let results = self.plugin_results(query);
        let mut body = column()
            .debug_selector(|| "settings-body".into())
            .min_w_0()
            .min_h_0()
            .w_full()
            .gap_1()
            .when(self.touch_ui(), |panel| panel.flex_1())
            .child(self.plugin_toolbar(&results, cx).flex_none());

        if self.vault.is_some() && !self.touch_ui() {
            let needle = query.trim().to_lowercase();
            let modules: Vec<_> = crate::vault::VaultModule::ALL
                .into_iter()
                .filter(|m| {
                    needle.is_empty()
                        || m.label().to_lowercase().contains(&needle)
                        || m.description().to_lowercase().contains(&needle)
                        || m.id().contains(&needle)
                })
                .collect();
            if !modules.is_empty() {
                body = body.child(
                    column()
                        .debug_selector(|| "builtin-modules-section".into())
                        .w_full()
                        .gap_1p5()
                        .py_2()
                        .border_b_1()
                        .border_color(colors.border)
                        .child(small_label("Built-in modules", colors.fg_muted))
                        .children(modules.into_iter().map(|module| {
                            let enabled = self.module_enabled(module);
                            let glyph = match module {
                                crate::vault::VaultModule::Moodboards => IconName::LayoutGrid,
                                crate::vault::VaultModule::Kanban => IconName::Columns2,
                            };
                            let selector = format!("module-toggle-{}", module.id());
                            let switch_id = format!("module-switch-{}", module.id());
                            let workspace = cx.weak_entity();
                            row()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .py_1()
                                .child(icon(glyph, colors.fg_muted))
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(module.label()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(colors.fg_muted)
                                                .child(module.description()),
                                        ),
                                )
                                .child(
                                    div()
                                        .debug_selector(move || selector.clone())
                                        .child(
                                            Switch::new(switch_id, enabled)
                                                .name(module.label())
                                                .on_change(move |next, window, cx| {
                                                    let _ = workspace.update(cx, |view, cx| {
                                                        view.set_vault_module(
                                                            module, next, window, cx,
                                                        );
                                                    });
                                                }),
                                        ),
                                )
                        })),
                );
            }
        }
        if !self.plugins.untrusted_vault_plugins.is_empty() {
            let paused = &self.plugins.untrusted_vault_plugins;
            let count = paused.len();
            body = body.child(
                column()
                    .debug_selector(|| "vault-trust-card".into())
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(corner_radius(cx))
                    .border_l_2()
                    .border_color(colors.warning.opacity(0.75))
                    .bg(colors.surface)
                    .child(
                        row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                row()
                                    .min_w_0()
                                    .flex_1()
                                    .gap_2()
                                    .items_center()
                                    .child(icon(IconName::TriangleAlert, colors.warning))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_size(px(13.))
                                            .child(if count == 1 {
                                                "1 vault plugin is paused".into()
                                            } else {
                                                format!("{count} vault plugins are paused")
                                            }),
                                    ),
                            )
                            .child(
                                Button::new("trust-vault-plugins", "Trust vault plugins")
                                    .variant(ButtonVariant::Primary)
                                    .size(if self.touch_ui() {
                                        ControlSize::Lg
                                    } else {
                                        ControlSize::Sm
                                    })
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.trust_current_vault_plugins(true, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child("Local plugins inside this vault will not run until you trust it on this device."),
                    )
                    .children(paused.iter().map(|entry| {
                        let perms = if entry.permissions.is_empty() {
                            "no extra permissions".to_owned()
                        } else {
                            entry
                                .permissions
                                .iter()
                                .map(|p| p.label())
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let script_tag = if entry.has_script { " · Lua" } else { "" };
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg)
                            .child(format!("{} ({}) — {perms}{script_tag}", entry.name, entry.id))
                    })),
            );
        }
        if self.plugin_catalog_loading {
            body = body.child(small_label("Refreshing catalog…", colors.fg_muted));
        }
        if self.plugin_catalog_error.is_some() || !self.plugins.errors.is_empty() {
            body = body.child(panel_message(
                "plugin-errors",
                column()
                    .text_size(px(12.))
                    .text_color(colors.danger)
                    .children(self.plugin_catalog_error.clone())
                    .children(
                        self.plugins
                            .errors
                            .iter()
                            .map(|e| format!("{} · {}", e.folder.display(), e.message)),
                    ),
            ));
        }
        let count = results.items.len();
        let state = &self.plugin_browser.list;
        if state.item_count() != count {
            // Keep the viewport steady when an update or uninstall removes a row.
            // A new search or filter already cleared the list in reset_results.
            let anchor = (state.item_count() > 0 && count > 0).then(|| state.logical_scroll_top());
            state.reset_with_uniform_height(count, px(ROW_HEIGHT));
            if let Some(top) = anchor {
                state.scroll_to(top);
            }
        }
        if count == 0 {
            let message = if self.plugin_catalog_loading {
                return body;
            } else if !query.trim().is_empty() {
                "No matching plugins"
            } else if self.plugin_browser.filter == Filter::Updates {
                "No updates listed"
            } else if self.plugin_browser.filter == Filter::Installed
                && !self.plugins.untrusted_vault_plugins.is_empty()
            {
                "Trust this vault above to enable its local plugins."
            } else if self.plugin_browser.filter == Filter::Installed {
                "No plugins installed"
            } else if !self.official_plugins_enabled {
                if !self.plugins.untrusted_vault_plugins.is_empty() {
                    "Turn on the official catalog or trust this vault above to use its plugins."
                } else {
                    "Turn on the official catalog to browse and install plugins."
                }
            } else {
                "No plugins available"
            };
            return body.child(
                div()
                    .py_3()
                    .text_size(px(13.))
                    .text_color(colors.fg_muted)
                    .debug_selector(|| "plugin-empty".into())
                    .child(message),
            );
        }
        let compact = !self.touch_ui() && count < VISIBLE_ROWS;
        let items = results.items;
        let rows = list(
            state.clone(),
            cx.processor(move |view, index: usize, _, cx| {
                view.plugin_row(index, items[index].info(view), cx)
                    .into_any_element()
            }),
        );
        body.child(
            div()
                .relative()
                .w_full()
                .min_h_0()
                .when(self.touch_ui(), |area| area.flex_1())
                .when(!self.touch_ui(), |area| area.max_h(px(MAX_HEIGHT)))
                .when(!self.touch_ui() && !compact, |area| area.h(px(MAX_HEIGHT)))
                .debug_selector(|| "plugins-settings".into())
                .pr_2()
                .child(rows.w_full().when_else(
                    compact,
                    |rows| {
                        rows.with_sizing_behavior(gpui::ListSizingBehavior::Infer)
                            .max_h(px(MAX_HEIGHT))
                    },
                    |rows| rows.h_full(),
                ))
                .child(Scrollbar::new("plugin-scrollbar", state, Axis::Vertical).auto()),
        )
    }

    fn plugin_toolbar(&self, results: &Results, cx: &Context<Self>) -> Div {
        let touch = self.touch_ui();
        let size = if touch {
            ControlSize::Lg
        } else {
            ControlSize::Md
        };
        let active = self.plugin_browser.filter;
        let filters = [
            (Filter::All, "plugins-all", "All", results.total),
            (
                Filter::Installed,
                "plugins-installed",
                "Installed",
                results.installed,
            ),
            (
                Filter::Updates,
                "plugins-updates",
                "Updates",
                results.updates,
            ),
        ];
        let header = row()
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .debug_selector(|| "plugin-search".into())
                    .child(
                        Field::new(&self.form_input)
                            .clearable()
                            .when(touch, Field::large),
                    ),
            )
            .when(self.official_plugins_enabled, |bar| {
                bar.child(
                    div().debug_selector(|| "plugin-refresh".into()).child(
                        IconButton::new("refresh-official-plugins", IconName::RefreshCw)
                            .tooltip("Refresh official catalog")
                            .size(size)
                            .disabled(self.plugin_catalog_loading)
                            .on_click(
                                cx.listener(|view, _, _, cx| view.refresh_plugin_catalog(cx)),
                            ),
                    ),
                )
            })
            .child(
                div().debug_selector(|| "plugin-actions".into()).child(
                    IconButton::new("plugin-actions", IconName::Ellipsis)
                        .tooltip("Plugin actions")
                        .size(size)
                        .on_click(cx.listener(|view, event: &ClickEvent, window, cx| {
                            view.open_actions_at(
                                event.position(),
                                window,
                                view.plugin_actions(),
                                cx,
                            );
                        })),
                ),
            );
        let module_chips = (touch && self.vault.is_some()).then(|| {
            row()
                .gap_1()
                .flex_wrap()
                .items_center()
                .child(small_label("Built-in modules", cx.theme().colors.fg_muted))
                .children(crate::vault::VaultModule::ALL.into_iter().map(|module| {
                    let enabled = self.module_enabled(module);
                    let glyph = match module {
                        crate::vault::VaultModule::Moodboards => IconName::LayoutGrid,
                        crate::vault::VaultModule::Kanban => IconName::Columns2,
                    };
                    let selector = format!("module-toggle-{}", module.id());
                    let id = format!("module-chip-{}", module.id());
                    div().debug_selector(move || selector.clone()).child(
                        Button::new(id, module.label())
                            .icon(glyph)
                            .size(ControlSize::Md)
                            .variant(if enabled {
                                ButtonVariant::Subtle
                            } else {
                                ButtonVariant::Ghost
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.set_vault_module(module, !enabled, window, cx);
                            })),
                    )
                }))
        });
        let controls = if self.official_plugins_enabled {
            row().gap_1().flex_wrap().children(filters.into_iter().map(
                |(filter, id, name, count)| {
                    div().debug_selector(move || id.into()).child(
                        Button::new(id, format!("{name} {count}"))
                            .size(if touch {
                                ControlSize::Md
                            } else {
                                ControlSize::Sm
                            })
                            .variant(if active == filter {
                                ButtonVariant::Subtle
                            } else {
                                ButtonVariant::Ghost
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if view.plugin_browser.filter != filter {
                                    view.plugin_browser.filter = filter;
                                    view.plugin_browser.reset_results();
                                    window.focus(&view.focus, cx);
                                    cx.notify();
                                }
                            })),
                    )
                },
            ))
        } else {
            row()
                .min_h(px(if touch { 40. } else { 30. }))
                .justify_between()
                .gap_2()
                .child(small_label(
                    format!("Installed {}", results.installed),
                    cx.theme().colors.fg_muted,
                ))
                .child(
                    div()
                        .debug_selector(|| "official-plugins-toggle".into())
                        .child(
                            Switch::new("official-plugins-enabled", false)
                                .label("Official catalog")
                                .on_change(cx.processor(|view, next, _, cx| {
                                    view.set_official_plugins_enabled(next, cx)
                                })),
                        ),
                )
        };
        column()
            .min_w_0()
            .gap_1()
            .child(header)
            .child(controls)
            .children(module_chips)
    }

    fn plugin_actions(&self) -> Vec<Action> {
        let mut actions = vec![Action::new(
            "Reload plugins",
            IconName::RefreshCw,
            |view, _, cx| {
                view.reload_plugins(cx);
                view.set_notice("Reloaded plugins", cx);
            },
        )];
        if self.platform().import_templates {
            actions.push(Action::new(
                "Import plugin folder",
                IconName::FolderOpen,
                Self::import_mobile_template,
            ));
        } else {
            let folder = |label, path: std::path::PathBuf| {
                Action::new(label, IconName::FolderOpen, move |view, _, cx| {
                    match std::fs::create_dir_all(&path) {
                        Ok(()) => cx.reveal_path(&path),
                        Err(error) => view.set_status(error.into(), cx),
                    }
                })
            };
            actions.push(folder(
                "Open plugins folder",
                self.config_dir.join("plugins"),
            ));
            if let Some(vault) = &self.vault {
                actions.push(folder("Vault plugins", vault.root.join(".twome/plugins")));
            }
        }
        if self.plugins.vault_trusted
            && self
                .plugins
                .plugins
                .iter()
                .any(|p| p.source == PluginSource::Vault)
        {
            actions.push(Action::new(
                "Revoke vault plugin trust",
                IconName::TriangleAlert,
                |view, _, cx| {
                    view.trust_current_vault_plugins(false, cx);
                },
            ));
        }
        if self.official_plugins_enabled {
            actions.push(Action::new(
                "View official repository",
                IconName::ArrowUpRight,
                |view, _, cx| {
                    view.open_external_url(catalog::OFFICIAL_REPO_URL, cx);
                },
            ));
            actions.push(Action::new(
                "Turn off official catalog",
                IconName::X,
                |view, _, cx| {
                    view.set_official_plugins_enabled(false, cx);
                },
            ));
        }
        actions
    }

    fn plugin_row(&self, index: usize, p: Info<'_>, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let colors = &cx.theme().colors;
        let id = p.id.to_owned();
        let expanded = self.plugin_browser.expanded.as_deref() == Some(p.id);
        let installed = p.local.is_some();
        let error = p
            .local
            .and_then(|plugin| plugin.last_error.borrow().clone());
        let enabled = p.local.is_some_and(|plugin| plugin.enabled);
        let muted = colors.fg_muted;
        let glyph = resolve_icon(p.icon, IconName::Puzzle);
        let subtitle = if error.is_some() {
            "Runtime error"
        } else if p.description.is_empty() || expanded {
            p.id
        } else {
            p.description
        };
        let selector = if installed {
            format!("plugin-card/{id}")
        } else {
            format!("catalog-plugin/{id}")
        };
        let pill = |text: String, warn: bool| {
            let fg = if warn { colors.warning } else { colors.fg_muted };
            let bg = if warn {
                colors.warning.opacity(0.14)
            } else {
                colors.hover
            };
            div()
                .flex_none()
                .px_1p5()
                .py_0p5()
                .rounded(px(4.))
                .bg(bg)
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(text)
        };
        let mut badges: Vec<Div> = Vec::new();
        if let Some(local) = p.local {
            badges.push(pill(
                if local.source == PluginSource::Vault {
                    "Vault".to_owned()
                } else {
                    "Global".to_owned()
                },
                false,
            ));
            if !enabled {
                badges.push(pill("Paused".to_owned(), true));
            }
        } else if let Some(entry) = p.official {
            if let Some(min_ver) = entry.min_app_version.as_deref()
                && !catalog::app_satisfies_min_version(env!("CARGO_PKG_VERSION"), min_ver)
            {
                badges.push(pill(format!("Requires v{min_ver}"), true));
            } else if entry
                .permissions
                .iter()
                .any(|perm| perm == "vault.write" || perm == "editor.write")
            {
                badges.push(pill("Write access".to_owned(), true));
            } else if !entry.permissions.is_empty() {
                badges.push(pill("Read only".to_owned(), false));
            }
        }
        let summary = row()
            .id(format!("plugin-info-{id}"))
            .debug_selector({
                let id = id.clone();
                move || format!("plugin-details/{id}")
            })
            .role(Role::Button)
            .aria_label(format!("Details for {}", p.name))
            .tab_index(0)
            .cursor_pointer()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .child(icon(
                if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                muted,
            ))
            .child(icon(glyph, if enabled { colors.accent } else { muted }))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        row()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(14.))
                                    .child(p.name.to_owned()),
                            )
                            .children(badges),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(if error.is_some() {
                                colors.danger
                            } else {
                                muted
                            })
                            .child(subtitle.to_owned()),
                    ),
            )
            .on_click(cx.listener(move |view, _, window, cx| {
                view.toggle_plugin_details(&id, index, window, cx);
            }));
        let mut header = row()
            .h(px(ROW_HEIGHT))
            .min_w_0()
            .gap_2()
            .px_2()
            .child(summary);
        if let Some(entry) = p.official
            && (!installed || p.update)
        {
            header = header.child(self.plugin_install_button(
                entry,
                if p.update { "Update" } else { "Install" },
                cx,
            ));
        }
        if installed {
            let id = p.id.to_owned();
            header = header.child(
                div()
                    .flex_none()
                    .debug_selector({
                        let id = id.clone();
                        move || format!("plugin-toggle/{id}")
                    })
                    .child(
                        Switch::new(format!("plugin-enabled-{id}"), enabled)
                            .name(format!("Enable {}", p.name))
                            .on_change(cx.processor(move |view, next, _, cx| {
                                view.toggle_plugin(&id, next, cx)
                            })),
                    ),
            );
        }
        column()
            .id(gpui::SharedString::from(format!("plugin-row/{}", p.id)))
            .w_full()
            .min_w_0()
            .debug_selector(move || selector)
            .rounded(corner_radius(cx))
            .when_else(
                expanded,
                |item| item.bg(colors.surface),
                |item| item.hover(|s| s.bg(colors.hover)),
            )
            .child(header)
            .when(expanded, |item| {
                item.child(self.plugin_details(&p, error, cx))
            })
    }

    fn plugin_install_button(
        &self,
        entry: &CatalogPlugin,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let id = entry.id.clone();
        let compatible = entry
            .min_app_version
            .as_deref()
            .is_none_or(|min| catalog::app_satisfies_min_version(env!("CARGO_PKG_VERSION"), min));
        let busy = self.plugin_installing.as_deref() == Some(&id);
        let button_label = if !compatible {
            "Incompatible"
        } else if busy {
            "Working…"
        } else {
            label
        };
        let button_id = format!("catalog-install-{id}");
        let plugin_id = id.clone();
        div()
            .flex_none()
            .debug_selector(move || format!("catalog-install/{id}"))
            .child(
                Button::new(button_id, button_label)
                    .size(if self.touch_ui() {
                        ControlSize::Md
                    } else {
                        ControlSize::Sm
                    })
                    .variant(ButtonVariant::Subtle)
                    .disabled(!compatible || self.plugin_installing.is_some())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(entry) = view
                            .plugin_catalog
                            .as_ref()
                            .and_then(|catalog| catalog.plugins.iter().find(|p| p.id == plugin_id))
                        {
                            view.install_catalog_plugin(entry.clone(), cx);
                        }
                    })),
            )
    }

    fn toggle_plugin(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        let root = self.vault.as_ref().map(|vault| vault.root.as_path());
        if let Err(error) = self
            .plugins
            .set_enabled(&self.config_dir, root, id, enabled)
        {
            return self.set_status(error, cx);
        }
        self.reconcile_plugin_ui(cx);
        self.publish_mobile_metadata(cx);
    }

    fn toggle_plugin_details(
        &mut self,
        id: &str,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closing = self.plugin_browser.expanded.as_deref() == Some(id);
        let browser = &mut self.plugin_browser;
        let near_bottom = browser.list.bounds_for_item(index).is_some_and(|bounds| {
            bounds.bottom() + px(160.) > browser.list.viewport_bounds().bottom()
        });
        browser.collapse();
        window.focus(&self.focus, cx);
        self.form_error = None;
        if !closing {
            browser.expanded = Some(id.to_owned());
            let mut pending_inputs = Vec::new();
            if let Some(plugin) = self.plugins.plugin(id) {
                let effective = self.plugins.effective_settings(plugin);
                for schema in &plugin.settings_schema {
                    if matches!(
                        schema.kind,
                        SettingKind::String | SettingKind::Number { .. }
                    ) {
                        let value = effective
                            .get(&schema.key)
                            .unwrap_or(&schema.default)
                            .display_string();
                        let input = cx.new(|cx| {
                            let mut input = TextInput::new(window, cx).label(schema.label.clone(), cx);
                            input.set_text(&value, window, cx);
                            input
                        });
                        browser.inputs.insert(schema.key.clone(), input.clone());
                        pending_inputs.push((schema.key.clone(), schema.kind.clone(), input));
                    }
                }
            }
            browser.list.remeasure_items(index..index + 1);
            if near_bottom {
                browser.list.scroll_to(ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.),
                });
            }
            for (key, kind, input) in pending_inputs {
                let pid = id.to_owned();
                let ent = input.clone();
                let sub = cx.subscribe_in(
                    &input,
                    window,
                    move |view, _, event: &InputEvent, _, cx| {
                        if matches!(event, InputEvent::Submit) {
                            match parse_option(&kind, ent.read(cx).text()) {
                                Ok(value) => view.save_plugin_option(&pid, &key, value, cx),
                                Err(error) => view.set_status(error, cx),
                            }
                        }
                    },
                );
                self.plugin_browser.input_subs.push(sub);
            }
        }
        cx.notify();
    }

    fn plugin_details(&self, p: &Info<'_>, error: Option<String>, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let (version, source, capabilities, permission_labels): (
            Option<&str>,
            &str,
            Vec<String>,
            Vec<String>,
        ) = if let Some(plugin) = p.local {
            let source = if plugin.source == PluginSource::Vault {
                "Vault"
            } else {
                "Global"
            };
            (
                plugin.plugin_version.as_deref(),
                source,
                plugin.capability_summary(),
                plugin
                    .permissions
                    .iter()
                    .map(|v| v.label().to_owned())
                    .collect(),
            )
        } else {
            let entry = p.official.unwrap();
            (
                entry.plugin_version.as_deref(),
                "Official catalog",
                entry.capabilities.clone(),
                entry.permissions.clone(),
            )
        };
        let incompatible_min = p.official.and_then(|entry| {
            let min = entry.min_app_version.as_deref()?;
            (!catalog::app_satisfies_min_version(env!("CARGO_PKG_VERSION"), min)).then_some(min)
        });
        let shadows_global = p
            .local
            .is_some_and(|plugin| plugin.source == PluginSource::Vault && plugin.shadows_global.is_some());
        let mut meta = vec![source.to_owned()];
        if let Some(version) = version {
            meta.push(format!("v{version}"));
        }
        if let Some(author) = p.author {
            meta.push(author.to_owned());
        }
        if p.update
            && let Some(entry) = p.official
            && let Some(version) = &entry.plugin_version
        {
            meta.push(format!("v{version} available"));
        }
        let mut details = column()
            .min_w_0()
            .px_3()
            .pb_3()
            .gap_2()
            .text_size(px(13.))
            .debug_selector({
                let id = p.id.to_owned();
                move || format!("plugin-expanded/{id}")
            })
            .when(!p.description.is_empty(), |d| {
                d.child(p.description.to_owned())
            })
            .child(
                column()
                    .text_color(colors.fg_muted)
                    .text_size(px(12.))
                    .gap_1()
                    .child(meta.join(" · "))
                    .when(shadows_global, |col| {
                        col.child(
                            div()
                                .text_color(colors.warning)
                                .child("Overrides global copy"),
                        )
                    })
                    .when_some(incompatible_min, |col, min| {
                        col.child(
                            div()
                                .text_color(colors.warning)
                                .child(format!("Requires Stwdiu v{min} or newer")),
                        )
                    })
                    .when(!capabilities.is_empty(), |col| {
                        col.child(capabilities.join(" · "))
                    })
                    .when(!permission_labels.is_empty(), |col| {
                        col.child(
                            row().flex_wrap().gap_1().child("Access · ").children(
                                permission_labels.iter().map(|perm| {
                                    let is_write =
                                        perm == "vault.write" || perm == "editor.write";
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(4.))
                                        .bg(if is_write {
                                            colors.warning.opacity(0.14)
                                        } else {
                                            colors.hover
                                        })
                                        .text_color(if is_write {
                                            colors.warning
                                        } else {
                                            colors.fg_muted
                                        })
                                        .child(perm.clone())
                                }),
                            ),
                        )
                    }),
            )
            .when_some(error, |d, err| {
                d.child(div().text_color(colors.danger).child(err))
            });
        let Some(plugin) = p.local else {
            return details;
        };
        if !plugin.settings_schema.is_empty() {
            details = details.child(self.plugin_options(plugin, cx));
        }
        let mut actions = row().flex_wrap().gap_1();
        if plugin.enabled {
            if self.vault.is_some() {
                for page in plugin
                    .views
                    .iter()
                    .filter(|v| v.placement == ViewPlacement::Page)
                {
                    let id = page.full_id.clone();
                    actions = actions.child(
                        Button::new(format!("plugin-open-{id}"), format!("Open {}", page.name))
                            .icon(resolve_icon(page.icon.as_deref(), IconName::Puzzle))
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Subtle)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.close_form(window, cx);
                                view.open_plugin_view(view.active, &id, false, window, cx);
                            })),
                    );
                }
            }
            if plugin.themes.len() > 2 {
                actions = actions.child(
                    Button::new("plugin-choose-theme", "Choose theme")
                        .icon(IconName::Palette)
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Subtle)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.open_settings_tab(Tab::Appearance, window, cx)
                        })),
                );
            } else {
                for theme in &plugin.themes {
                    let id = theme.full_id.clone();
                    let toml = theme.toml_source.clone();
                    let theme_name = theme.name.clone();
                    let is_active =
                        self.appearance.theme.as_deref() == Some(format!("plugin:{id}").as_str());
                    actions = actions.child(
                        Button::new(
                            format!("plugin-theme-{id}"),
                            if is_active {
                                format!("{} (Active)", theme.name)
                            } else {
                                format!("Apply {}", theme.name)
                            },
                        )
                        .icon(if is_active {
                            IconName::Check
                        } else {
                            IconName::Palette
                        })
                        .size(ControlSize::Sm)
                        .variant(if is_active {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Subtle
                        })
                        .on_click(cx.listener(
                            move |view, _, _, cx| match config::apply_plugin_theme(
                                &view.config_dir,
                                &id,
                                &toml,
                            ) {
                                Ok(appearance) => {
                                    view.form_error = None;
                                    view.update_theme(Ok(appearance), cx);
                                    view.set_notice(format!("Applied theme {theme_name}"), cx);
                                }
                                Err(error) => view.set_status(error, cx),
                            },
                        )),
                    );
                }
            }
        }
        if plugin.source == PluginSource::Global {
            let id = p.id.to_owned();
            actions = actions.child(
                div()
                    .debug_selector({
                        let id = id.clone();
                        move || format!("plugin-uninstall/{id}")
                    })
                    .child(
                        Button::new(format!("plugin-uninstall-{id}"), "Uninstall")
                            .icon(IconName::Trash)
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .disabled(self.plugin_installing.is_some())
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.uninstall_global_plugin(&id, cx)
                            })),
                    ),
            );
        } else if let Some(entry) = p.official {
            actions = actions.child(self.plugin_install_button(entry, "Install globally", cx));
        }
        details.child(actions)
    }

    fn plugin_options(&self, plugin: &Plugin, cx: &Context<Self>) -> Div {
        let effective = self.plugins.effective_settings(plugin);
        let colors = &cx.theme().colors;
        column()
            .gap_3()
            .py_1()
            .children(plugin.settings_schema.iter().map(|schema| {
                let current = effective.get(&schema.key).unwrap_or(&schema.default);
                let id = plugin.id.clone();
                let key = schema.key.clone();
                let label = div()
                    .min_w_0()
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .child(schema.label.clone());
                let mut field = column().min_w_0().gap_1();
                if matches!(schema.kind, SettingKind::Boolean) {
                    let (id, key) = (id.clone(), key.clone());
                    field = field.child(
                        row().gap_2().child(label).child(
                            Switch::new(
                                format!("pset-{id}-{key}"),
                                current.as_bool().unwrap_or(false),
                            )
                            .name(schema.label.clone())
                            .on_change(cx.processor(
                                move |view, next, _, cx| {
                                    view.save_plugin_option(
                                        &id,
                                        &key,
                                        SettingValue::Bool(next),
                                        cx,
                                    );
                                },
                            )),
                        ),
                    );
                } else {
                    field = field.child(label.flex_none());
                }
                if !schema.description.is_empty() {
                    field = field.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(schema.description.clone()),
                    );
                }
                match &schema.kind {
                    SettingKind::Boolean => field,
                    SettingKind::Select(options) => {
                        let selected = current.display_string();
                        field.child(row().gap_1().flex_wrap().children(
                            options.iter().enumerate().map(|(i, opt)| {
                                let (id, key, value) = (id.clone(), key.clone(), opt.clone());
                                Button::new(format!("pset-opt-{id}-{key}-{i}"), opt.clone())
                                    .size(ControlSize::Sm)
                                    .variant(if *opt == selected {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.save_plugin_option(
                                            &id,
                                            &key,
                                            SettingValue::String(value.clone()),
                                            cx,
                                        );
                                    }))
                            }),
                        ))
                    }
                    SettingKind::String | SettingKind::Number { .. } => {
                        let Some(input) = self.plugin_browser.inputs.get(&key).cloned() else {
                            return field;
                        };
                        let kind = schema.kind.clone();
                        field.child(
                            row()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .on_key_down(super::plugin_ui::plugin_typing(input.clone()))
                                        .child(Field::new(&input).compact()),
                                )
                                .child(
                                    Button::new(format!("pset-save-{id}-{key}"), "Apply")
                                        .size(ControlSize::Sm)
                                        .variant(ButtonVariant::Subtle)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            match parse_option(&kind, input.read(cx).text()) {
                                                Ok(value) => {
                                                    view.save_plugin_option(&id, &key, value, cx)
                                                }
                                                Err(error) => view.set_status(error, cx),
                                            }
                                        })),
                                ),
                        )
                    }
                }
            }))
    }

    fn save_plugin_option(
        &mut self,
        id: &str,
        key: &str,
        value: SettingValue,
        cx: &mut Context<Self>,
    ) {
        let root = self.vault.as_ref().map(|vault| vault.root.as_path());
        match self
            .plugins
            .set_setting(&self.config_dir, root, id, key, value)
        {
            Ok(()) => {
                self.form_error = None;
                self.publish_mobile_metadata(cx);
                self.set_notice("Saved plugin setting", cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }
}

fn parse_option(kind: &SettingKind, text: &str) -> anyhow::Result<SettingValue> {
    let text = text.trim();
    let SettingKind::Number { min, max } = kind else {
        return Ok(SettingValue::String(text.to_owned()));
    };
    let number = text
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| anyhow::anyhow!("Enter a valid number"))?;
    if let Some(min) = min {
        anyhow::ensure!(number >= *min, "Value must be at least {min}");
    }
    if let Some(max) = max {
        anyhow::ensure!(number <= *max, "Value must be at most {max}");
    }
    Ok(SettingValue::Number(number))
}

#[cfg(test)]
pub(super) fn sample_catalog() -> catalog::PluginCatalog {
    let plugins = (0..100)
        .map(|i| CatalogPlugin {
            id: format!("demo.tool-{i:02}"),
            name: format!("Tool {i:02}"),
            description: format!(
                "A test plugin for writing with a long description on small screens {i:02}"
            ),
            folder: format!("tool-{i:02}"),
            author: Some("Alex".into()),
            plugin_version: Some("2.0.0".into()),
            manifest_version: 2,
            min_app_version: None,
            icon: None,
            permissions: vec!["vault.read".into()],
            capabilities: vec![],
            files: vec![],
        })
        .collect();
    catalog::PluginCatalog {
        version: 1,
        repository: String::new(),
        plugins,
    }
}

#[cfg(test)]
#[gpui::test]
fn plugin_browser_merges_and_filters_one_hundred_plugins(cx: &mut gpui::TestAppContext) {
    use gpui::{VisualTestContext, size};
    cx.update(contwr::init_for_tests);
    let config = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    for (root, id) in [
        (config.path().join("plugins"), "01"),
        (vault.path().join(".twome/plugins"), "02"),
    ] {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("plugin.toml"),
            format!(
                r#"
version = 2
id = "demo.tool-{id}"
name = "Tool {id}"
plugin_version = "1.0.0"
[[settings]]
key = "title"
label = "Title"
kind = "string"
default = "Hello"
"#
            ),
        )
        .unwrap();
    }
    crate::plugins::PluginRegistry::set_vault_trusted(config.path(), vault.path(), true).unwrap();
    let handle = cx.open_window(size(px(1024.), px(760.)), |window, cx| {
        Workspace::with_config_dir(Some(vault.path().into()), config.path().into(), window, cx)
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.plugin_catalog = Some(sample_catalog());
            view.official_plugins_enabled = true;
            view.open_settings_tab(Tab::Plugins, window, cx);
            let results = view.plugin_results("");
            assert_eq!(
                (results.total, results.installed, results.updates),
                (100, 2, 1)
            );
            assert!(view.plugin_browser.inputs.is_empty());
        })
        .unwrap();
    app.run_until_parked();
    let click = |app: &mut VisualTestContext, selector| {
        let bounds = app
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        app.simulate_click(bounds.center(), gpui::Modifiers::default());
        app.run_until_parked();
    };
    assert!(app.debug_bounds("plugin-card/demo.tool-01").is_some());
    assert!(app.debug_bounds("catalog-plugin/demo.tool-01").is_none());
    assert!(app.debug_bounds("catalog-install/demo.tool-01").is_some());
    assert!(app.debug_bounds("catalog-install/demo.tool-02").is_none());
    assert!(app.debug_bounds("catalog-plugin/demo.tool-99").is_none());
    let search = app.debug_bounds("plugin-search").unwrap();
    let bounds = app.debug_bounds("plugins-settings").unwrap();
    assert!(bounds.size.height >= px(250.));
    app.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::default());
    app.simulate_event(gpui::ScrollEvent {
        position: bounds.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -px(1000.))),
        ..Default::default()
    });
    app.run_until_parked();
    let top = handle
        .update(cx, |view, _, _| {
            view.plugin_browser.list.logical_scroll_top()
        })
        .unwrap();
    assert!(
        app.debug_bounds("plugin-card/demo.tool-01").is_none(),
        "{top:?}, {bounds:?}"
    );
    handle
        .update(cx, |view, _, cx| {
            view.plugin_catalog.as_mut().unwrap().plugins.remove(50);
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(
                view.plugin_browser.list.logical_scroll_top().item_ix,
                top.item_ix
            );
        })
        .unwrap();
    assert_eq!(search, app.debug_bounds("plugin-search").unwrap());
    click(&mut app, "plugin-search");
    cx.simulate_input(handle.into(), "aLeX 99");
    app.run_until_parked();
    assert!(app.debug_bounds("catalog-plugin/demo.tool-99").is_some());
    assert!(app.debug_bounds("catalog-plugin/demo.tool-98").is_none());
    assert_eq!(
        app.debug_bounds("plugins-settings").unwrap().size.height,
        px(ROW_HEIGHT)
    );
    click(&mut app, "plugins-installed");
    assert!(app.debug_bounds("plugin-empty").is_some());
    handle
        .update(cx, |view, window, cx| {
            view.form_input
                .update(cx, |input, cx| input.set_text("", window, cx));
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-card/demo.tool-02").is_some());
    assert!(app.debug_bounds("catalog-plugin/demo.tool-00").is_none());
    click(&mut app, "plugins-updates");
    assert!(app.debug_bounds("plugin-card/demo.tool-02").is_none());
    click(&mut app, "plugin-toggle/demo.tool-01");
    assert!(app.debug_bounds("plugin-expanded/demo.tool-01").is_none());
    click(&mut app, "plugin-details/demo.tool-01");
    let expanded = app.debug_bounds("plugins-settings").unwrap();
    let uninstall = app.debug_bounds("plugin-uninstall/demo.tool-01").unwrap();
    assert!(
        expanded.contains(&uninstall.center()) && expanded.size.height < px(MAX_HEIGHT),
        "{expanded:?} {uninstall:?}"
    );
    handle
        .update(cx, |view, _, cx| {
            assert!(!view.plugins.plugin("demo.tool-01").unwrap().enabled);
            assert_eq!(view.plugin_browser.inputs["title"].read(cx).text(), "Hello");
        })
        .unwrap();
    click(&mut app, "plugins-installed");
    click(&mut app, "plugin-details/demo.tool-02");
    assert!(app.debug_bounds("plugin-uninstall/demo.tool-02").is_none());
    assert!(app.debug_bounds("plugin-expanded/demo.tool-02").is_some());
    click(&mut app, "plugin-actions");
    assert!(app.debug_bounds("context-menu-panel").is_some());
}
