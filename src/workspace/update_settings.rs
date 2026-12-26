use crate::config::AndroidInstaller;
use crate::mobile_storage::{ApkInstallStatus, InstallerApp};
use contwr::icons::IconName;
use contwr::layout::column;
use contwr::layout::row;
use contwr::layout::small_label;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

use contwr::controls::{Button, ButtonVariant, Switch};
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{Context, Div, ParentElement, Styled, Task, prelude::*};

use super::{Workspace, context_menu::Action};
use crate::{
    config,
    updates::{self, Update},
};

enum Status {
    Unchecked,
    Checking,
    Current,
    Available(Update, Option<String>),
    Installing,
    #[cfg(target_os = "linux")]
    Installed(semver::Version),
    Android(Update, ApkInstallStatus),
    Failed(String),
}

pub(super) struct Updates {
    #[cfg(target_os = "linux")]
    appimage: Option<PathBuf>,
    dismissed: bool,
    include_prereleases: bool,
    android_installer: AndroidInstaller,
    installer_apps: Option<Vec<InstallerApp>>,
    status: Status,
    task: Option<Task<()>>,
}

impl Updates {
    pub(super) fn new(config_dir: &Path) -> Self {
        Self {
            #[cfg(target_os = "linux")]
            appimage: updates::executable_path()
                .ok()
                .filter(|path| updates::is_appimage(path)),
            dismissed: false,
            include_prereleases: config::include_prereleases(config_dir),
            android_installer: config::android_installer(config_dir),
            installer_apps: None,
            status: Status::Unchecked,
            task: None,
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn is_installing(&self) -> bool {
        matches!(self.status, Status::Installing)
    }

    fn pending_restart(&self) -> bool {
        match self.status {
            Status::Installing => true,
            #[cfg(target_os = "linux")]
            Status::Installed(_) => true,
            _ => false,
        }
    }
}

fn installer_app_label(apps: &[InstallerApp], app: &InstallerApp) -> String {
    let reserved = matches!(
        app.label.as_str(),
        "Android default" | "Ask every time" | "Built-in"
    );
    let duplicate = apps.iter().filter(|other| other.label == app.label).count() > 1;
    if reserved || duplicate {
        format!("{} ({})", app.label, app.package)
    } else {
        app.label.clone()
    }
}

impl Workspace {
    pub(super) fn check_for_update(&mut self, cx: &mut Context<Self>) {
        if self.updates.pending_restart() {
            return;
        }
        self.updates.status = Status::Checking;
        let include_prereleases = self.updates.include_prereleases;
        let provider = self.mobile.as_ref().map(|phone| phone.provider.clone());
        let task = cx.background_spawn(async move {
            if let Some(provider) = provider {
                anyhow::ensure!(
                    !cfg!(all(target_os = "android", not(target_arch = "aarch64"))),
                    "GitHub updates require the ARM64 phone build"
                );
                return updates::check_with(include_prereleases, updates::ANDROID_ASSET, |url| {
                    provider.http_get(url, 8 * 1024 * 1024)
                });
            }
            #[cfg(target_os = "linux")]
            return updates::check(include_prereleases);
            #[cfg(target_os = "android")]
            anyhow::bail!("Android update provider unavailable")
        });
        self.updates.task = Some(cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.updates.status = match result {
                    Ok(Some(update)) => Status::Available(update, None),
                    Ok(None) => Status::Current,
                    Err(error) => Status::Failed(format!("{error:#}")),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set_include_prereleases(&mut self, include: bool, cx: &mut Context<Self>) {
        if self.updates.pending_restart() {
            return;
        }
        match config::write_include_prereleases(&self.config_dir, include) {
            Ok(()) => {
                self.updates.include_prereleases = include;
                self.form_error = None;
                self.check_for_update(cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn refresh_apk_installers(&mut self, cx: &mut Context<Self>) {
        self.mobile_job(
            cx,
            |provider| provider.apk_installers(),
            |view, result, _, cx| match result {
                Ok(mut apps) => {
                    apps.sort_by_cached_key(|app| {
                        (app.label.to_lowercase(), app.package.to_lowercase())
                    });
                    view.updates.installer_apps = Some(apps);
                }
                Err(error) => {
                    view.updates.installer_apps = Some(Vec::new());
                    view.set_status(error, cx);
                }
            },
        );
    }

    fn set_android_installer(&mut self, mode: AndroidInstaller, cx: &mut Context<Self>) {
        if self.updates.pending_restart() || self.updates.android_installer == mode {
            return;
        }
        match config::write_android_installer(&self.config_dir, mode.clone()) {
            Ok(()) => {
                self.updates.android_installer = mode;
                if let Status::Android(update, _) = &self.updates.status {
                    self.updates.status = Status::Available(update.clone(), None);
                }
                self.form_error = None;
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        let update = match &self.updates.status {
            Status::Available(update, _) | Status::Android(update, _) if update.can_verify => {
                update.clone()
            }
            _ => return,
        };
        if let Some(phone) = &self.mobile {
            let provider = phone.provider.clone();
            let directory = self.config_dir.clone();
            let mode = self.updates.android_installer.clone();
            if !self.flush(cx) {
                return;
            }
            self.updates.status = Status::Installing;
            let task = cx.background_spawn(async move {
                let result = updates::install_android(provider.as_ref(), &directory, &update, mode);
                (update, result)
            });
            self.updates.task = Some(cx.spawn(async move |view, cx| {
                let (update, result) = task.await;
                let _ = view.update(cx, |view, cx| {
                    view.updates.status = match result {
                        Ok(status) => Status::Android(update, status),
                        Err(error) => Status::Available(update, Some(format!("{error:#}"))),
                    };
                    cx.notify();
                });
            }));
            cx.notify();
            return;
        }
        #[cfg(target_os = "linux")]
        self.install_appimage(update, cx);
    }

    #[cfg(target_os = "linux")]
    fn install_appimage(&mut self, update: Update, cx: &mut Context<Self>) {
        let Some(appimage) = &self.updates.appimage else {
            return;
        };
        let appimage = appimage.clone();
        self.updates.status = Status::Installing;
        let task = cx.background_spawn(async move {
            let result = updates::install(&update, &appimage);
            (update, result)
        });
        self.updates.task = Some(cx.spawn(async move |view, cx| {
            let (update, result) = task.await;
            let _ = view.update(cx, |view, cx| {
                view.updates.status = match result {
                    Ok(()) => Status::Installed(update.version),
                    Err(error) => Status::Available(update, Some(format!("{error:#}"))),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    #[cfg(target_os = "linux")]
    fn restart_after_update(&mut self, cx: &mut Context<Self>) {
        let Some(appimage) = self.updates.appimage.clone() else {
            return;
        };
        if !matches!(self.updates.status, Status::Installed(_)) || !self.prepare_to_close(cx) {
            return;
        }
        let vault = self.vault.as_ref().map(|vault| vault.root.as_path());
        match updates::restart(&appimage, vault) {
            Ok(()) => cx.quit(),
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn mobile_update_banner(&self, cx: &Context<Self>) -> Option<Div> {
        if self.updates.dismissed {
            return None;
        }
        let Status::Available(update, _) = &self.updates.status else {
            return None;
        };
        Some(
            row()
                .px_3()
                .py_1()
                .gap_2()
                .flex_wrap()
                .child(format!("Stwdiu {} available", update.version))
                .child(
                    gpui::div().debug_selector(|| "review-update".into()).child(
                        Button::new("review-update", "Review")
                            .size(ControlSize::Sm)
                            .primary()
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.open_settings_tab(super::settings::Tab::Updates, window, cx);
                            })),
                    ),
                )
                .child(
                    Button::new("dismiss-update", "Later")
                        .size(ControlSize::Sm)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.updates.dismissed = true;
                            cx.notify();
                        })),
                ),
        )
    }

    pub(super) fn update_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let colors = &cx.theme().colors;
        let notice = match &self.updates.status {
            Status::Installing => {
                small_label("Downloading and installing update…", colors.fg_muted)
            }
            Status::Android(update, status) => {
                let (message, label) = match status {
                    ApkInstallStatus::PermissionRequested => (
                        "Allow Stwdiu to install apps in Android settings, then return and tap Continue.",
                        "Continue",
                    ),
                    ApkInstallStatus::Prompted => (
                        "Confirm the update in your APK installer. If you cancelled, you can retry.",
                        "Retry",
                    ),
                };
                column()
                    .gap_2()
                    .child(format!("Stwdiu {}", update.version))
                    .child(message)
                    .child(
                        gpui::div()
                            .debug_selector(|| "continue-update".into())
                            .child(
                                Button::new("continue-update", label).primary().on_click(
                                    cx.listener(|view, _, _, cx| view.install_update(cx)),
                                ),
                            ),
                    )
            }
            Status::Available(update, error) => {
                #[cfg(target_os = "linux")]
                let supported = self.mobile.is_some() || self.updates.appimage.is_some();
                #[cfg(target_os = "android")]
                let supported = true;
                let can_install = supported && update.can_verify;
                let url = update.url.clone();
                column()
                    .gap_1()
                    .child(
                        row()
                            .flex_wrap()
                            .gap_2()
                            .child(format!("Stwdiu {} is available", update.version))
                            .when(can_install, |row| {
                                row.child(
                                    gpui::div()
                                        .debug_selector(|| "install-update".into())
                                        .child(
                                            Button::new("install-update", "Update")
                                                .size(ControlSize::Sm)
                                                .primary()
                                                .on_click(cx.listener(|view, _, _, cx| {
                                                    view.install_update(cx);
                                                })),
                                        ),
                                )
                            })
                            .child(
                                Button::new("view-release", "View release")
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.open_external_url(&url, cx);
                                    })),
                            ),
                    )
                    .when_some(error.as_ref(), |notice, error| {
                        notice.child(small_label(error.clone(), colors.danger))
                    })
            }
            #[cfg(target_os = "linux")]
            Status::Installed(version) => row()
                .flex_wrap()
                .gap_2()
                .child(format!("Stwdiu {version} installed. Restart to finish."))
                .child(
                    Button::new("restart-updated", "Restart Stwdiu")
                        .size(ControlSize::Sm)
                        .primary()
                        .on_click(cx.listener(|view, _, _, cx| view.restart_after_update(cx))),
                ),
            _ => return None,
        };
        Some(notice)
    }

    fn apk_installer_picker(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let active = &self.updates.android_installer;
        let apps = self.updates.installer_apps.as_deref().unwrap_or(&[]);
        let (label, description) = match active {
            AndroidInstaller::AndroidDefault => (
                "Android default".to_owned(),
                "Use your preferred APK installer. Android asks if you haven’t set one.".to_owned(),
            ),
            AndroidInstaller::System => (
                "Ask every time".to_owned(),
                "Choose an app for each update.".to_owned(),
            ),
            AndroidInstaller::Session => (
                "Built-in".to_owned(),
                "Install updates directly from Stwdiu.".to_owned(),
            ),
            AndroidInstaller::App(package) => match apps.iter().find(|app| app.package == *package)
            {
                Some(app) => (installer_app_label(apps, app), package.clone()),
                None if self.updates.installer_apps.is_none() => (
                    package.clone(),
                    "Checking installed APK installers…".to_owned(),
                ),
                None => (
                    package.clone(),
                    "Installer unavailable. Choose another app.".to_owned(),
                ),
            },
        };
        column()
            .gap_1()
            .pt_1()
            .child(small_label("APK installer", colors.fg_muted))
            .child(
                gpui::div()
                    .debug_selector(|| "android-installer-picker".into())
                    .child(
                        Button::new("android-installer-picker", label)
                            .trailing_icon(IconName::ChevronDown)
                            .full_width()
                            .size(ControlSize::Lg)
                            .disabled(self.updates.pending_restart())
                            .on_click(cx.listener(|view, event: &gpui::ClickEvent, window, cx| {
                                let item = |mode: AndroidInstaller, label: String| {
                                    let icon = if mode == view.updates.android_installer {
                                        IconName::Check
                                    } else {
                                        IconName::ExternalLink
                                    };
                                    Action::new(label, icon, move |v, _, cx| {
                                        v.set_android_installer(mode.clone(), cx)
                                    })
                                };
                                let apps = view.updates.installer_apps.as_deref().unwrap_or(&[]);
                                let mut choices = vec![
                                    item(
                                        AndroidInstaller::AndroidDefault,
                                        "Android default".into(),
                                    ),
                                    item(AndroidInstaller::System, "Ask every time".into()),
                                ];
                                for app in apps {
                                    choices.push(item(
                                        AndroidInstaller::App(app.package.clone()),
                                        installer_app_label(apps, app),
                                    ));
                                }
                                choices.push(item(AndroidInstaller::Session, "Built-in".into()));
                                view.open_actions_at(event.position(), window, choices, cx);
                            })),
                    ),
            )
            .child(small_label(description, colors.fg_muted))
    }

    pub(super) fn update_settings(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let workspace = cx.weak_entity();
        let status = match &self.updates.status {
            Status::Checking => Some(small_label("Checking for updates…", colors.fg_muted)),
            Status::Current => Some(small_label("No newer release found.", colors.fg_muted)),
            Status::Failed(error) => Some(small_label(error.clone(), colors.danger)),
            _ => self.update_notice(cx),
        };
        column()
            .gap_2()
            .child(small_label("Updates", colors.fg_muted))
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(format!("Running version {}", updates::VERSION))
                    .child(
                        Button::new("check-for-updates", "Check for updates")
                            .size(ControlSize::Sm)
                            .disabled(
                                matches!(self.updates.status, Status::Checking)
                                    || self.updates.pending_restart(),
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.check_for_update(cx))),
                    ),
            )
            .child(
                Switch::new("include-prereleases", self.updates.include_prereleases)
                    .label("Include prereleases")
                    .disabled(self.updates.pending_restart())
                    .on_change(move |include, _, cx| {
                        let _ = workspace.update(cx, |view, cx| {
                            view.set_include_prereleases(include, cx);
                        });
                    }),
            )
            .when(self.mobile.is_some(), |col| {
                col.child(self.apk_installer_picker(cx))
            })
            .children(status)
    }
}
