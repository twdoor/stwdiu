use super::*;
use gpui::{TestAppContext, VisualTestContext, px, size};

fn open_local_draft(
    cx: &mut TestAppContext,
    files: &Path,
) -> (gpui::WindowHandle<Workspace>, PathBuf) {
    let handle = cx.open_window(size(px(360.), px(640.)), |window, cx| {
        Workspace::mobile(
            files.to_owned(),
            Arc::new(FakeProvider::default()),
            window,
            cx,
        )
    });
    let draft = handle
        .update(cx, |view, window, cx| {
            view.create_mobile_local_vault("Notebook", window, cx);
            let id = view.phone().library.current.id().unwrap();
            let root = view.mobile_vault_root(id).unwrap();
            view.open_mobile(
                id,
                PathBuf::from("Texts/Draft.md"),
                Some("# Draft\n\n".into()),
                window,
                cx,
            );
            root.join("Texts/Draft.md")
        })
        .unwrap();
    cx.run_until_parked();
    (handle, draft)
}

#[gpui::test]
fn mobile_draft_saves_on_idle_and_pause_and_restores_the_caret(cx: &mut TestAppContext) {
    let files = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let open = |cx: &mut TestAppContext| {
        cx.open_window(size(px(360.), px(640.)), |window, cx| {
            Workspace::mobile(
                files.path().to_owned(),
                Arc::new(FakeProvider::default()),
                window,
                cx,
            )
        })
    };
    let (handle, draft) = open_local_draft(cx, files.path());
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |_, window, _| window.activate_window())
        .unwrap();
    cx.simulate_input(handle.into(), "Café **one**");
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    cx.run_until_parked();
    assert_eq!(
        fs::read_to_string(&draft).unwrap(),
        "# Draft\n\nCafé **one**"
    );

    cx.simulate_input(handle.into(), " and two");
    cx.simulate_keystrokes(handle.into(), "left left");
    app.deactivate_window();
    let saved = fs::read_to_string(&draft).unwrap();
    assert_eq!(saved, "# Draft\n\nCafé **one** and two");
    assert!(app.simulate_close());

    let reopened = open(cx);
    reopened
        .update(cx, |workspace, _, cx| {
            let field = workspace.panes[0].editor().unwrap().input.read(cx);
            assert_eq!(field.text(), saved);
            assert_eq!(field.cursor(), saved.len() - 2);
            assert!(!workspace.dirty(0, cx));
        })
        .unwrap();
}

#[gpui::test]
fn mobile_never_replaces_an_unreadable_draft(cx: &mut TestAppContext) {
    let files = tempfile::tempdir().unwrap();
    let mut library = Library::default();
    let id = library
        .create_local(files.path(), "Notebook".into())
        .unwrap();
    let draft = library
        .vault_root(files.path(), id)
        .unwrap()
        .join("Texts/Draft.md");
    fs::create_dir_all(draft.parent().unwrap()).unwrap();
    fs::write(&draft, [0xff, 0xfe]).unwrap();
    library.current = Location::Editor {
        id,
        path: PathBuf::from("Texts/Draft.md"),
    };
    library.save(&files.path().join("config")).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(320.), px(540.)), |window, cx| {
        Workspace::mobile(
            files.path().to_owned(),
            Arc::new(FakeProvider::default()),
            window,
            cx,
        )
    });
    handle
        .update(cx, |workspace, _, _| {
            assert!(workspace.status.is_some());
            assert!(workspace.panes[0].editor().is_none());
        })
        .unwrap();
    assert_eq!(fs::read(draft).unwrap(), [0xff, 0xfe]);
}

#[derive(Default)]
struct FakeProvider {
    opened_urls: std::sync::Mutex<Vec<String>>,
    update_available: AtomicBool,
    allow_install: AtomicBool,
    permission_requested: AtomicBool,
    expect_system_install: AtomicBool,
    valid_download: AtomicBool,
    prompted: AtomicBool,
    install_mode: std::sync::Mutex<Option<crate::config::AndroidInstaller>>,
    denied: AtomicBool,
    no_versions: AtomicBool,
    hardware_keyboard: AtomicBool,
    listed_reads: std::sync::Mutex<Vec<PathBuf>>,
    fail_listing: AtomicBool,
    fail_write: std::sync::Mutex<Option<PathBuf>>,
    images: std::sync::Mutex<std::collections::BTreeMap<PathBuf, Vec<u8>>>,
    exports: std::sync::Mutex<std::collections::BTreeMap<PathBuf, Vec<u8>>>,
    picture: std::sync::Mutex<Option<Vec<u8>>>,
    docs: std::sync::Mutex<std::collections::BTreeMap<PathBuf, String>>,
    selection: std::sync::Mutex<Option<(String, String)>>,
    remote_files: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
}

impl VaultProvider for FakeProvider {
    fn open_external_url(&self, url: &str) -> Result<()> {
        self.opened_urls.lock().unwrap().push(url.to_owned());
        Ok(())
    }

    fn http_get(&self, url: &str, _: usize) -> Result<Vec<u8>> {
        if let Some(bytes) = self.remote_files.lock().unwrap().get(url).cloned() {
            return Ok(bytes);
        }
        if url.starts_with("https://api.github.com/repos/twdoor/stwdiu/releases?") {
            if !self.update_available.load(Ordering::Relaxed) {
                return Ok(b"[]".to_vec());
            }
            return Ok(br#"[{"tag_name":"v9.1.0","draft":false,"prerelease":false,
                "assets":[{"name":"Stwdiu-Android-arm64-v8a.apk","state":"uploaded"},
                          {"name":"SHA256SUMS","state":"uploaded"}]}]"#
                .to_vec());
        }
        assert_eq!(
            url,
            "https://github.com/twdoor/stwdiu/releases/download/v9.1.0/SHA256SUMS"
        );
        if !self.expect_system_install.load(Ordering::Relaxed) {
            assert!(self.allow_install.load(Ordering::Relaxed));
        }
        Ok(format!("{}  Stwdiu-Android-arm64-v8a.apk", "a".repeat(64)).into_bytes())
    }

    fn apk_installers(&self) -> Result<Vec<crate::mobile_storage::InstallerApp>> {
        Ok(vec![crate::mobile_storage::InstallerApp {
            package: "org.example.installer".into(),
            label: "Example Installer".into(),
        }])
    }

    fn request_install_permission(&self) -> Result<bool> {
        self.permission_requested.store(true, Ordering::Relaxed);
        Ok(self.allow_install.load(Ordering::Relaxed))
    }

    fn download_file(&self, url: &str, destination: &Path, _: usize) -> Result<String> {
        if let Some(bytes) = self.remote_files.lock().unwrap().get(url).cloned() {
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(destination, &bytes)?;
            return Ok(crate::plugins::catalog::sha256_hex(&bytes));
        }
        assert_eq!(
            url,
            "https://github.com/twdoor/stwdiu/releases/download/v9.1.0/Stwdiu-Android-arm64-v8a.apk"
        );
        fs::write(destination, b"apk")?;
        Ok(if self.valid_download.load(Ordering::Relaxed) {
            "a"
        } else {
            "b"
        }
        .repeat(64))
    }

    fn install_apk(
        &self,
        path: &Path,
        version: &str,
        mode: crate::config::AndroidInstaller,
    ) -> Result<()> {
        assert_eq!(version, "9.1.0");
        assert_eq!(fs::read(path)?, b"apk");
        *self.install_mode.lock().unwrap() = Some(mode);
        self.prompted.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn check_access(&self, _: &str) -> Result<()> {
        anyhow::ensure!(!self.denied.load(Ordering::Relaxed), "permission revoked");
        Ok(())
    }
    fn pick_template_folder(&self) -> Result<Option<String>> {
        Ok(self.pick()?.map(|(tree, _)| tree))
    }

    fn pick_image(&self, destination: &Path) -> Result<bool> {
        let Some(bytes) = self.picture.lock().unwrap().take() else {
            return Ok(false);
        };
        fs::write(destination, bytes)?;
        Ok(true)
    }

    fn read_image(&self, _: &str, path: &Path, destination: &Path) -> Result<()> {
        fs::write(
            destination,
            self.images
                .lock()
                .unwrap()
                .get(path)
                .context("missing image")?,
        )?;
        Ok(())
    }

    fn create_image(&self, _: &str, path: &Path, source: &Path) -> Result<()> {
        // Match VaultDocuments.createImage when a previous attempt left this asset behind.
        anyhow::ensure!(
            !self.images.lock().unwrap().contains_key(path),
            "That name is already in use."
        );
        self.images
            .lock()
            .unwrap()
            .insert(path.to_owned(), fs::read(source)?);
        Ok(())
    }

    fn export_file(&self, _: &str, path: &Path, source: &Path, _: &str) -> Result<()> {
        self.exports
            .lock()
            .unwrap()
            .insert(path.to_owned(), fs::read(source)?);
        Ok(())
    }

    fn pick(&self) -> Result<Option<(String, String)>> {
        Ok(self.selection.lock().unwrap().take())
    }

    fn list(&self, _: &str, path: &Path) -> Result<Vec<FolderItem>> {
        anyhow::ensure!(!self.denied.load(Ordering::Relaxed), "permission revoked");
        anyhow::ensure!(
            !self.fail_listing.load(Ordering::Relaxed),
            "listing unavailable"
        );
        let docs = self.docs.lock().unwrap();
        Ok(docs
            .iter()
            .filter_map(|(file, text)| {
                let path = file.strip_prefix(path).ok()?;
                let folder = path.components().count() > 1;
                Some(FolderItem {
                    name: path.iter().next()?.to_str()?.into(),
                    folder,
                    version: (!folder && !self.no_versions.load(Ordering::Relaxed)).then(|| {
                        use std::hash::{DefaultHasher, Hash, Hasher};
                        let mut hash = DefaultHasher::new();
                        text.hash(&mut hash);
                        mobile_storage::FileVersion {
                            id: file.to_string_lossy().into(),
                            modified: hash.finish(),
                            size: text.len() as u64,
                        }
                    }),
                })
            })
            .collect())
    }

    fn read_listed(&self, tree: &str, path: &Path) -> Result<String> {
        if !path.starts_with(".twome") {
            self.listed_reads.lock().unwrap().push(path.into());
        }
        self.read(tree, path)
    }

    fn read(&self, _: &str, path: &Path) -> Result<String> {
        self.docs
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .context("missing")
    }

    fn optional(&self, _: &str, path: &Path) -> Result<Option<String>> {
        Ok(self.docs.lock().unwrap().get(path).cloned())
    }

    fn trash(&self, _: &str, path: &Path) -> Result<()> {
        let mut docs = self.docs.lock().unwrap();
        let paths: Vec<_> = docs
            .keys()
            .filter(|p| p.starts_with(path))
            .cloned()
            .collect();
        for file in paths {
            let source = docs.remove(&file).unwrap();
            docs.insert(Path::new(".twome/trash/test").join(file), source);
        }
        Ok(())
    }

    fn write(&self, _: &str, path: &Path, expected: Option<&str>, text: &str) -> Result<()> {
        anyhow::ensure!(!self.denied.load(Ordering::Relaxed), "permission revoked");
        anyhow::ensure!(
            self.fail_write.lock().unwrap().as_deref() != Some(path),
            "out of space"
        );
        let mut docs = self.docs.lock().unwrap();
        let actual = docs.get(path).map(String::as_str);
        anyhow::ensure!(
            actual == expected || (expected.is_some() && actual == Some(text)),
            "conflict"
        );
        docs.insert(path.into(), text.into());
        Ok(())
    }

    fn remove(&self, _: &str, path: &Path, expected: &str) -> Result<()> {
        let mut docs = self.docs.lock().unwrap();
        anyhow::ensure!(
            docs.get(path).map(String::as_str) == Some(expected),
            "conflict"
        );
        docs.remove(path);
        Ok(())
    }

    fn create_folder(&self, _: &str, _: &Path) -> Result<()> {
        Ok(())
    }

    fn forget(&self, _: &str) -> Result<()> {
        Ok(())
    }

    fn has_hardware_keyboard(&self) -> bool {
        self.hardware_keyboard.load(Ordering::Relaxed)
    }
}

#[gpui::test]
fn shared_vault_browses_saves_and_reopens_a_nested_document(cx: &mut TestAppContext) {
    let files = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeProvider::default());
    let path = PathBuf::from("Texts/Café.md");
    provider.docs.lock().unwrap().extend([
        (path.clone(), "# Café\n\n".into()),
        (".twome/private.md".into(), "skip".into()),
        ("picture.png".into(), "skip".into()),
    ]);
    cx.update(contwr::init_for_tests);
    let open = |cx: &mut TestAppContext| {
        cx.open_window(size(px(360.), px(640.)), |window, cx| {
            Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
        })
    };
    let handle = open(cx);
    handle
        .update(cx, |view, window, cx| {
            view.mobile_back(window, cx);
            view.pick_mobile(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().library.current, Location::Library);
            assert!(view.phone().library.folders.is_empty());
            *provider.selection.lock().unwrap() = Some(("tree:1".into(), "Book".into()));
            view.pick_mobile(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().library.current, Location::Home { id: 1 });
            assert_eq!(view.mobile_vault_name().as_deref(), Some("Book"));
            view.show_form(0, Form::Files, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().items.len(), 1);
            assert_eq!(view.phone().items[0].name, "Texts");
            view.browse_mobile(1, "Texts".into(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().items[0].name, "Café.md");
            view.open_mobile(1, path.clone(), None, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), "Shared");
    handle
        .update(cx, |view, window, cx| view.finish_editing(window, cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.read("", &path).unwrap(), "# Café\n\nShared");
    assert!(!files.path().join("Vault/Texts/Draft.md").exists());
    let reopened = open(cx);
    cx.run_until_parked();
    reopened
        .update(cx, |view, _, cx| {
            assert!(view.status.is_none(), "{:?}", view.status);
            let editor = view.panes[0].editor().unwrap();
            assert_eq!(editor.path, path);
            assert_eq!(editor.input.read(cx).text(), "# Café\n\nShared");
            assert_eq!(editor.input.read(cx).cursor(), "# Café\n\nShared".len());
        })
        .unwrap();
}

#[test]
fn interrupted_writes_and_conflicts_preserve_both_versions() {
    let files = tempfile::tempdir().unwrap();
    let provider = FakeProvider::default();
    let mut library = Library::default();
    let id = library
        .link(files.path(), "tree".into(), "Book".into())
        .unwrap();
    let path = PathBuf::from("Texts/One.md");
    let work = WorkingFile::new(files.path(), library.folder(id).unwrap(), path.clone()).unwrap();
    assert!(!work.open(&provider, Some("original".into())).unwrap());
    assert!(work.open(&provider, Some("duplicate".into())).is_err());
    let local = work.root.join(&path);
    fs::write(&local, "saved before shutdown").unwrap();
    assert!(work.open(&provider, None).unwrap());
    work.sync(&provider).unwrap();
    assert_eq!(provider.read("", &path).unwrap(), "saved before shutdown");
    provider
        .write("", &path, Some("saved before shutdown"), "from desktop")
        .unwrap();
    assert!(!work.open(&provider, None).unwrap());
    assert_eq!(fs::read_to_string(&local).unwrap(), "from desktop");
    fs::write(&local, "from phone").unwrap();
    provider
        .write("", &path, Some("from desktop"), "desktop change")
        .unwrap();
    assert!(work.sync(&provider).is_err());
    assert!(work.open(&provider, None).unwrap());
    assert_eq!(fs::read_to_string(&local).unwrap(), "from phone");
    let private = files.path().join("Vault");
    let copy = work.recover(&private).unwrap();
    assert_eq!(
        fs::read_to_string(private.join(copy)).unwrap(),
        "from phone"
    );
    assert_eq!(provider.read("", &path).unwrap(), "desktop change");
    assert!(!work.open(&provider, None).unwrap());
    assert_eq!(fs::read_to_string(local).unwrap(), "desktop change");
}

#[test]
fn vault_identity_uses_tree_grants_and_paths_cannot_escape_the_working_directory() {
    let files = tempfile::tempdir().unwrap();
    fs::create_dir_all(files.path().join("linked/1")).unwrap();
    let mut library = Library::default();
    let first = library
        .link(files.path(), "tree:a".into(), "Same".into())
        .unwrap();
    let second = library
        .link(files.path(), "tree:b".into(), "Same".into())
        .unwrap();
    assert_ne!(first, 1);
    assert_ne!(first, second);
    assert_eq!(
        first,
        library
            .link(files.path(), "tree:a".into(), "Renamed".into())
            .unwrap()
    );
    assert_eq!(library.folders.len(), 2);
    let folder = library.folder(first).unwrap();
    for invalid in [
        "/outside.md",
        "../outside.md",
        ".twome/file.md",
        "sub/../file.md",
        "a.txt",
    ] {
        assert!(WorkingFile::new(Path::new("files"), folder, invalid.into()).is_err());
    }
    let vault = Vault::empty(files.path()).unwrap();
    for invalid in ["../oops", "nested/bad", ".hidden", "", "a\\b"] {
        assert!(
            mobile_storage::new_document(
                &vault,
                Path::new("Texts"),
                invalid,
                crate::templates::builtin(Kind::Text),
                ""
            )
            .is_err()
        );
    }
    let (path, text) = mobile_storage::new_document(
        &vault,
        Path::new("Texts"),
        "Café",
        crate::templates::builtin(Kind::Text),
        "",
    )
    .unwrap();
    assert_eq!(path, Path::new("Texts/Café.md"));
    assert_eq!(text, "# Café\n\n");
}

#[gpui::test]
fn new_file_finishes_queued_saves_before_leaving_and_forget_keeps_the_original(
    cx: &mut TestAppContext,
) {
    let files = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeProvider::default());
    let mut library = Library::default();
    let id = library
        .link(files.path(), "tree".into(), "Book".into())
        .unwrap();
    library.current = Location::Folder {
        id,
        path: "Texts".into(),
    };
    library.save(&files.path().join("config")).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(360.), px(640.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::new_document(Kind::Text), window, cx);
            view.form_input
                .update(cx, |field, cx| field.set_text("Chapter", window, cx));
            view.submit_form(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let input = view.panes[0].writing_input().unwrap().clone();
            input.update(cx, |field, cx| field.insert("One", window, cx));
            assert!(view.flush(cx));
            input.update(cx, |field, cx| field.insert(" two", window, cx));
            view.mobile_back(window, cx);
            assert!(
                view.phone().saving && matches!(view.phone().after_save, Some(Destination::Back))
            );
        })
        .unwrap();
    cx.run_until_parked();
    let path = Path::new("Texts/Chapter.md");
    assert_eq!(provider.read("", path).unwrap(), "# Chapter\n\nOne two");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(
                view.phone().library.current,
                Location::Folder {
                    id,
                    path: "Texts".into()
                }
            );
            view.show_mobile_library(window, cx);
            view.forget_mobile(id, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(
        Library::load(&files.path().join("config"))
            .unwrap()
            .folders
            .is_empty()
    );
    assert!(!files.path().join("linked/1").exists());
    assert_eq!(provider.read("", path).unwrap(), "# Chapter\n\nOne two");
}

const BOOK: &str = "Manuscripts/Sea.md";
const PLAN: &str = "Outlines/Plan.md";
const ONE: &str = "Texts/First.md";
const TWO: &str = "Texts/Second.md";
const PERSON: &str = "Wiki/People/Mira.md";
const PORT: &str = "Wiki/Places/Harbour.md";

fn story(files: &Path, path: &str) -> Arc<FakeProvider> {
    let provider = Arc::new(FakeProvider::default());
    provider.docs.lock().unwrap().extend([
        (BOOK.into(), "# Sea\n\n<!-- twome: manuscript -->\n<!-- twome: chapter list -->\noutline = [[Plan]]\n\n## Chapters\n\n- [[First]]\n- [[Second]]\n".into()),
        (PLAN.into(), "# Plan\n\n- Crossing\n  - Landfall [[First]] <!-- twome: row landing -->\n    The stone.\n  - Night watch [[Second]]\n".into()),
        (ONE.into(), "# First\n\n".into()),
        (TWO.into(), "# Second\n\nThe Keeper arrives.".into()),
        (PERSON.into(), "# Mira\n\n*Also known as: The Keeper*\n*Tags: guide*\n\n- **Home** : [[Harbour]]\n\nA sailor.".into()),
        (PORT.into(), "# Harbour\n\nOn the coast.".into()),
        (".twome/First.md".into(), "never index me".into()),
        ("photo.png".into(), "skip".into()),
    ]);
    let mut library = Library::default();
    let id = library.link(files, "tree".into(), "Story".into()).unwrap();
    library.current = Location::Overview {
        id,
        path: path.into(),
    };
    library.save(&files.join("config")).unwrap();
    provider
}

fn open_story(
    cx: &mut TestAppContext,
    files: &Path,
    provider: &Arc<FakeProvider>,
) -> gpui::WindowHandle<Workspace> {
    let window = cx.open_window(size(px(360.), px(640.)), |window, cx| {
        Workspace::mobile(files.to_owned(), provider.clone(), window, cx)
    });
    cx.run_until_parked();
    window
}

fn tap(app: &mut VisualTestContext, selector: &'static str) {
    let bounds = app
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    app.simulate_click(bounds.center(), gpui::Modifiers::default());
}

#[gpui::test]
fn a_swipe_over_live_text_scrolls_the_page_with_and_without_focus(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), ONE);
    provider.docs.lock().unwrap().insert(
        ONE.into(),
        "The light moved across the water.\n\n".repeat(80),
    );
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    let scroll = handle
        .update(cx, |view, _, _| view.panes[0].scroll.clone())
        .unwrap();
    for focused in [true, false] {
        if !focused {
            handle
                .update(cx, |view, window, cx| view.finish_editing(window, cx))
                .unwrap();
            cx.run_until_parked();
        }
        let position = scroll.bounds().center();
        assert!(
            app.debug_bounds("visual-markdown-editor")
                .unwrap()
                .contains(&position)
        );
        let before = scroll.offset().y;
        app.simulate_mouse_move(position, None, gpui::Modifiers::default());
        app.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -px(120.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(scroll.offset().y < before, "focused = {focused}");
    }
}

#[gpui::test]
fn tapping_chapters_edits_in_place_and_only_saves_the_active_draft(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let manuscript = provider.read("", Path::new(BOOK)).unwrap();
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    tap(&mut app, "manuscript-start-First");
    cx.run_until_parked();
    assert!(app.debug_bounds("visual-markdown-editor").is_some());
    assert!(app.debug_bounds("click-to-edit").is_some());
    cx.simulate_input(handle.into(), "Tide");
    tap(&mut app, "click-to-edit");
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert_eq!(view.manuscript_editor(0).unwrap().path, Path::new(TWO));
            assert_eq!(view.panes[0].editors.len(), 1);
            assert_eq!(view.phone().library.trail.len(), 1);
            assert_eq!(view.phone().working.as_ref().unwrap().path, Path::new(TWO));
        })
        .unwrap();
    assert_eq!(
        provider.read("", Path::new(ONE)).unwrap(),
        "# First\n\nTide"
    );
    assert_eq!(provider.read("", Path::new(BOOK)).unwrap(), manuscript);
}

#[gpui::test]
fn manuscript_search_and_outline_actions_use_the_shared_controls(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    assert!(app.debug_bounds("click-to-edit").is_some());
    tap(&mut app, "open-chapters");
    tap(&mut app, "find-chapter-0");
    cx.simulate_input(handle.into(), "2");
    assert!(app.debug_bounds("jump-to-manuscript-chapter-0-0").is_none());
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].editor().unwrap().path, Path::new(TWO));
            assert!(!view.vault.as_ref().unwrap().root.join(ONE).exists());
            view.go_mobile(Destination::Contents, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(app.debug_bounds("chapter-list-0").is_some());
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, PLAN.into(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    tap(&mut app, "outline-actions-0");
    assert!(
        app.debug_bounds("context-menu/action/New chapter for this section")
            .is_some()
    );
    assert!(
        app.debug_bounds("context-menu/action/Attach existing chapter")
            .is_some()
    );
    tap(&mut app, "context-menu/action/Add subsection");
    cx.simulate_input(handle.into(), "Foam");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    assert!(
        provider
            .read("", Path::new(PLAN))
            .unwrap()
            .contains("  - Foam")
    );
    tap(&mut app, "outline-actions-1");
    tap(&mut app, "context-menu/action/Move section down");
    cx.run_until_parked();
    let plan = provider.read("", Path::new(PLAN)).unwrap();
    assert!(plan.contains(
        "Night watch [[Second]]\n  - Landfall [[First]] <!-- twome: row landing -->\n    The stone."
    ));
    tap(&mut app, "outline-chapter-2-0");
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].editor().unwrap().path, Path::new(ONE));
            assert!(view.phone().chapter.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn linked_and_standalone_lists_can_attach_an_existing_chapter(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let book = provider.read("", Path::new(BOOK)).unwrap();
    let plan = provider.read("", Path::new(PLAN)).unwrap();
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, _, _| assert!(view.can_attach_chapter(0)))
        .unwrap();
    provider
        .write(
            "",
            Path::new(BOOK),
            Some(&book),
            "# Sea\n\n<!-- twome: manuscript -->\n<!-- twome: chapter list -->\n\n## Chapters\n",
        )
        .unwrap();
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            assert!(view.can_attach_chapter(0));
            view.show_form(0, Form::Attach(None), window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "First");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    let saved = provider.read("", Path::new(BOOK)).unwrap();
    handle
        .update(cx, |view, _, _| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(saved, vault.entries[Path::new(BOOK)].text);
            let chapters = vault.chapters(Path::new(BOOK));
            assert_eq!(chapters.len(), 1, "{saved}");
            assert_eq!(chapters[0].path.as_deref(), Some(Path::new(ONE)));
            assert!(!vault.root.join(ONE).exists());
        })
        .unwrap();
    assert_eq!(provider.read("", Path::new(PLAN)).unwrap(), plan);
}

#[gpui::test]
fn chapters_wait_for_writes_and_restore_the_manuscript_after_restart(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.entries.len(), 6);
            assert!(view.panes[0].editor().is_none());
            assert_eq!(vault.outline(Path::new(BOOK)), Some(PLAN.into()));
            assert!(!vault.root.join(ONE).exists());
            let target = vault.chapters(Path::new(BOOK))[0].path.clone().unwrap();
            view.follow_mobile(target, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), "Ocean");
    handle
        .update(cx, |view, window, cx| {
            let next = view.phone().chapter.as_ref().unwrap().next.clone().unwrap();
            view.go_mobile(Destination::Chapter(next), window, cx);
            assert!(matches!(
                view.phone().after_save,
                Some(Destination::Chapter(_))
            ));
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        provider.read("", Path::new(ONE)).unwrap(),
        "# First\n\nOcean"
    );
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert_eq!(view.manuscript_editor(0).unwrap().path, Path::new(TWO));
            assert_eq!(view.phone().chapter.as_ref().unwrap().number, 2);
            view.mobile_back(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert!(view.phone().library.trail.is_empty());
            view.reorder_chapter(0, 0, 1, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(
        provider
            .read("", Path::new(BOOK))
            .unwrap()
            .ends_with("- [[Second]]\n- [[First]]\n")
    );
}

#[gpui::test]
fn outline_edits_preserve_links_and_conflicts_block_navigation(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PLAN);
    let handle = open_story(cx, files.path(), &provider);
    for (field, text) in [
        (Form::OutlineTitle(1), "Shore"),
        (Form::OutlineNote(1), "Find it.\nBring it."),
        (Form::OutlineAdd(Some(0)), "Dawn"),
    ] {
        submit_field(cx, handle, field, text);
    }
    assert!(
        provider
            .read("", Path::new(ONE))
            .unwrap()
            .contains("<!-- twome: title Shore -->")
    );
    let saved = provider.read("", Path::new(PLAN)).unwrap();
    assert!(
        saved.contains(
            "  - Shore [[First]] <!-- twome: row landing -->\n    Find it.\n    Bring it."
        ),
        "{saved}"
    );
    assert!(saved.contains("  - Dawn"));
    provider
        .write("", Path::new(PLAN), Some(&saved), "desktop")
        .unwrap();
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::OutlineTitle(0), window, cx);
            view.form_input
                .update(cx, |f, cx| f.set_text("Phone edit", window, cx));
            view.submit_form(window, cx);
            view.follow_mobile(ONE.into(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert!(view.phone().sync_error.is_some());
            assert!(view.phone().after_save.is_none());
            assert_eq!(view.panes[0].document(), Some(Path::new(PLAN)));
            assert!(
                view.vault.as_ref().unwrap().entries[Path::new(PLAN)]
                    .text
                    .contains("Phone edit")
            );
        })
        .unwrap();
    assert_eq!(provider.read("", Path::new(PLAN)).unwrap(), "desktop");
}

#[gpui::test]
fn restored_wiki_references_load_in_background_and_body_edits_preserve_metadata(
    cx: &mut TestAppContext,
) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), TWO);
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            assert!(view.phone().indexed);
            assert!(!view.phone().links_open);
            assert_eq!(
                view.vault
                    .as_ref()
                    .unwrap()
                    .editor_references(Path::new(TWO), "The Keeper arrives.")[0]
                    .target,
                Path::new(PERSON)
            );
            view.go_mobile(Destination::Links, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert!(view.phone().links_open);
            let vault = view.vault.as_ref().unwrap();
            let target = &vault
                .editor_references(Path::new(TWO), &vault.entries[Path::new(TWO)].text)[0]
                .target;
            assert_eq!(target, Path::new(PERSON));
            view.follow_mobile(target.clone(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(
                vault.wiki_fact_target(Path::new(PERSON), "[[Harbour]]"),
                Some(PORT.into())
            );
            view.show_form(0, Form::WikiTags, window, cx);
            view.form_input
                .update(cx, |f, cx| f.set_text("sailor, guide", window, cx));
            view.submit_form(window, cx);
            view.go_mobile(Destination::Edit, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), "At sea. ");
    handle
        .update(cx, |view, window, cx| view.mobile_back(window, cx))
        .unwrap();
    cx.run_until_parked();
    let saved = provider.read("", Path::new(PERSON)).unwrap();
    for field in [
        "*Tags: sailor, guide*",
        "*Also known as: The Keeper*",
        "- **Home** : [[Harbour]]",
        "At sea. A sailor.",
    ] {
        assert_eq!(saved.matches(field).count(), 1, "{saved}");
    }
    handle
        .update(cx, |view, _, _| {
            assert!(matches!(
                view.phone().library.current,
                Location::Overview { .. }
            ));
            assert_eq!(view.panes[0].document(), Some(Path::new(PERSON)));
        })
        .unwrap();
}

#[test]
fn opening_an_indexed_file_reuses_references_but_observes_external_changes() {
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let library = Library::load(&files.path().join("config")).unwrap();
    let folder = library.folder(1).unwrap();
    let file = WorkingFile::new(files.path(), folder, ONE.into()).unwrap();
    let cancel = AtomicBool::new(false);
    let open = |vault: &mut Vault| {
        assert!(!file.open(provider.as_ref(), None).unwrap());
        file.index(provider.as_ref(), Scan::Reuse, &cancel)
            .unwrap()
            .apply(vault);
    };
    fs::create_dir_all(&file.root).unwrap();
    let mut vault = Vault::empty(&file.root).unwrap();
    mobile_storage::Documents::scan(provider.as_ref(), &folder.tree, None, &cancel)
        .unwrap()
        .apply(&mut vault);
    let revision = vault.reference_revision.clone();
    open(&mut vault);
    assert!(std::rc::Rc::ptr_eq(&revision, &vault.reference_revision));

    let synced = "# First\n\nRevised on the desktop.";
    provider
        .docs
        .lock()
        .unwrap()
        .insert(ONE.into(), synced.into());
    open(&mut vault);
    assert_eq!(vault.entries[Path::new(ONE)].text, synced);
    assert_eq!(fs::read_to_string(file.root.join(ONE)).unwrap(), synced);
}

#[test]
fn link_index_skips_stale_cache_and_never_touches_unpublished_work() {
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let library = Library::load(&files.path().join("config")).unwrap();
    let work = |path: &str| {
        WorkingFile::new(files.path(), library.folder(1).unwrap(), path.into()).unwrap()
    };
    let first = work(ONE);
    let second = work(TWO);
    let book = work(BOOK);
    for file in [&first, &second, &book] {
        assert!(!file.open(provider.as_ref(), None).unwrap());
    }
    provider.docs.lock().unwrap().remove(Path::new(ONE));
    fs::write(second.root.join(TWO), "unpublished").unwrap();
    let cancel = AtomicBool::new(true);
    assert!(book.index(provider.as_ref(), Scan::Auto, &cancel).is_err());
    cancel.store(false, Ordering::Relaxed);
    let docs = book.index(provider.as_ref(), Scan::Auto, &cancel).unwrap();
    assert!(!docs.entries.contains_key(Path::new(ONE)));
    assert_eq!(
        docs.entries[Path::new(TWO)].text,
        provider.read("", Path::new(TWO)).unwrap()
    );
    assert_eq!(
        fs::read_to_string(second.root.join(TWO)).unwrap(),
        "unpublished"
    );
    assert!(second.open(provider.as_ref(), None).unwrap());
}

#[gpui::test]
fn long_press_formats_a_word_and_clipboard_actions_respect_the_hidden_title(
    cx: &mut TestAppContext,
) {
    use super::writing::Tool;
    use crate::actions::Action;
    use gpui::{AppContext, InputEvent as _, TouchEvent, TouchId, TouchPhase};

    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let (handle, _) = open_local_draft(cx, files.path());
    cx.simulate_input(handle.into(), "The quiet shore");
    cx.run_until_parked();
    let position = handle
        .update(cx, |view, _, _| {
            let editor = view.panes[0].editor().unwrap();
            editor
                .visual
                .caret("# Draft\n\nThe qu".len())
                .unwrap()
                .center()
        })
        .unwrap();
    let touch = |cx: &mut TestAppContext, phase| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.dispatch_event(
                TouchEvent {
                    id: TouchId(1),
                    phase,
                    position,
                    predicted_position: None,
                    force: None,
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
    };
    touch(cx, TouchPhase::Started);
    cx.dispatcher.advance_clock(
        gpui::GestureTuning::default().long_press_duration + std::time::Duration::from_millis(1),
    );
    cx.run_until_parked();
    touch(cx, TouchPhase::Ended);
    handle
        .update(cx, |view, window, cx| {
            assert!(view.phone().edit_tools);
            let input = view.panes[0].editor().unwrap().input.clone();
            let field = input.read(cx);
            assert_eq!(&field.text()[field.selection()], "quiet");
            view.use_tool(Tool::Style(Action::Bold), window, cx);
            assert_eq!(input.read(cx).text(), "# Draft\n\nThe **quiet** shore");
            view.use_tool(Tool::All, window, cx);
            view.use_tool(Tool::Cut, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "backspace");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(
                view.panes[0].editor().unwrap().input.read(cx).text(),
                "# Draft\n\n"
            );
            view.use_tool(Tool::Paste, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let field = view.panes[0].editor().unwrap().input.read(cx);
            assert_eq!(field.text(), "# Draft\n\nThe **quiet** shore");
            assert!(field.focus().is_focused(window));
        })
        .unwrap();
}

#[gpui::test]
fn link_search_keeps_the_selected_label_and_returns_to_the_editor(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), TWO);
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            let start = "# Second\n\nThe ".len();
            view.panes[0]
                .editor()
                .unwrap()
                .input
                .update(cx, |field, cx| {
                    field.select(start..start + "Keeper".len(), cx)
                });
            view.go_mobile(Destination::Links, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::InsertLink, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), "Harbour");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert!(!view.phone().links_open);
            let field = view.panes[0].editor().unwrap().input.read(cx);
            assert!(field.focus().is_focused(window));
            assert_eq!(field.text(), "# Second\n\nThe [[Harbour|Keeper]] arrives.");
            view.finish_editing(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        provider.read("", Path::new(TWO)).unwrap(),
        "# Second\n\nThe [[Harbour|Keeper]] arrives."
    );
}

#[gpui::test]
fn editor_keys_continue_a_list_and_only_delete_the_selection(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let (handle, _) = open_local_draft(cx, files.path());
    cx.simulate_input(handle.into(), "- First");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Second");
    cx.simulate_keystrokes(handle.into(), "enter enter");
    cx.simulate_input(handle.into(), "The quiet shore");
    handle
        .update(cx, |view, _, cx| {
            let input = &view.panes[0].editor().unwrap().input;
            let text = input.read(cx).text();
            assert_eq!(text, "# Draft\n\n- First\n- Second\nThe quiet shore");
            let at = text.find("quiet").unwrap();
            input.update(cx, |field, cx| field.select(at..at + "quiet".len(), cx));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "backspace");
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(
                view.panes[0].editor().unwrap().input.read(cx).text(),
                "# Draft\n\n- First\n- Second\nThe  shore"
            );
        })
        .unwrap();
}

fn story_home(files: &Path) -> Arc<FakeProvider> {
    let provider = story(files, BOOK);
    let config = files.join("config");
    let mut library = Library::load(&config).unwrap();
    library.current = Location::Home { id: 1 };
    library.save(&config).unwrap();
    provider
}

#[gpui::test]
fn vault_home_uses_desktop_collections_history_and_command_panel(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(
                view.catalog(vault, true)
                    .collections
                    .iter()
                    .map(|c| c.paths.len())
                    .collect::<Vec<_>>(),
                [1, 1, 1, 2]
            );
            assert!(!vault.root.join(TWO).exists());
            window.activate_window();
            window.focus(&view.focus, cx);
        })
        .unwrap();
    // Without an external keyboard, hardware shortcuts are ignored on mobile.
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    handle
        .update(cx, |view, _, _| {
            assert!(view.form.is_none());
        })
        .unwrap();
    provider.hardware_keyboard.store(true, Ordering::Relaxed);
    cx.simulate_keystrokes(handle.into(), "ctrl-space down");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::Commands)));
            assert_eq!(view.search_panel.selected, 1);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Texts/Second.md");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(TWO)));
            assert!(view.form.is_none());
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Prologue. ");
    handle
        .update(cx, |view, window, cx| view.find_mobile(window, cx))
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), ">go to vault home");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    assert!(
        provider
            .read("", Path::new(TWO))
            .unwrap()
            .contains("Prologue.")
    );
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.phone().library.current, Location::Home { id: 1 });
            assert!(view.phone().working.is_none());
            assert_eq!(
                view.active_vault_history().unwrap().recent_documents()[0],
                Path::new(TWO)
            );
        })
        .unwrap();
    let reopened = open_story(cx, files.path(), &provider);
    reopened
        .update(cx, |view, window, cx| {
            let recent = view.active_vault_history().unwrap().recent_documents();
            assert_eq!(recent[0], Path::new(TWO));
            view.open_link(0, recent[0].clone(), false, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    reopened
        .update(cx, |view, _, cx| {
            let editor = view.panes[0].editor().unwrap();
            assert_eq!(editor.path, Path::new(TWO));
            assert_eq!(
                editor.input.read(cx).cursor(),
                "# Second\n\nPrologue. ".len()
            );
        })
        .unwrap();
}

#[gpui::test]
fn mobile_commands_prioritize_selected_text_and_open_provider_files(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(TWO.into(), window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let start = "# Second\n\nThe ".len();
            view.panes[0]
                .editor()
                .unwrap()
                .input
                .update(cx, |field, cx| field.select(start..start + 6, cx));
            view.find_mobile(window, cx);
            assert!(view.search_panel.has_selection);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), ">bold");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, window, cx| view.find_mobile(window, cx))
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), "Mira");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    assert_eq!(
        provider.read("", Path::new(TWO)).unwrap(),
        "# Second\n\nThe **Keeper** arrives."
    );
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(PERSON)));
            view.mobile_back(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(TWO)))
        })
        .unwrap();
}

#[gpui::test]
fn continue_writing_resumes_the_chapter_and_its_cursor(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    for path in [BOOK, TWO] {
        handle
            .update(cx, |view, window, cx| {
                view.follow_mobile(path.into(), window, cx)
            })
            .unwrap();
        cx.run_until_parked();
    }
    cx.simulate_input(handle.into(), "Ocean ");
    handle
        .update(cx, |view, window, cx| {
            view.go_mobile(Destination::Home, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let history = view.active_vault_history().unwrap();
            assert_eq!(history.recent_documents()[0], Path::new(BOOK));
            assert_eq!(
                history.cursor(Path::new(BOOK)).unwrap().editor,
                Path::new(TWO)
            );
            view.show_mobile_library(window, cx);
        })
        .unwrap();
    // Android can provide a second spelling of the app data directory.
    let reopened = open_story(cx, &files.path().join("config/.."), &provider);
    reopened
        .update(cx, |view, window, cx| {
            let id = view.last_mobile_vault().unwrap();
            view.load_mobile_home(id, HomeStart::Resume, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    reopened
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().chapter.as_ref().unwrap().number, 2);
            let editor = view.panes[0].editor().unwrap();
            assert_eq!(editor.path, Path::new(TWO));
            assert_eq!(editor.input.read(cx).cursor(), "# Second\n\nOcean ".len());
            view.mobile_back(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    reopened
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            view.mobile_back(window, cx);
            assert_eq!(view.phone().library.current, Location::Home { id: 1 });
            view.resume_mobile(Path::new(BOOK), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    reopened
        .update(cx, |view, _, _| {
            assert_eq!(view.phone().chapter.as_ref().unwrap().number, 2);
        })
        .unwrap();
}

#[gpui::test]
fn revoked_grants_leave_the_library_available_for_reopening(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    provider.denied.store(true, Ordering::Relaxed);
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().library.current, Location::Library);
            assert!(view.vault.is_none());
            assert!(view.status.as_ref().unwrap().contains("permission revoked"));
            provider.denied.store(false, Ordering::Relaxed);
            view.load_mobile_home(1, HomeStart::Overview, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.phone().library.current, Location::Home { id: 1 });
            assert!(
                view.vault
                    .as_ref()
                    .unwrap()
                    .entries
                    .contains_key(Path::new(BOOK))
            );
        })
        .unwrap();
}

#[gpui::test]
fn new_wiki_entries_use_the_chosen_folder_and_shared_template(cx: &mut TestAppContext) {
    use crate::actions::Action;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let path = Path::new("Wikis/Islands");
    provider
        .docs
        .lock()
        .unwrap()
        .insert(path.join("Map.md"), "# Map".into());
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            assert!(!view.action_available(0, &Action::NewEntry));
            view.navigate(0, Page::Wiki(path.into()), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert!(view.action_available(0, &Action::NewEntry));
            view.run_action(0, Action::NewEntry, window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Harbor");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    assert_eq!(
        provider.read("", &path.join("Harbor.md")).unwrap(),
        crate::templates::builtin(Kind::Wiki).start("Harbor")
    );
}

fn submit_field(
    cx: &mut TestAppContext,
    handle: gpui::WindowHandle<Workspace>,
    form: Form,
    value: &str,
) {
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, form, window, cx);
            view.form_input
                .update(cx, |field, cx| field.set_text(value, window, cx));
            view.submit_form(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert!(
                view.form.is_none(),
                "{:?} {:?} {:?}",
                view.form,
                view.form_error,
                view.status
            );
            assert!(view.phone().sync_error.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn linked_creation_and_split_keep_the_book_and_outline_in_sync(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    submit_field(cx, handle, Form::NewChapter, "Sunrise");
    cx.simulate_input(handle.into(), "The ship sails.");
    cx.simulate_keystrokes(handle.into(), "left left left left left left");
    let sunrise = Path::new("Texts/Sunrise.md");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.manuscript_editor(0).unwrap().path, sunrise);
            assert!(view.action_available(0, &crate::actions::Action::SplitChapter));
            view.split_current_chapter(0, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            let vault = view.vault.as_ref().unwrap();
            let chapter = &view.manuscript_editor(0).unwrap().path;
            assert_ne!(chapter, sunrise, "{:?}", view.status);
            assert_eq!(provider.read("", chapter).unwrap(), "sails.");
            assert!(provider.read("", sunrise).unwrap().ends_with("The ship "));
            assert_eq!(vault.chapters(Path::new(BOOK)).len(), 4);
            for path in [BOOK, PLAN] {
                let source = provider.read("", Path::new(path)).unwrap();
                assert!(source.contains("Sunrise"), "{source}");
                assert_eq!(source, vault.entries[Path::new(path)].text);
            }
            assert!(vault.outline_chapters(Path::new(PLAN)).contains(chapter));
        })
        .unwrap();
    let split = handle
        .update(cx, |view, window, cx| {
            let path = view.manuscript_editor(0).unwrap().path.clone();
            assert!(view.step_chapter_history(0, false, window, cx));
            path
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(
                view.manuscript_editor(0).unwrap().path,
                sunrise,
                "{:?}",
                view.status
            );
            assert!(
                provider
                    .read("", sunrise)
                    .unwrap()
                    .ends_with("The ship sails.")
            );
            assert!(provider.read("", &split).is_err());
            assert!(
                !view
                    .vault
                    .as_ref()
                    .unwrap()
                    .outline_chapters(Path::new(PLAN))
                    .contains(&split)
            );
            assert!(view.step_chapter_history(0, true, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(
                view.manuscript_editor(0).unwrap().path,
                split,
                "{:?}",
                view.status
            );
            assert_eq!(provider.read("", &split).unwrap(), "sails.");
            assert!(
                view.vault
                    .as_ref()
                    .unwrap()
                    .outline_chapters(Path::new(PLAN))
                    .contains(&split)
            );
        })
        .unwrap();
}

#[gpui::test]
fn new_draft_from_outline_and_move_rewrite_the_linked_files(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PLAN);
    let handle = open_story(cx, files.path(), &provider);
    submit_field(cx, handle, Form::NewOutlineChapter(1), "Harbour lights");
    submit_field(cx, handle, Form::MoveFiles, ".");
    let moved = Path::new("Harbour lights.md");
    assert!(
        provider
            .read("", Path::new("Texts/Harbour lights.md"))
            .is_err()
    );
    cx.simulate_input(handle.into(), "It was dark.");
    handle
        .update(cx, |view, window, cx| view.finish_editing(window, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(provider.read("", moved).unwrap().ends_with("It was dark."));
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, _, _| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(view.mobile_editor_path(), Some(moved));
            assert!(
                vault
                    .outline_chapters(Path::new(PLAN))
                    .contains(&moved.to_owned())
            );
            assert!(
                vault
                    .chapters(Path::new(BOOK))
                    .iter()
                    .any(|ch| ch.path.as_deref() == Some(moved))
            );
        })
        .unwrap();
}

#[gpui::test]
fn duplicate_makes_independent_chapters_and_preserves_originals(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    let original = provider.read("", Path::new(TWO)).unwrap();
    submit_field(cx, handle, Form::DuplicateManuscript, "Another sea");
    handle
        .update(cx, |view, _, _| {
            let vault = view.vault.as_ref().unwrap();
            let book = view.panes[0].document().unwrap();
            assert_ne!(book, Path::new(BOOK));
            let chapters = vault.chapters(book);
            assert_eq!(chapters.len(), 2);
            let copy = chapters[1].path.as_ref().unwrap();
            assert_ne!(copy, Path::new(TWO));
            assert!(provider.read("", copy).unwrap().ends_with(&original));
            assert_eq!(
                vault.entries[copy].title,
                vault.entries[Path::new(TWO)].title
            );
        })
        .unwrap();
    assert_eq!(provider.read("", Path::new(TWO)).unwrap(), original);
}

#[gpui::test]
fn failed_linked_writes_roll_back_new_chapters_and_earlier_writes(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    let originals = provider.docs.lock().unwrap().clone();
    *provider.fail_write.lock().unwrap() = Some(PLAN.into());
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::NewChapter, window, cx);
            view.form_input
                .update(cx, |field, cx| field.set_text("Storm", window, cx));
            view.submit_form(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert!(view.form_error.as_ref().unwrap().contains("out of space"));
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert_eq!(view.vault.as_ref().unwrap().entries.len(), 6);
        })
        .unwrap();
    assert_eq!(*provider.docs.lock().unwrap(), originals);
    *provider.fail_write.lock().unwrap() = None;
    handle
        .update(cx, |view, window, cx| view.submit_form(window, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(provider.read("", Path::new("Texts/Storm.md")).is_ok());
}

#[gpui::test]
fn settings_shelves_and_project_navigation_use_shared_components(cx: &mut TestAppContext) {
    use crate::actions::Action;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, Action::Settings, window, cx)
        })
        .unwrap();
    tap(&mut app, "settings-appearance");
    assert!(app.debug_bounds("settings-shortcuts").is_none());
    provider.hardware_keyboard.store(true, Ordering::Relaxed);
    handle
        .update(cx, |view, _, cx| view.sync_hardware_keyboard(cx))
        .unwrap();
    app.run_until_parked();
    tap(&mut app, "settings-shortcuts");
    tap(&mut app, "settings-writing");
    handle
        .update(cx, |view, window, cx| {
            view.mobile_back(window, cx);
            view.run_action(0, Action::Sidebar, window, cx);
        })
        .unwrap();
    assert!(app.debug_bounds("project-sidebar").is_some());
    handle
        .update(cx, |view, window, cx| {
            view.mobile_back(window, cx);
            view.mobile_back(window, cx);
            view.create_shelf(window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Fiction");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    assert_eq!(
        crate::config::Session::load(&files.path().join("config"))
            .unwrap()
            .shelves[1]
            .name,
        "Fiction"
    );
}

#[gpui::test]
fn phone_split_waits_for_edits_and_restores_each_history(cx: &mut TestAppContext) {
    use crate::actions::Action;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(ONE.into(), window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), "North.");
    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, Action::Split, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    assert!(app.debug_bounds("split-picker").is_some());
    tap(&mut app, "split-file/Outlines/Plan.md");
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(PLAN)));
            assert!(view.mobile_split());
            view.run_action(0, Action::Swap, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.mobile_editor_path(), Some(Path::new(ONE)));
            view.mobile_back(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert!(view.action_available(0, &Action::Forward));
            view.run_action(0, Action::Forward, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.mobile_editor_path(), Some(Path::new(ONE)))
        })
        .unwrap();
    assert!(
        provider
            .read("", Path::new(ONE))
            .unwrap()
            .ends_with("North.")
    );
}

#[gpui::test]
fn wiki_cover_is_written_into_the_provider_before_markdown_references_it(cx: &mut TestAppContext) {
    use std::io::Cursor;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PERSON);
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(5, 5)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    *provider.picture.lock().unwrap() = Some(png.into_inner());
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    tap(&mut app, "wiki-add-cover");
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            let path = view
                .vault
                .as_ref()
                .unwrap()
                .wiki_cover_path(Path::new(PERSON))
                .unwrap_or_else(|| panic!("{:?}", view.status));
            assert!(provider.images.lock().unwrap().contains_key(&path));
            assert!(
                provider
                    .read("", Path::new(PERSON))
                    .unwrap()
                    .contains("twome:cover")
            );
        })
        .unwrap();
    tap(&mut app, "image-control");
    assert!(
        app.debug_bounds("context-menu/action/Copy vault path")
            .is_some()
    );
    assert!(
        app.debug_bounds("context-menu/action/Open original")
            .is_none()
    );
    tap(&mut app, "context-menu/action/Open image");
    assert!(app.debug_bounds("image-preview").is_some());
    handle
        .update(cx, |view, window, cx| view.mobile_back(window, cx))
        .unwrap();
    cx.run_until_parked();
    tap(&mut app, "image-control");
    tap(&mut app, "context-menu/action/Remove cover");
    cx.run_until_parked();
    assert!(
        !provider
            .read("", Path::new(PERSON))
            .unwrap()
            .contains("twome:cover")
    );
    assert!(app.debug_bounds("image-control").is_none());
}

#[gpui::test]
fn rendered_wiki_edits_save_tasks_and_image_changes_with_metadata(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PERSON);
    provider.docs.lock().unwrap().insert(
        PERSON.into(),
        "# Mira\n\n*Tags: guide*\n\n- [ ] Leave\n\n![Map](../../Attachments/map.png)\n".into(),
    );
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    tap(&mut app, "markdown-task-3");
    cx.run_until_parked();
    let saved = || provider.read("", Path::new(PERSON)).unwrap();
    assert!(saved().contains("- [x] Leave"), "{}", saved());
    tap(&mut app, "image-control");
    tap(&mut app, "context-menu/action/Edit alt text");
    cx.simulate_input(handle.into(), "Sea route");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.run_until_parked();
    assert!(saved().contains("![Sea route]"), "{}", saved());
    tap(&mut app, "image-control");
    tap(&mut app, "context-menu/action/Remove image");
    cx.run_until_parked();
    let contents = saved();
    assert!(contents.contains("*Tags: guide*"));
    assert!(contents.contains("- [x] Leave"));
    assert!(!contents.contains("map.png"));
}

#[gpui::test]
fn wiki_category_fields_survive_reopening_and_seed_new_entries(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PERSON);
    let folder = Path::new("Wiki/People");
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            view.browse_mobile(1, folder.into(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    submit_field(cx, handle, Form::CategoryDescription, "The crew");
    submit_field(cx, handle, Form::CategoryFact, "Rank");
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, _, _| {
            let category = view.vault.as_ref().unwrap().wiki_category(folder).unwrap();
            assert_eq!(category.description, "The crew");
            assert_eq!(category.facts, ["Rank"]);
            assert!(
                view.phone()
                    .items
                    .iter()
                    .all(|item| !item.name.starts_with('.'))
            );
        })
        .unwrap();
    submit_field(cx, handle, Form::new_document(Kind::Wiki), "Ana");
    assert!(
        provider
            .read("", &folder.join("Ana.md"))
            .unwrap()
            .contains("**Rank**")
    );
}

#[gpui::test]
fn trash_keeps_hidden_contents_and_blocks_unsaved_drafts(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), ONE);
    let handle = open_story(cx, files.path(), &provider);
    let linked = handle
        .update(cx, |view, window, cx| {
            view.browse_mobile(1, PathBuf::new(), window, cx);
            view.phone().library.folder(1).unwrap().clone()
        })
        .unwrap();
    cx.run_until_parked();
    let local = linked.root(files.path()).join(ONE);
    let original = fs::read(&local).unwrap();
    fs::write(&local, "Unsaved prose").unwrap();
    let path = Path::new("Texts");
    assert!(mobile_storage::trash(provider.as_ref(), files.path(), &linked, path, &[]).is_err());
    assert_eq!(fs::read_to_string(&local).unwrap(), "Unsaved prose");
    fs::write(&local, original).unwrap();
    provider
        .docs
        .lock()
        .unwrap()
        .insert("Texts/.notes".into(), "Keep me".into());
    handle
        .update(cx, |view, window, cx| {
            view.confirm_delete_item(0, path, true, window, cx);
            view.submit_form(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(provider.read("", Path::new(ONE)).is_err());
    assert_eq!(
        provider
            .read("", Path::new(".twome/trash/test/Texts/.notes"))
            .unwrap(),
        "Keep me"
    );
    handle
        .update(cx, |view, _, _| {
            assert!(
                !view
                    .vault
                    .as_ref()
                    .unwrap()
                    .entries
                    .contains_key(Path::new(TWO))
            );
        })
        .unwrap();
}

#[gpui::test]
fn shared_device_records_merge_goals_and_recent_files_without_writing_peers(
    cx: &mut TestAppContext,
) {
    cx.update(contwr::init_for_tests);
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let provider = story(first.path(), BOOK);
    let first_window = open_story(cx, first.path(), &provider);
    submit_field(cx, first_window, Form::DailyGoal, "700");
    let id = crate::config::device_id(&first.path().join("config")).unwrap();
    let path = PathBuf::from(format!(".twome/{id}.toml"));
    let first_record = provider.read("", &path).unwrap();
    let _ = story_home(second.path());
    let second_window = open_story(cx, second.path(), &provider);
    second_window
        .update(cx, |view, _, _| {
            let history = view.active_vault_history().unwrap();
            assert_eq!(history.daily_goal(), Some(700));
            assert!(history.recent_documents().contains(&PathBuf::from(BOOK)));
        })
        .unwrap();
    submit_field(cx, second_window, Form::DailyGoal, "1200");
    assert_eq!(provider.read("", &path).unwrap(), first_record);
    first_window
        .update(cx, |view, window, cx| {
            view.go_mobile(Destination::Refresh, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    first_window
        .update(cx, |view, _, _| {
            assert_eq!(
                view.active_vault_history().unwrap().daily_goal(),
                Some(1200)
            );
        })
        .unwrap();
}

#[gpui::test]
fn empty_chapter_backspace_is_undoable_and_keeps_the_file(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    let original = provider.read("", Path::new(BOOK)).unwrap();
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(ONE.into(), window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "backspace");
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(
                view.mobile_editor_path(),
                Some(Path::new(TWO)),
                "{:?}",
                view.status
            );
            assert_eq!(provider.read("", Path::new(ONE)).unwrap(), "# First\n\n");
            assert!(
                !provider
                    .read("", Path::new(BOOK))
                    .unwrap()
                    .contains("[[First]]")
            );
            assert!(view.step_chapter_history(0, false, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.read("", Path::new(BOOK)).unwrap(), original);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.mobile_editor_path(), Some(Path::new(ONE)))
        })
        .unwrap();
}

#[gpui::test]
fn tablet_shows_both_documents_and_switches_writer_after_saving(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = cx.open_window(size(px(1080.), px(720.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    cx.run_until_parked();
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.mobile_beside(TWO.into(), window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    let bounds = app.debug_bounds("mobile-other-pane").unwrap();
    assert!(bounds.center().x < px(540.));
    cx.simulate_input(handle.into(), "Revised ");
    tap(&mut app, "mobile-other-pane");
    cx.run_until_parked();
    assert!(app.debug_bounds("mobile-other-pane").unwrap().center().x > px(540.));
    assert!(
        provider
            .read("", Path::new(TWO))
            .unwrap()
            .contains("Revised ")
    );
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert_eq!(view.panes[1].document(), Some(Path::new(TWO)));
            view.go_mobile(Destination::Split, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(app.debug_bounds("mobile-other-pane").is_none());
}

#[gpui::test]
fn template_import_validates_before_replacing_and_creates_a_bound_document(
    cx: &mut TestAppContext,
) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    provider.docs.lock().unwrap().extend([
        (
            PathBuf::from("plugin.toml"),
            include_str!("../../../examples/plugins/character-sheet/plugin.toml").into(),
        ),
        (
            PathBuf::from("starter.md"),
            include_str!("../../../examples/plugins/character-sheet/starter.md").into(),
        ),
        (
            PathBuf::from("style.toml"),
            include_str!("../../../examples/plugins/character-sheet/style.toml").into(),
        ),
    ]);
    *provider.selection.lock().unwrap() = Some(("template".into(), "character-sheet".into()));
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::Settings, window, cx);
            view.import_mobile_template(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let key = handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().library.folders.len(), 1);
            view.close_form(window, cx);
            view.templates.local().next().unwrap().0
        })
        .unwrap();
    submit_field(cx, handle, Form::New(key), "Mira");
    let text = provider.read("", Path::new("Characters/Mira.md")).unwrap();
    assert_eq!(
        crate::templates::binding(&text).unwrap().0,
        "local.character-sheet"
    );
    assert!(text.contains("## "));
    let installed = files
        .path()
        .join("config/plugins/local.character-sheet/style.toml");
    let before = fs::read(&installed).unwrap();
    provider
        .docs
        .lock()
        .unwrap()
        .insert("style.toml".into(), "invalid = [".into());
    *provider.selection.lock().unwrap() = Some(("template".into(), "character-sheet".into()));
    assert!(
        mobile_storage::import_template(provider.as_ref(), &files.path().join("config")).is_err()
    );
    assert_eq!(fs::read(installed).unwrap(), before);
}

#[gpui::test]
fn restored_text_completes_links_without_dismissing_the_keyboard(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), ONE);
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, _, _| assert!(!view.phone().indexed))
        .unwrap();
    cx.simulate_input(handle.into(), "[[Harb");
    cx.run_until_parked();
    tap(&mut app, "link-completion-option-0");
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let field = view.panes[0].editor().unwrap().input.read(cx);
            assert!(field.focus().is_focused(window));
            let links = view
                .vault
                .as_ref()
                .unwrap()
                .mentions(Path::new(ONE), field.text());
            assert_eq!(links[0].target, Path::new(PORT));
            view.finish_editing(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(
        provider
            .read("", Path::new(ONE))
            .unwrap()
            .contains("Harbour")
    );
}

#[gpui::test]
fn restored_compiled_manuscript_converts_to_links_and_keeps_numbered_copies(
    cx: &mut TestAppContext,
) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let path = Path::new("Collected/Collected.md");
    let provider = story(files.path(), path.to_str().unwrap());
    provider.docs.lock().unwrap().extend([
        (
            PathBuf::from("Collected/01 First.md"),
            "Early draft.".into(),
        ),
        (
            PathBuf::from("Collected/02 Second.md"),
            "Next draft.".into(),
        ),
        (
            path.to_owned(),
            "# First\n\nEarly draft.\n\n# Second\n\nNext draft.".into(),
        ),
    ]);
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, _, _| {
            assert!(view.vault.as_ref().unwrap().is_export(path));
            assert!(view.is_manuscript(0));
        })
        .unwrap();
    submit_field(cx, handle, Form::ConvertExport, "");
    assert!(
        provider
            .read("", path)
            .unwrap()
            .contains("<!-- twome: byok export -->")
    );
    assert_eq!(
        provider
            .read("", Path::new("Collected/01 First.md"))
            .unwrap(),
        "Early draft."
    );
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, _, _| {
            let vault = view.vault.as_ref().unwrap();
            assert!(!vault.is_export(path));
            assert_eq!(vault.chapters(path).len(), 2);
            assert!(
                vault
                    .exported_copies
                    .contains(Path::new("Collected/02 Second.md"))
            );
        })
        .unwrap();
}

#[gpui::test]
fn undo_split_restores_the_selected_prose_and_selection(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let handle = open_story(cx, files.path(), &provider);
    let original = provider.read("", Path::new(TWO)).unwrap();
    let start = original.find("Keeper").unwrap();
    let selection = start..start + "Keeper".len();
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(TWO.into(), window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.manuscript_editor(0)
                .unwrap()
                .input
                .update(cx, |input, cx| input.select(selection.clone(), cx));
            view.split_current_chapter(0, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert!(view.step_chapter_history(0, false, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.read("", Path::new(TWO)).unwrap(), original);
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(
                view.manuscript_editor(0)
                    .unwrap()
                    .input
                    .read(cx)
                    .selection(),
                selection
            );
        })
        .unwrap();
}

#[gpui::test]
fn manually_linking_a_section_also_adds_the_chapter_to_the_manuscript(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PLAN);
    let third = PathBuf::from("Texts/Third.md");
    provider
        .docs
        .lock()
        .unwrap()
        .insert(third.clone(), "Return".into());
    let handle = open_story(cx, files.path(), &provider);
    submit_field(cx, handle, Form::OutlineAdd(None), "Sea voyage [[Third]]");
    handle
        .update(cx, |view, _, _| {
            let vault = view.vault.as_ref().unwrap();
            assert!(vault.outline_chapters(Path::new(PLAN)).contains(&third));
            assert!(
                vault
                    .chapters(Path::new(BOOK))
                    .iter()
                    .any(|chapter| chapter.path.as_ref() == Some(&third))
            );
            assert_eq!(
                provider.read("", Path::new(BOOK)).unwrap(),
                vault.entries[Path::new(BOOK)].text
            );
        })
        .unwrap();
}

#[gpui::test]
fn planned_chapter_starts_in_place_and_undo_restores_the_original_plan(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let plan = "# Plan\n\n- Horizon\n- Landfall [[First]]\n- Night [[Second]]\n";
    provider
        .docs
        .lock()
        .unwrap()
        .insert(PLAN.into(), plan.into());
    let old = provider.read("", Path::new(BOOK)).unwrap();
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    tap(&mut app, "manuscript-start-Horizon");
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(
                view.manuscript_editor(0).unwrap().path,
                Path::new("Texts/Horizon.md")
            );
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert!(view.step_chapter_history(0, false, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.read("", Path::new(PLAN)).unwrap(), plan);
    assert_eq!(provider.read("", Path::new(BOOK)).unwrap(), old);
    assert!(provider.read("", Path::new("Texts/Horizon.md")).is_err());
    handle
        .update(cx, |view, window, cx| {
            assert!(view.panes[0].editor().is_none());
            assert!(view.step_chapter_history(0, true, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    assert!(provider.read("", Path::new("Texts/Horizon.md")).is_ok());
}

#[gpui::test]
fn reopening_a_saved_index_reads_only_new_or_changed_documents(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let category = "Wiki/People/.twome-category.toml";
    provider.docs.lock().unwrap().extend((0..250).map(|i| {
        (
            PathBuf::from(format!("Texts/Letter {i}.md")),
            format!("# Letter {i}\n"),
        )
    }));
    provider
        .docs
        .lock()
        .unwrap()
        .insert(category.into(), "description = 'Crew'".into());
    let reads = || std::mem::take(&mut *provider.listed_reads.lock().unwrap());
    let handle = open_story(cx, files.path(), &provider);
    assert_eq!(reads().len(), 257);
    handle
        .update(cx, |view, window, cx| {
            view.show_mobile_library(window, cx);
            view.load_mobile_home(1, HomeStart::Overview, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(reads().is_empty());
    let reopened = open_story(cx, files.path(), &provider);
    assert!(reads().is_empty());
    reopened
        .update(cx, |view, window, cx| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.entries.len(), 256);
            assert_eq!(
                vault
                    .wiki_category(Path::new("Wiki/People"))
                    .unwrap()
                    .description,
                "Crew"
            );
            assert_eq!(vault.chapters(Path::new(BOOK)).len(), 2);
            view.show_mobile_library(window, cx);
            let mut docs = provider.docs.lock().unwrap();
            docs.insert(ONE.into(), "# Third\n\n".into());
            docs.remove(Path::new(TWO));
            docs.insert("Added/New.md".into(), "# New".into());
            docs.insert(category.into(), "description = 'Passengers'".into());
            view.load_mobile_home(1, HomeStart::Overview, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let mut changed = reads();
    changed.sort();
    let mut expected = [PathBuf::from(ONE), category.into(), "Added/New.md".into()];
    expected.sort();
    assert_eq!(changed, expected);
    let verify = |view: &Workspace| {
        let vault = view.vault.as_ref().unwrap();
        assert_eq!(vault.entries[Path::new(ONE)].text, "# Third\n\n");
        assert!(!vault.entries.contains_key(Path::new(TWO)));
        assert!(vault.entries.contains_key(Path::new("Added/New.md")));
        assert!(vault.folders.contains(Path::new("Added")));
        assert_eq!(
            vault
                .wiki_category(Path::new("Wiki/People"))
                .unwrap()
                .description,
            "Passengers"
        );
    };
    reopened.update(cx, |view, _, _| verify(view)).unwrap();
    open_story(cx, files.path(), &provider)
        .update(cx, |view, _, _| verify(view))
        .unwrap();
    assert!(reads().is_empty());
    provider.no_versions.store(true, Ordering::Relaxed);
    open_story(cx, files.path(), &provider);
    assert_eq!(reads().len(), 257);
}

#[gpui::test]
fn saved_index_respects_grants_and_recovers_from_failed_scans_and_corruption(
    cx: &mut TestAppContext,
) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    let cache = handle
        .update(cx, |view, _, _| {
            view.phone().library.folder(1).unwrap().cache(files.path())
        })
        .unwrap();
    provider.fail_listing.store(true, Ordering::Relaxed);
    open_story(cx, files.path(), &provider)
        .update(cx, |view, _, _| {
            assert_eq!(view.phone().library.current, Location::Home { id: 1 });
            assert!(!view.phone().loading);
            assert!(
                view.vault
                    .as_ref()
                    .unwrap()
                    .entries
                    .contains_key(Path::new(BOOK))
            );
            assert!(view.status.is_some());
        })
        .unwrap();
    provider.denied.store(true, Ordering::Relaxed);
    open_story(cx, files.path(), &provider)
        .update(cx, |view, _, _| {
            assert!(view.vault.is_none());
            assert_eq!(view.phone().library.current, Location::Library);
        })
        .unwrap();
    provider.denied.store(false, Ordering::Relaxed);
    provider.fail_listing.store(false, Ordering::Relaxed);
    fs::write(cache.join("index.sqlite"), b"broken index").unwrap();
    provider.listed_reads.lock().unwrap().clear();
    let rebuilt = open_story(cx, files.path(), &provider);
    assert_eq!(provider.listed_reads.lock().unwrap().len(), 6);
    provider.listed_reads.lock().unwrap().clear();
    rebuilt
        .update(cx, |view, window, cx| {
            view.show_mobile_library(window, cx);
            view.load_mobile_home(1, HomeStart::Overview, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(provider.listed_reads.lock().unwrap().is_empty());
    rebuilt
        .update(cx, |view, window, cx| {
            view.run_action(0, crate::actions::Action::Refresh, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.listed_reads.lock().unwrap().len(), 6);
    rebuilt
        .update(cx, |view, window, cx| {
            view.show_mobile_library(window, cx);
            view.forget_mobile(1, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(!cache.exists());
}

#[test]
fn index_tracks_confirmed_writes_without_publishing_pending_edits() {
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let library = Library::load(&files.path().join("config")).unwrap();
    let folder = library.folder(1).unwrap();
    let file = WorkingFile::new(files.path(), folder, ONE.into()).unwrap();
    let cancel = AtomicBool::new(false);
    let index = || mobile_storage::Index::new(&file.root, &folder.tree);
    file.open(provider.as_ref(), None).unwrap();
    let docs =
        mobile_storage::Documents::scan(provider.as_ref(), &folder.tree, None, &cancel).unwrap();
    index().rebuild(&docs, &cancel).unwrap();
    let saved = "# First\n\nConfirmed.";
    fs::write(file.root.join(ONE), saved).unwrap();
    file.sync(provider.as_ref()).unwrap();
    let (cached, check) = index().cached().unwrap();
    assert_eq!(cached.entries[Path::new(ONE)].text, saved);
    fs::write(file.root.join(ONE), "pending").unwrap();
    provider
        .docs
        .lock()
        .unwrap()
        .insert(ONE.into(), "from desktop".into());
    assert!(file.open(provider.as_ref(), None).unwrap());
    assert!(file.sync(provider.as_ref()).is_err());
    assert_eq!(
        index().cached().unwrap().0.entries[Path::new(ONE)].text,
        saved
    );
    cancel.store(true, Ordering::Relaxed);
    assert!(check.run(provider.as_ref(), &cancel).is_err());
    assert_eq!(
        index().cached().unwrap().0.entries[Path::new(ONE)].text,
        saved
    );
    assert_eq!(fs::read_to_string(file.root.join(ONE)).unwrap(), "pending");
    assert!(
        mobile_storage::Index::new(&file.root, "another tree")
            .cached()
            .is_err()
    );
    mobile_storage::trash(
        provider.as_ref(),
        files.path(),
        folder,
        Path::new("Wiki"),
        &[],
    )
    .unwrap();
    assert!(
        !index()
            .cached()
            .unwrap()
            .0
            .entries
            .contains_key(Path::new(PERSON))
    );
}

#[gpui::test]
fn background_check_keeps_open_panes_and_the_active_chapter_intact(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PLAN);
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            view.mobile_beside(BOOK.into(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(ONE.into(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input(handle.into(), "Local draft");
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.panes[0].document(), Some(Path::new(BOOK)));
            assert_eq!(view.panes[1].document(), Some(Path::new(PLAN)));
            let vault = view.vault.as_ref().unwrap();
            let (_, check) = mobile_storage::Index::new(&vault.root, "tree")
                .cached()
                .unwrap();
            let mut docs = provider.docs.lock().unwrap();
            docs.remove(Path::new(BOOK));
            docs.remove(Path::new(PLAN));
            docs.insert(ONE.into(), "Another device".into());
            docs.insert(TWO.into(), "New text".into());
            view.check_mobile_index(1, check, true, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            assert!(view.phone().index_check.is_none());
            let vault = view.vault.as_ref().unwrap();
            assert!(vault.entries.contains_key(Path::new(BOOK)));
            assert!(vault.entries.contains_key(Path::new(PLAN)));
            assert_eq!(vault.entries[Path::new(TWO)].text, "New text");
            assert_ne!(vault.entries[Path::new(ONE)].text, "Another device");
            assert!(
                view.panes[0]
                    .editor()
                    .unwrap()
                    .input
                    .read(cx)
                    .text()
                    .contains("Local draft")
            );
        })
        .unwrap();
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    cx.run_until_parked();
    assert_eq!(provider.read("", Path::new(ONE)).unwrap(), "Another device");
    handle
        .update(cx, |view, _, _| assert!(view.phone().sync_error.is_some()))
        .unwrap();
}

#[gpui::test]
fn revoked_grant_keeps_an_interrupted_draft_recoverable_without_exposing_the_index(
    cx: &mut TestAppContext,
) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(ONE.into(), window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    let local = handle
        .update(cx, |view, _, _| view.vault.as_ref().unwrap().root.join(ONE))
        .unwrap();
    fs::write(&local, "Before shutdown").unwrap();
    provider.denied.store(true, Ordering::Relaxed);
    let restored = open_story(cx, files.path(), &provider);
    restored
        .update(cx, |view, window, cx| {
            assert_eq!(view.vault.as_ref().unwrap().entries.len(), 1);
            assert!(view.phone().sync_error.is_some());
            view.recover_mobile(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    restored
        .update(cx, |view, _, cx| {
            let recovered_id = view.phone().library.current.id().unwrap();
            assert!(recovered_id > 0);
            assert!(view.is_local_vault(recovered_id));
            assert_eq!(view.mobile_vault_name().as_deref(), Some("Recovered"));
            assert_eq!(
                view.panes[0].editor().unwrap().input.read(cx).text(),
                "Before shutdown"
            );
        })
        .unwrap();
}

#[gpui::test]
fn on_device_vault_supports_full_overview_files_manuscripts_and_wikis(cx: &mut TestAppContext) {
    use crate::actions::Action;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let handle = cx.open_window(size(px(360.), px(640.)), |window, cx| {
        Workspace::mobile(
            files.path().to_owned(),
            Arc::new(FakeProvider::default()),
            window,
            cx,
        )
    });
    // Fresh installs open cleanly into the Library with no hardcoded Draft.md or local vault.
    let vault_id = handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.phone().library.current, Location::Library);
            assert!(view.phone().library.folders.is_empty());
            assert!(!files.path().join("Vault/Texts/Draft.md").exists());

            // Opt in to creating an on-device vault via Form::NewVault.
            view.show_form(0, Form::NewVault, window, cx);
            view.form_input
                .update(cx, |f, cx| f.set_text("Notebook", window, cx));
            view.submit_form(window, cx);
            let id = view.phone().library.current.id().unwrap();
            assert_eq!(view.phone().library.current, Location::Home { id });
            assert_eq!(view.mobile_vault_name().as_deref(), Some("Notebook"));
            assert!(view.is_local_vault(id));
            assert!(!view.linked_mobile());
            assert!(view.action_available(0, &Action::NewManuscript));
            assert!(view.action_available(0, &Action::Files));
            view.show_form(0, Form::NewWiki, window, cx);
            view.form_input.update(cx, |f, cx| f.set_text("Lore", window, cx));
            view.submit_form(window, cx);
            id
        })
        .unwrap();
    cx.run_until_parked();
    let root = handle
        .update(cx, |view, _, _| view.mobile_vault_root(vault_id).unwrap())
        .unwrap();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(
                view.phone().library.current,
                Location::Folder {
                    id: vault_id,
                    path: PathBuf::from("Wikis/Lore"),
                }
            );
            view.show_form(0, Form::new_document(Kind::Manuscript), window, cx);
            view.form_input.update(cx, |f, cx| f.set_text("Novel", window, cx));
            view.submit_form(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let book = PathBuf::from("Manuscripts/Novel.md");
            assert_eq!(
                view.phone().library.current,
                Location::Overview {
                    id: vault_id,
                    path: book.clone(),
                }
            );
            assert!(root.join(&book).exists());
            view.show_form(0, Form::NewChapter, window, cx);
            view.form_input
                .update(cx, |f, cx| f.set_text("Opening", window, cx));
            view.submit_form(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let chapter = PathBuf::from("Texts/Opening.md");
            assert_eq!(view.mobile_editor_path(), Some(chapter.as_path()));
            assert!(root.join(&chapter).exists());

            // Deleting the opt-in on-device vault removes it from the Library and cleans up disk.
            view.show_mobile_library(window, cx);
            assert_eq!(view.phone().library.folders.len(), 1);
            view.forget_mobile(vault_id, window, cx);
            assert!(view.phone().library.folders.is_empty());
            assert!(!root.exists());
        })
        .unwrap();
}

#[gpui::test]
fn system_bars_sync_with_theme_and_pending_pick_recovers_after_restart(cx: &mut TestAppContext) {
    #[derive(Default)]
    struct ChromeProvider {
        inner: FakeProvider,
        bars: std::sync::Mutex<Vec<(bool, u32)>>,
        pending: std::sync::Mutex<Option<(String, String)>>,
    }

    impl VaultProvider for ChromeProvider {
        fn check_access(&self, tree: &str) -> Result<()> {
            self.inner.check_access(tree)
        }
        fn pick(&self) -> Result<Option<(String, String)>> {
            self.inner.pick()
        }
        fn pick_template_folder(&self) -> Result<Option<String>> {
            self.inner.pick_template_folder()
        }
        fn pick_image(&self, destination: &Path) -> Result<bool> {
            self.inner.pick_image(destination)
        }
        fn read_image(&self, tree: &str, path: &Path, destination: &Path) -> Result<()> {
            self.inner.read_image(tree, path, destination)
        }
        fn create_image(&self, tree: &str, path: &Path, source: &Path) -> Result<()> {
            self.inner.create_image(tree, path, source)
        }
        fn list(&self, tree: &str, path: &Path) -> Result<Vec<FolderItem>> {
            self.inner.list(tree, path)
        }
        fn read(&self, tree: &str, path: &Path) -> Result<String> {
            self.inner.read(tree, path)
        }
        fn optional(&self, tree: &str, path: &Path) -> Result<Option<String>> {
            self.inner.optional(tree, path)
        }
        fn trash(&self, tree: &str, path: &Path) -> Result<()> {
            self.inner.trash(tree, path)
        }
        fn write(&self, tree: &str, path: &Path, expected: Option<&str>, text: &str) -> Result<()> {
            self.inner.write(tree, path, expected, text)
        }
        fn remove(&self, tree: &str, path: &Path, expected: &str) -> Result<()> {
            self.inner.remove(tree, path, expected)
        }
        fn create_folder(&self, tree: &str, path: &Path) -> Result<()> {
            self.inner.create_folder(tree, path)
        }
        fn forget(&self, tree: &str) -> Result<()> {
            self.inner.forget(tree)
        }
        fn sync_system_bars(&self, dark: bool, bg_rgb: u32) {
            self.bars.lock().unwrap().push((dark, bg_rgb));
        }
        fn take_pending_pick(&self) -> Result<Option<(String, String)>> {
            Ok(self.pending.lock().unwrap().take())
        }
    }

    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = Arc::new(ChromeProvider::default());
    *provider.pending.lock().unwrap() = Some(("tree:recovered".into(), "Recovered".into()));
    provider
        .inner
        .docs
        .lock()
        .unwrap()
        .insert("Texts/Note.md".into(), "# Note\n\nBody".into());

    let handle = cx.open_window(size(px(360.), px(640.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.phone().library.current, Location::Home { id: 1 });
            assert_eq!(view.mobile_vault_name().as_deref(), Some("Recovered"));
            let bars = provider.bars.lock().unwrap();
            assert_eq!(bars.len(), 1);
            assert!(bars[0].0); // Starts dark by default.
            drop(bars);

            let light = crate::config::write_preset(&view.config_dir, false).unwrap();
            view.update_theme(Ok(light), cx);
            let bars = provider.bars.lock().unwrap();
            assert_eq!(bars.len(), 2);
            assert!(!bars[1].0); // Synced to light system bars.
            assert_ne!(bars[0].1, bars[1].1);
        })
        .unwrap();
}

fn dispatch_touch(
    cx: &mut TestAppContext,
    handle: gpui::WindowHandle<Workspace>,
    phase: gpui::TouchPhase,
    position: gpui::Point<gpui::Pixels>,
) {
    use gpui::{AppContext as _, InputEvent as _, TouchEvent, TouchId};
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_event(
            TouchEvent {
                id: TouchId(1),
                phase,
                position,
                predicted_position: None,
                force: None,
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
}

fn pinch_board(
    cx: &mut TestAppContext,
    handle: gpui::WindowHandle<Workspace>,
    finger: gpui::Point<gpui::Pixels>,
    center: gpui::Point<gpui::Pixels>,
) {
    let pinch = |cx: &mut TestAppContext, phase, position, delta| {
        use gpui::AppContext as _;
        cx.update_window(handle.into(), |_, window, cx| {
            window
                .dispatch_event(
                    gpui::PlatformInput::Pinch(gpui::PinchEvent {
                        position,
                        delta,
                        phase,
                        ..Default::default()
                    }),
                    cx,
                )
                .default_prevented
        })
        .unwrap()
    };
    assert!(pinch(cx, gpui::TouchPhase::Started, center, 0.));
    dispatch_touch(cx, handle, gpui::TouchPhase::Cancelled, finger);
    let moved = center + gpui::point(px(24.), px(-35.));
    dispatch_touch(cx, handle, gpui::TouchPhase::Moved, moved);
    pinch(cx, gpui::TouchPhase::Moved, moved, 0.35);
    pinch(cx, gpui::TouchPhase::Ended, moved, 0.);
    dispatch_touch(cx, handle, gpui::TouchPhase::Ended, moved);
    cx.run_until_parked();
}

fn touch_at(
    cx: &mut TestAppContext,
    handle: gpui::WindowHandle<Workspace>,
    position: gpui::Point<gpui::Pixels>,
    hold: bool,
) {
    dispatch_touch(cx, handle, gpui::TouchPhase::Started, position);
    if hold {
        cx.dispatcher.advance_clock(
            gpui::GestureTuning::default().long_press_duration
                + std::time::Duration::from_millis(5),
        );
        cx.run_until_parked();
    }
    dispatch_touch(cx, handle, gpui::TouchPhase::Ended, position);
    cx.run_until_parked();
}

fn text_point(
    cx: &mut TestAppContext,
    handle: gpui::WindowHandle<Workspace>,
    word: &str,
) -> gpui::Point<gpui::Pixels> {
    handle
        .update(cx, |view, _, cx| {
            let editor = view.panes[0].editor().unwrap();
            let text = editor.input.read(cx).text();
            let at = text.find(word).unwrap() + word.len() / 2;
            editor.visual.caret(at).unwrap().center()
        })
        .unwrap()
}

#[gpui::test]
fn holding_a_wiki_reference_previews_until_tapped_or_dismissed(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), ONE);
    provider.docs.lock().unwrap().insert(
        ONE.into(),
        "# First\n\nMeet The Keeper.\n\nFind [[Harbour|the port]].\n\nAsk [our guide](../Wiki/People/Mira.md).".into(),
    );
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    let initial = handle
        .update(cx, |view, _, cx| {
            view.panes[0].editor().unwrap().input.read(cx).selection()
        })
        .unwrap();
    for (word, path) in [("Keeper", PERSON), ("port", PORT), ("guide", PERSON)] {
        let at = text_point(cx, handle, word);
        touch_at(cx, handle, at, true);
        cx.dispatcher
            .advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        handle
            .update(cx, |view, _, cx| {
                assert_eq!(view.panes[0].document(), Some(Path::new(ONE)));
                assert_eq!(
                    view.phone().wiki_preview.as_ref().map(|(p, _)| p.as_path()),
                    Some(Path::new(path)),
                    "{word}"
                );
                assert_eq!(
                    view.panes[0].editor().unwrap().input.read(cx).selection(),
                    initial
                );
                assert!(!view.phone().edit_tools);
            })
            .unwrap();
        let preview = app.debug_bounds("wiki-preview-excerpt").unwrap();
        match word {
            "Keeper" => {
                handle
                    .update(cx, |view, window, cx| view.mobile_back(window, cx))
                    .unwrap();
                app.run_until_parked();
            }
            "port" => touch_at(cx, handle, gpui::point(px(10.), px(16.)), false),
            _ => touch_at(cx, handle, preview.center(), false),
        }
        assert!(app.debug_bounds("wiki-preview-card").is_none());
    }
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(PERSON)));
            assert!(matches!(
                view.phone().library.current,
                Location::Overview { .. }
            ));
        })
        .unwrap();
    let fact = app.debug_bounds("wiki-editable-WikiFact(Some(0))").unwrap();
    touch_at(cx, handle, fact.center(), true);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(
                view.phone().wiki_preview.as_ref().unwrap().0,
                Path::new(PORT)
            );
            assert!(view.form.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn holding_a_wiki_link_in_outline_source_shows_the_preview(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), PLAN);
    provider.docs.lock().unwrap().insert(
        PLAN.into(),
        "# Plan\n\n- Sail to [[Harbour]]\n".into(),
    );
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            view.go_mobile(Destination::Edit, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let at = handle
        .update(cx, |view, _, cx| {
            let field = view.panes[0].editor().unwrap().input.read(cx);
            let start = field.text().find("Harbour").unwrap();
            field.bounds_for_range(start..start + "Harbour".len(), cx)[0].center()
        })
        .unwrap();
    touch_at(cx, handle, at, true);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(PLAN)));
            assert_eq!(view.phone().wiki_preview.as_ref().unwrap().0, Path::new(PORT));
        })
        .unwrap();
}

#[gpui::test]
fn holding_regular_links_opens_them_but_code_still_selects(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), ONE);
    provider.docs.lock().unwrap().insert(
        ONE.into(),
        "# First\n\nSee [website](https://example.com).\n\nRead `[[Mira]]`.\n\nGo to [chapter](Second.md).".into(),
    );
    let handle = open_story(cx, files.path(), &provider);
    let site = text_point(cx, handle, "website");
    touch_at(cx, handle, site, false);
    assert!(provider.opened_urls.lock().unwrap().is_empty());
    let site = text_point(cx, handle, "website");
    touch_at(cx, handle, site, true);
    assert_eq!(
        *provider.opened_urls.lock().unwrap(),
        ["https://example.com"]
    );
    let code = text_point(cx, handle, "Mira");
    touch_at(cx, handle, code, true);
    handle
        .update(cx, |view, _, cx| {
            let field = view.panes[0].editor().unwrap().input.read(cx);
            assert_eq!(&field.text()[field.selection()], "Mira");
            assert!(view.phone().wiki_preview.is_none());
        })
        .unwrap();
    let chapter = text_point(cx, handle, "chapter");
    touch_at(cx, handle, chapter, true);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(TWO)));
        })
        .unwrap();
}

fn drag_touch(
    cx: &mut TestAppContext,
    handle: gpui::WindowHandle<Workspace>,
    from: gpui::Point<gpui::Pixels>,
    to: gpui::Point<gpui::Pixels>,
    long_press: bool,
) {
    use gpui::TouchPhase;
    dispatch_touch(cx, handle, TouchPhase::Started, from);
    if long_press {
        cx.dispatcher.advance_clock(
            gpui::GestureTuning::default().long_press_duration
                + std::time::Duration::from_millis(5),
        );
        cx.run_until_parked();
    }
    let steps = 5;
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let pos = gpui::point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        dispatch_touch(cx, handle, TouchPhase::Moved, pos);
        cx.run_until_parked();
    }
    dispatch_touch(cx, handle, TouchPhase::Ended, to);
    cx.run_until_parked();
}

#[gpui::test]
fn mobile_long_press_book_opens_library_menu_and_moves_to_shelf(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeProvider::default());
    provider
        .docs
        .lock()
        .unwrap()
        .insert("Texts/Note.md".into(), "# Note\n\nBody".into());
    let handle = cx.open_window(size(px(390.), px(820.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    // Link two vaults and open each once so both are shelved in session history.
    for (tree, name) in [("tree:alpha", "Alpha"), ("tree:beta", "Beta")] {
        handle
            .update(cx, |view, window, cx| {
                let phone = view.phone_mut();
                let id = phone
                    .library
                    .link(&phone.files, tree.into(), name.into())
                    .unwrap();
                view.load_mobile_home(id, HomeStart::Overview, window, cx);
            })
            .unwrap();
        cx.run_until_parked();
    }
    // Create a second shelf and return to the Library.
    handle
        .update(cx, |view, window, cx| {
            view.show_mobile_library(window, cx);
            view.session.shelves.push(crate::config::Shelf {
                name: "Archive".into(),
                vaults: Vec::new(),
            });
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();

    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    let book_pos = app.debug_bounds("mobile-vault-0").unwrap().center();
    let before_count = handle
        .update(cx, |view, _, _| view.session.shelves[0].vaults.len())
        .unwrap();
    // Hold the book cover to open its options menu without opening the vault.
    dispatch_touch(cx, handle, gpui::TouchPhase::Started, book_pos);
    cx.dispatcher.advance_clock(
        gpui::GestureTuning::default().long_press_duration + std::time::Duration::from_millis(5),
    );
    cx.run_until_parked();
    dispatch_touch(cx, handle, gpui::TouchPhase::Ended, book_pos);
    app.run_until_parked();

    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.phone().library.current, Location::Library);
            assert!(view.context_menu.is_some());
        })
        .unwrap();
    tap(&mut app, "context-menu/move-to-shelf/Archive");
    app.run_until_parked();

    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.session.shelves[0].vaults.len(), before_count - 1);
            assert_eq!(view.session.shelves[1].vaults.len(), 1);
        })
        .unwrap();
}

#[gpui::test]
fn mobile_touch_drag_reorders_outline_sections_and_manuscript_chapters(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeProvider::default());
    {
        let mut docs = provider.docs.lock().unwrap();
        docs.insert(
            "Outlines/Plan.md".into(),
            "# Plan\n\n- Opening\n- Middle\n- Finale\n".into(),
        );
        docs.insert(
            "Manuscripts/Book.md".into(),
            "# Book\n\n<!-- twome: manuscript -->\n\n## Chapters\n\n- [[One]]\n- [[Two]]\n".into(),
        );
        docs.insert("Texts/One.md".into(), "# One\n\nFirst body.".into());
        docs.insert("Texts/Two.md".into(), "# Two\n\nSecond body.".into());
    }
    let handle = cx.open_window(size(px(390.), px(820.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    handle
        .update(cx, |view, window, cx| {
            let phone = view.phone_mut();
            let id = phone
                .library
                .link(&phone.files, "tree:novel".into(), "Novel".into())
                .unwrap();
            view.load_mobile_home(id, HomeStart::Overview, window, cx);
        })
        .unwrap();
    cx.run_until_parked();

    // Open the outline and drag section 0 ("Opening") onto section 2 ("Finale") via its grip.
    handle
        .update(cx, |view, window, cx| {
            view.open_mobile(1, PathBuf::from("Outlines/Plan.md"), None, window, cx);
        })
        .unwrap();
    cx.run_until_parked();

    // Drag section 0 ("Opening") onto the middle of section 1 ("Middle") to nest it inside Middle.
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    let grip_pos = app.debug_bounds("outline-drag-grip-0").unwrap().center();
    let middle_bounds = app.debug_bounds("outline-row-1").unwrap();
    drag_touch(cx, handle, grip_pos, middle_bounds.center(), false);

    handle
        .update(cx, |view, _, _| {
            let outline = view.vault.as_ref().unwrap().entries[Path::new("Outlines/Plan.md")]
                .text
                .clone();
            assert!(
                outline.contains("- Middle\n  - Opening\n"),
                "expected Opening nested inside Middle: {outline}"
            );
        })
        .unwrap();

    // Drag nested "Opening" (now row 1) past "Finale" (row 2) to un-nest it at the end after Finale.
    app.run_until_parked();
    let nested_grip = app.debug_bounds("outline-drag-grip-1").unwrap().center();
    let finale_bounds = app.debug_bounds("outline-row-2").unwrap();
    let below_finale = gpui::point(
        finale_bounds.left() + px(24.),
        finale_bounds.bottom() + px(64.),
    );
    drag_touch(cx, handle, nested_grip, below_finale, false);

    handle
        .update(cx, |view, _, _| {
            let outline = view.vault.as_ref().unwrap().entries[Path::new("Outlines/Plan.md")]
                .text
                .clone();
            assert!(
                outline.contains("- Finale\n- Opening\n"),
                "expected Opening un-nested after Finale: {outline}"
            );
        })
        .unwrap();

    // Open the manuscript chapter navigator and drag chapter 0 ("One") onto chapter 1 ("Two") via its grip.
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, PathBuf::from("Manuscripts/Book.md"), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    tap(&mut app, "open-chapters");
    app.run_until_parked();
    let ch_grip = app
        .debug_bounds("manuscript-chapter-grip-0-0")
        .unwrap()
        .center();
    let ch_target = app
        .debug_bounds("manuscript-panel-chapter-0-1")
        .unwrap()
        .center();
    drag_touch(cx, handle, ch_grip, ch_target, false);

    handle
        .update(cx, |view, _, _| {
            let chapters = view
                .vault
                .as_ref()
                .unwrap()
                .chapters(Path::new("Manuscripts/Book.md"));
            assert_eq!(chapters[0].title, "Two");
            assert_eq!(chapters[1].title, "One");
        })
        .unwrap();
}

#[gpui::test]
fn mobile_bars_auto_hide_on_scroll_and_typing_and_reveal_on_tap(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeProvider::default());
    let long_chapter = (0..60)
        .map(|i| format!("Paragraph {i} of a long manuscript chapter for scrolling.\n"))
        .collect::<Vec<_>>()
        .join("\n");
    {
        let mut docs = provider.docs.lock().unwrap();
        docs.insert(
            "Manuscripts/Book.md".into(),
            "# Book\n\n<!-- twome: manuscript -->\n\n## Chapters\n\n- [[One]]\n".into(),
        );
        docs.insert("Texts/One.md".into(), format!("# One\n\n{long_chapter}"));
    }
    let handle = cx.open_window(size(px(390.), px(640.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    handle
        .update(cx, |view, window, cx| {
            let phone = view.phone_mut();
            let id = phone
                .library
                .link(&phone.files, "tree:novel".into(), "Novel".into())
                .unwrap();
            view.load_mobile_home(id, HomeStart::Overview, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, PathBuf::from("Manuscripts/Book.md"), window, cx);
        })
        .unwrap();
    cx.run_until_parked();

    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    let clock = cx.dispatcher.clone();
    let advance = |app: &mut gpui::VisualTestContext, ms| {
        app.run_until_parked();
        clock.advance_clock(std::time::Duration::from_millis(ms));
        app.update(|window, cx| window.simulate_next_frame(cx));
        app.run_until_parked();
    };
    // Bars start visible on manuscript overview.
    assert!(app.debug_bounds("open-chapters").is_some());

    // Scrolling down hides both top and bottom manuscript bars.
    let center = gpui::point(px(195.), px(320.));
    app.simulate_event(gpui::ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-120.))),
        modifiers: gpui::Modifiers::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Touch,
    });
    advance(&mut app, 400);
    assert!(app.debug_bounds("open-chapters").is_none());
    assert!(app.debug_bounds("mobile-reveal-bars").is_some());

    // Tapping the top reveal strip brings the bars right back.
    tap(&mut app, "mobile-reveal-bars");
    advance(&mut app, 400);
    assert!(app.debug_bounds("open-chapters").is_some());

    // Scrolling down again hides them, then scrolling up reveals them.
    app.simulate_event(gpui::ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-120.))),
        modifiers: gpui::Modifiers::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Touch,
    });
    advance(&mut app, 400);
    assert!(app.debug_bounds("open-chapters").is_none());

    app.simulate_event(gpui::ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(60.))),
        modifiers: gpui::Modifiers::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Touch,
    });
    advance(&mut app, 400);
    assert!(app.debug_bounds("open-chapters").is_some());
}

#[gpui::test]
fn external_keyboard_gates_shortcuts_ui_and_dispatch(cx: &mut TestAppContext) {
    use crate::actions::Action;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);

    // Without an external keyboard: shortcuts are hidden and unavailable.
    handle
        .update(cx, |view, window, cx| {
            assert!(!view.platform().hardware_keyboard);
            assert!(!view.action_available(0, &Action::Shortcuts));
            assert!(view.action_shortcut(&Action::Bold).is_none());
            assert_eq!(view.action_hint(&Action::Settings, "Settings"), "Settings");
            view.run_action(0, Action::Settings, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("settings-shortcuts").is_none());

    // Connecting an external keyboard exposes shortcuts UI and hotkeys live.
    provider.hardware_keyboard.store(true, Ordering::Relaxed);
    handle
        .update(cx, |view, _, cx| {
            view.sync_hardware_keyboard(cx);
            assert!(view.platform().hardware_keyboard);
            assert!(view.action_shortcut(&Action::Bold).is_some());
            assert!(
                view.action_hint(&Action::Settings, "Settings")
                    .contains('(')
            );
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("settings-shortcuts").is_some());
    tap(&mut app, "settings-shortcuts");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(
                view.settings_tab,
                crate::workspace::settings::Tab::Shortcuts
            );
        })
        .unwrap();

    // Closing Settings while the keyboard is connected keeps Action::Shortcuts available.
    handle
        .update(cx, |view, window, cx| {
            view.mobile_back(window, cx);
            assert!(view.action_available(0, &Action::Shortcuts));
            view.run_action(0, Action::Shortcuts, window, cx);
            assert_eq!(
                view.settings_tab,
                crate::workspace::settings::Tab::Shortcuts
            );
        })
        .unwrap();
    app.run_until_parked();

    // Unplugging the external keyboard while viewing Shortcuts falls back cleanly.
    provider.hardware_keyboard.store(false, Ordering::Relaxed);
    handle
        .update(cx, |view, _, cx| view.sync_hardware_keyboard(cx))
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("settings-shortcuts").is_none());
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.settings_tab, crate::workspace::settings::Tab::Writing);
            view.mobile_back(window, cx);
            assert!(!view.action_available(0, &Action::Shortcuts));
        })
        .unwrap();
}

#[gpui::test]
fn mobile_parity_vault_search_find_replace_export_spellcheck_and_soft_keyboard_typography(
    cx: &mut TestAppContext,
) {
    use crate::actions::Action;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();

    // Install a minimal English dictionary in the mobile config directory.
    let dicts = files.path().join("config").join("dictionaries");
    fs::create_dir_all(&dicts).unwrap();
    fs::write(dicts.join("en_US.aff"), "SET UTF-8\n").unwrap();
    fs::write(
        dicts.join("en_US.dic"),
        "6\nlantern\nbeacon\nquiet\nwrite\nstudy\ncitation\n",
    )
    .unwrap();

    let provider = Arc::new(FakeProvider::default());
    provider.docs.lock().unwrap().insert(
        "Texts/Study.md".into(),
        "# Study\n\nA quiet lantern and a mistyped lantrn[^ref].\n\n[^ref]: J. Author, *Notes*, 2025.\n"
            .into(),
    );

    let handle = cx.open_window(size(px(390.), px(820.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    handle
        .update(cx, |view, window, cx| {
            let phone = view.phone_mut();
            let id = phone
                .library
                .link(&phone.files, "tree:study".into(), "Study Vault".into())
                .unwrap();
            view.load_mobile_home(id, HomeStart::Overview, window, cx);
        })
        .unwrap();
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    // 1. Mobile Vault Search opens as a mobile sheet, finds the hit, and jumps into the document.
    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, Action::SearchVault, window, cx);
            assert_eq!(view.form, Some((0, Form::VaultSearch)));
            view.form_input
                .update(cx, |input, cx| input.set_text("lantern", window, cx));
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("vault-search-panel").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.open_selected_vault_hit(0, false, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    // 2. Touch Spellcheck suggestion bar appears when cursor is on a misspelled word in editor.
    handle
        .update(cx, |view, window, cx| {
            // Enter editing mode on the opened document.
            view.go_mobile(Destination::Edit, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            let editor = view.panes[0].editor().expect("mobile editor open");
            let pos = editor.input.read(cx).text().find("lantrn").unwrap() + 2;
            editor
                .input
                .update(cx, |input, cx| input.select(pos..pos, cx));
            let focus = editor.input.read(cx).focus().clone();
            window.focus(&focus, cx);
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-spellcheck-bar").is_some());

    // 3. Mobile Find & Replace mounts inside the editor and Back dismisses it cleanly.
    handle
        .update(cx, |view, window, cx| {
            assert!(view.action_available(0, &Action::Find));
            assert!(view.action_available(0, &Action::Replace));
            view.run_action(0, Action::Replace, window, cx);
            let bar = view.find_bar.as_ref().expect("mobile find bar open");
            bar.query_input
                .update(cx, |input, cx| input.set_text("lantern", window, cx));
            bar.replace_input
                .update(cx, |input, cx| input.set_text("beacon", window, cx));
            view.replace_all_matches(window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("find-bar").is_some());

    handle
        .update(cx, |view, window, cx| {
            assert!(
                view.panes[0]
                    .editor()
                    .unwrap()
                    .input
                    .read(cx)
                    .text()
                    .contains("A quiet beacon")
            );
            view.mobile_back(window, cx);
            assert!(view.find_bar.is_none());
            // Still inside the editor (Back only dismissed the find bar).
            assert!(view.panes[0].editor().is_some());
        })
        .unwrap();

    // 4. Soft-keyboard smart typography converts IME single-char & word commits cleanly.
    let input = handle
        .update(cx, |view, window, cx| {
            view.run_action(0, Action::SmartTypography, window, cx);
            let input = view.panes[0].editor().unwrap().input.clone();
            let end = input.read(cx).text().len();
            input.update(cx, |f, cx| f.select(end..end, cx));
            input
        })
        .unwrap();
    for commit in [
        "\n", "\"", "h", "i", "\"", " ", "don't", " ", "g", "o", "-", "-", "n", "o", "w", ".", ".",
        ".",
    ] {
        handle
            .update(cx, |_, window, cx| {
                input.update(cx, |f, cx| f.insert(commit, window, cx));
            })
            .unwrap();
        app.run_until_parked();
    }
    handle
        .update(cx, |_, _, cx| {
            let text = input.read(cx).text().to_owned();
            assert!(
                text.contains("\u{201c}hi\u{201d} don\u{2019}t go\u{2014}now\u{2026}"),
                "soft-keyboard smart typography failed: {text:?}"
            );
        })
        .unwrap();

    // 5. Mobile Print Preview & Export opens on a 390px phone and writes PDF via SAF provider.
    handle
        .update(cx, |view, window, cx| {
            assert!(view.action_available(0, &Action::Export));
            view.run_action(0, Action::Export, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("export-page").is_some());

    handle
        .update(cx, |view, window, cx| {
            assert!(view.phone().export_open);
            let state = view.panes[0].export.as_mut().expect("mobile export state");
            state.template_id = "ieee".into();
            state.cached_key = None;
            view.trigger_export(0, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    let exports = provider.exports.lock().unwrap();
    let pdf = exports
        .get(Path::new("Exports/Study.pdf"))
        .expect("PDF exported to SAF vault Exports/Study.pdf");
    assert!(pdf.starts_with(b"%PDF-1.7"));
    drop(exports);

    handle
        .update(cx, |view, window, cx| {
            view.mobile_back(window, cx);
            assert!(!view.phone().export_open);
            assert!(view.panes[0].export.is_none());
        })
        .unwrap();
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn mobile_builtin_update_requires_permission_and_matching_checksum(cx: &mut TestAppContext) {
    let files = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let provider = Arc::new(FakeProvider::default());
    provider.update_available.store(true, Ordering::Relaxed);
    let handle = cx.open_window(size(px(360.), px(640.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    cx.run_until_parked();
    tap(&mut app, "review-update");
    cx.run_until_parked();
    tap(&mut app, "android-installer-picker");
    tap(&mut app, "context-menu/action/Built-in");
    tap(&mut app, "install-update");
    cx.run_until_parked();
    assert!(provider.permission_requested.load(Ordering::Relaxed));
    assert!(!provider.prompted.load(Ordering::Relaxed));
    provider.allow_install.store(true, Ordering::Relaxed);
    tap(&mut app, "continue-update");
    cx.run_until_parked();
    assert!(!provider.prompted.load(Ordering::Relaxed));
    provider.valid_download.store(true, Ordering::Relaxed);
    tap(&mut app, "install-update");
    cx.run_until_parked();
    assert!(provider.prompted.load(Ordering::Relaxed));
}

#[gpui::test]
fn responsive_mobile_settings_reflow_and_scroll_after_rotation(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    provider.hardware_keyboard.store(true, Ordering::Relaxed);
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, crate::actions::Action::Settings, window, cx);
        })
        .unwrap();
    tap(&mut app, "settings-appearance");
    for (width, height, stacked) in [(320., 540., true), (720., 320., false), (360., 480., true)] {
        app.simulate_resize(size(px(width), px(height)));
        // Let the grid apply the number of columns measured after the resize.
        app.update(|window, cx| window.simulate_next_frame(cx));
        app.run_until_parked();
        let body = app.debug_bounds("settings-body").unwrap();
        let first = app.debug_bounds("settings-color-Background").unwrap();
        let second = app.debug_bounds("settings-color-Pane background").unwrap();
        assert_eq!(first.top() < second.top(), stacked, "{first:?} {second:?}");
        assert!(body.bottom() <= px(height) && body.size.height > px(100.));
        let slider = app.debug_bounds("settings-slider-Corner radius").unwrap();
        assert!(slider.size.width > px(60.) && slider.right() <= body.right());
        for selector in [
            "settings-writing",
            "settings-appearance",
            "settings-shortcuts",
            "settings-plugins",
        ] {
            let tab = app.debug_bounds(selector).unwrap();
            assert!(tab.left() >= px(0.) && tab.right() <= px(width) && tab.bottom() <= body.top());
        }
    }
    let body = app.debug_bounds("settings-body").unwrap();
    let last = app.debug_bounds("settings-swatch-Error").unwrap();
    assert!(last.bottom() > body.bottom());
    app.simulate_mouse_move(body.center(), None, gpui::Modifiers::default());
    app.simulate_event(gpui::ScrollEvent {
        position: body.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -px(1000.))),
        ..Default::default()
    });
    app.run_until_parked();
    let last = app.debug_bounds("settings-swatch-Error").unwrap();
    assert!(body.contains(&last.center()), "{last:?} in {body:?}");
    tap(&mut app, "settings-swatch-Error");
    assert!(app.debug_bounds("settings-color-popover").is_some());
    app.simulate_resize(size(px(280.), px(225.)));
    let picker = app.debug_bounds("settings-picker-panel").unwrap();
    assert!(
        picker.left() >= px(8.) && picker.right() <= px(272.),
        "{picker:?}"
    );
    assert!(
        picker.top() >= px(8.) && picker.bottom() <= px(217.),
        "{picker:?}"
    );
}

#[gpui::test]
fn mobile_plugin_browser_scrolls_and_searches_a_large_catalog(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.plugin_catalog = Some(crate::workspace::plugin_settings::sample_catalog());
            view.official_plugins_enabled = true;
            view.open_settings_tab(crate::workspace::settings::Tab::Plugins, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    for (width, height) in [(320., 540.), (720., 320.), (360., 480.)] {
        app.simulate_resize(size(px(width), px(height)));
        app.update(|window, cx| window.simulate_next_frame(cx));
        app.run_until_parked();
        let body = app.debug_bounds("settings-body").unwrap();
        let list = app.debug_bounds("plugins-settings").unwrap();
        let install = app.debug_bounds("catalog-install/demo.tool-00").unwrap();
        assert!(
            list.size.height >= px(105.) && body.bottom() <= px(height),
            "{body:?} {list:?}"
        );
        assert!(install.right() <= list.right() && list.contains(&install.center()));
        assert!(app.debug_bounds("catalog-plugin/demo.tool-99").is_none());
    }
    let search = app.debug_bounds("plugin-search").unwrap();
    let list = app.debug_bounds("plugins-settings").unwrap();
    let from = gpui::point(list.center().x, list.bottom() - px(16.));
    let to = gpui::point(list.center().x, list.top() + px(16.));
    drag_touch(cx, handle, from, to, false);
    assert!(app.debug_bounds("catalog-plugin/demo.tool-00").is_none());
    assert_eq!(search, app.debug_bounds("plugin-search").unwrap());
    // Stop the fling before tapping the search field.
    touch_at(cx, handle, list.center(), false);
    touch_at(cx, handle, search.center(), false);
    cx.simulate_input(handle.into(), "tool-99");
    app.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let input = view.form_input.read(cx);
            assert!(input.focus().is_focused(window));
            assert_eq!(input.text(), "tool-99");
        })
        .unwrap();
    let last = app.debug_bounds("plugin-details/demo.tool-99").unwrap();
    assert!(list.contains(&last.center()));
    touch_at(cx, handle, last.center(), false);
    assert!(app.debug_bounds("plugin-expanded/demo.tool-99").is_some());
}

#[gpui::test]
fn mobile_official_plugin_registry_toggles_fetches_installs_updates_and_uninstalls(
    cx: &mut TestAppContext,
) {
    use crate::plugins::catalog::{
        CatalogPlugin, OFFICIAL_RAW_BASE, OFFICIAL_REGISTRY_URL, PluginCatalog, RegistryFile,
        sha256_hex,
    };

    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());

    let make_manifest = |ver: &str| {
        format!(
            r#"
version = 2
id = "official.mobile-demo"
name = "Mobile Demo"
description = "One-tap official plugin"
author = "Stwdiu"
plugin_version = "{ver}"
icon = "sparkles"
entry = "main.lua"
permissions = ["editor.write"]

[[commands]]
id = "stamp"
name = "Insert stamp"
context = "editor"
handler = "stamp"
"#
        )
    };
    let script = r#"
function stamp()
    stwdiu.editor.insert("ok")
end
"#;

    let set_remote_version = |provider: &FakeProvider, ver: &str| {
        let manifest = make_manifest(ver);
        let entry = CatalogPlugin {
            id: "official.mobile-demo".into(),
            folder: "mobile-demo".into(),
            name: "Mobile Demo".into(),
            description: "One-tap official plugin".into(),
            author: Some("Stwdiu".into()),
            plugin_version: Some(ver.into()),
            manifest_version: 2,
            min_app_version: Some("0.8.0".into()),
            icon: Some("sparkles".into()),
            permissions: vec!["editor.write".into()],
            capabilities: vec!["1 command".into(), "Lua".into()],
            files: vec![
                RegistryFile {
                    path: "plugin.toml".into(),
                    sha256: sha256_hex(manifest.as_bytes()),
                    size: manifest.len() as u64,
                },
                RegistryFile {
                    path: "main.lua".into(),
                    sha256: sha256_hex(script.as_bytes()),
                    size: script.len() as u64,
                },
            ],
        };
        let catalog = PluginCatalog {
            version: 1,
            repository: "https://github.com/twdoor/stwdiu-plugins".into(),
            plugins: vec![entry.clone()],
        };
        let mut remote = provider.remote_files.lock().unwrap();
        remote.insert(
            OFFICIAL_REGISTRY_URL.into(),
            serde_json::to_vec(&catalog).unwrap(),
        );
        remote.insert(
            format!("{OFFICIAL_RAW_BASE}/plugins/mobile-demo/plugin.toml"),
            manifest.into_bytes(),
        );
        remote.insert(
            format!("{OFFICIAL_RAW_BASE}/plugins/mobile-demo/main.lua"),
            script.as_bytes().to_vec(),
        );
        entry
    };

    set_remote_version(&provider, "1.0.0");

    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.simulate_resize(size(px(360.), px(720.)));
    handle
        .update(cx, |view, window, cx| {
            view.open_settings_tab(crate::workspace::settings::Tab::Plugins, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    // Official plugins toggle defaults to off; zero catalog entries fetched yet.
    handle
        .update(cx, |view, _, _| {
            assert!(!view.official_plugins_enabled);
            assert!(view.plugin_catalog.is_none());
            assert!(view.plugins.plugins.is_empty());
        })
        .unwrap();
    assert!(app.debug_bounds("official-plugins-toggle").is_some());

    // Turn on the official plugin registry: persists to config.toml and fetches the catalog.
    let toggle = app.debug_bounds("official-plugins-toggle").unwrap();
    touch_at(
        cx,
        handle,
        gpui::point(toggle.left() + px(12.), toggle.center().y),
        false,
    );
    app.run_until_parked();

    handle
        .update(cx, |view, _, _| {
            assert!(view.official_plugins_enabled);
            assert!(crate::config::official_plugin_registry(&view.config_dir));
            assert!(view.plugin_catalog_error.is_none());
            assert_eq!(
                view.plugin_catalog.as_ref().map(|c| c.plugins.len()),
                Some(1)
            );
        })
        .unwrap();

    let body = app.debug_bounds("settings-body").unwrap();
    let card = app
        .debug_bounds("catalog-plugin/official.mobile-demo")
        .expect("catalog card rendered on mobile");
    assert!(card.right() <= body.right(), "{card:?} in {body:?}");

    // Install v1.0.0 via Android VaultProvider::download_file + SHA-256 verification.
    let install = app
        .debug_bounds("catalog-install/official.mobile-demo")
        .unwrap();
    touch_at(cx, handle, install.center(), false);
    assert!(
        app.debug_bounds("catalog-plugin/official.mobile-demo")
            .is_none()
    );
    assert!(
        app.debug_bounds("plugin-toggle/official.mobile-demo")
            .is_some()
    );
    assert!(
        app.debug_bounds("catalog-install/official.mobile-demo")
            .is_none()
    );

    handle
        .update(cx, |view, _, _| {
            assert!(view.plugin_catalog_error.is_none());
            assert!(view.plugins.errors.is_empty());
            let installed = view
                .plugins
                .plugin("official.mobile-demo")
                .expect("plugin loaded after install");
            assert_eq!(installed.plugin_version.as_deref(), Some("1.0.0"));
        })
        .unwrap();

    // Publish v1.1.0 in remote catalog, refresh, and update cleanly.
    set_remote_version(&provider, "1.1.0");
    handle
        .update(cx, |view, _, cx| {
            view.refresh_plugin_catalog(cx);
        })
        .unwrap();
    app.run_until_parked();
    let update = app
        .debug_bounds("catalog-install/official.mobile-demo")
        .unwrap();
    let toggle = app
        .debug_bounds("plugin-toggle/official.mobile-demo")
        .unwrap();
    assert!(update.right() <= toggle.left() && toggle.right() <= body.right());
    touch_at(cx, handle, update.center(), false);
    assert!(
        app.debug_bounds("catalog-install/official.mobile-demo")
            .is_none()
    );
    assert!(
        app.debug_bounds("plugin-uninstall/official.mobile-demo")
            .is_none()
    );
    let details = app
        .debug_bounds("plugin-details/official.mobile-demo")
        .unwrap();
    touch_at(cx, handle, details.center(), false);
    let uninstall = app
        .debug_bounds("plugin-uninstall/official.mobile-demo")
        .unwrap();

    handle
        .update(cx, |view, _, _| {
            assert!(view.plugins.errors.is_empty());
            let updated = view
                .plugins
                .plugin("official.mobile-demo")
                .expect("updated plugin loaded");
            assert_eq!(updated.plugin_version.as_deref(), Some("1.1.0"));
        })
        .unwrap();
    touch_at(cx, handle, uninstall.center(), false);
    assert!(
        app.debug_bounds("catalog-install/official.mobile-demo")
            .is_some()
    );
    handle
        .update(cx, |view, _, cx| {
            assert!(view.plugins.plugin("official.mobile-demo").is_none());

            view.set_official_plugins_enabled(false, cx);
            assert!(!view.official_plugins_enabled);
            assert!(view.plugin_catalog.is_none());
            assert!(!crate::config::official_plugin_registry(&view.config_dir));
        })
        .unwrap();
}

#[gpui::test]
fn kanban_template_uses_mobile_provider_autosave(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    crate::plugins::test_fixtures::install_kanban_fixture(&files.path().join("config"));
    let handle = open_story(cx, files.path(), &provider);
    let key = handle
        .update(cx, |view, _, _| {
            view.templates
                .find_local("official.kanban.board")
                .unwrap()
                .0
        })
        .unwrap();
    submit_field(cx, handle, Form::New(key), "Outline");
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    tap(&mut app, "kanban-add/1");
    app.run_until_parked();
    cx.simulate_input(handle.into(), "Rework scene");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    let saved = provider.read("", Path::new("Boards/Outline.md")).unwrap();
    assert_eq!(saved.matches("<!-- twome: template").count(), 1);
    assert!(saved.contains("## To do\n- [ ] Rework scene"), "{saved}");

    assert!(app.debug_bounds("mobile-reveal-bars").is_none());
    handle
        .update(cx, |view, _, _| assert!(!view.tools.writing))
        .unwrap();
    let from = app.debug_bounds("kanban-card/4").unwrap().center();
    let lane = app.debug_bounds("kanban-list/2").unwrap();
    let to = gpui::point(lane.left() + px(18.), lane.center().y);
    drag_touch(cx, handle, from, to, true);
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    let saved = provider.read("", Path::new("Boards/Outline.md")).unwrap();
    assert!(saved.contains("## Doing\n- [ ] Rework scene"), "{saved}");

    let from = app.debug_bounds("kanban-card/6").unwrap().center();
    let board = app.debug_bounds("kanban-list/2").unwrap();
    let from = gpui::point(from.x.min(board.left() + px(36.)), from.y);
    for phase in [gpui::TouchPhase::Cancelled, gpui::TouchPhase::Ended] {
        assert!(app.debug_bounds("kanban-trash").is_none());
        dispatch_touch(cx, handle, gpui::TouchPhase::Started, from);
        cx.dispatcher.advance_clock(
            gpui::GestureTuning::default().long_press_duration
                + std::time::Duration::from_millis(5),
        );
        app.run_until_parked();
        let trash = app.debug_bounds("kanban-trash").unwrap().center();
        dispatch_touch(cx, handle, gpui::TouchPhase::Moved, trash);
        dispatch_touch(cx, handle, phase, trash);
        cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
        app.run_until_parked();
        assert!(app.debug_bounds("kanban-trash").is_none());
        let saved = provider.read("", Path::new("Boards/Outline.md")).unwrap();
        assert_eq!(
            saved.contains("Rework scene"),
            phase == gpui::TouchPhase::Cancelled
        );
    }

    // A quick swipe starting on a card scrolls instead of grabbing or editing.
    tap(&mut app, "kanban-add/1");
    app.run_until_parked();
    cx.simulate_input(handle.into(), "Keep me");
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    let before = app.debug_bounds("kanban-card/4").unwrap();
    let from = before.center();
    drag_touch(cx, handle, from, gpui::point(px(24.), from.y), false);
    assert!(app.debug_bounds("kanban-editor").is_none());
    assert!(app.debug_bounds("kanban-trash").is_none());
    assert!(app.debug_bounds("kanban-list/1").unwrap().left() < px(0.));
}

#[gpui::test]
fn kanban_template_tap_completion_and_follow(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let path = "Boards/Outline.md";
    let provider = story(files.path(), path);
    provider.docs.lock().unwrap().insert(
        path.into(),
        "<!-- twome: template official.kanban.board -->\n# Outline\n\n## To do\n".into(),
    );
    crate::plugins::test_fixtures::install_kanban_fixture(&files.path().join("config"));
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    // Completing a link with a tap must not submit the field behind the menu.
    tap(&mut app, "kanban-add/1");
    app.run_until_parked();
    cx.simulate_input(handle.into(), "[[Harb");
    app.run_until_parked();
    let tap_at = |cx: &mut TestAppContext, pos| {
        dispatch_touch(cx, handle, gpui::TouchPhase::Started, pos);
        dispatch_touch(cx, handle, gpui::TouchPhase::Ended, pos);
        cx.run_until_parked();
    };
    tap_at(
        cx,
        app.debug_bounds("link-completion-option-0")
            .unwrap()
            .center(),
    );
    assert!(app.debug_bounds("kanban-editor").is_some());
    assert!(app.debug_bounds("link-completion").is_none());
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    let saved = provider.read("", Path::new("Boards/Outline.md")).unwrap();
    assert!(saved.contains("Harbour]]"), "{saved}");
    let link = app.debug_bounds("plugin-links/card-title").unwrap();
    let at = gpui::point(link.left() + px(10.), link.center().y);
    touch_at(cx, handle, at, true);
    assert!(app.debug_bounds("wiki-preview-card").is_some());
    assert!(app.debug_bounds("kanban-trash").is_none());
    handle
        .update(cx, |view, window, cx| view.mobile_back(window, cx))
        .unwrap();
    app.run_until_parked();
    tap_at(cx, gpui::point(link.left() + px(10.), link.center().y));
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(PORT)));
        })
        .unwrap();
}

#[gpui::test]
fn whiteboard_touch_draw_move_and_edit(cx: &mut TestAppContext) {
    use gpui::{TouchPhase, point};
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    crate::plugins::test_fixtures::install_canvas_fixture(&files.path().join("config"));
    let handle = open_story(cx, files.path(), &provider);
    let key = handle
        .update(cx, |view, _, _| {
            view.templates
                .find_local("official.canvas.whiteboard")
                .unwrap()
                .0
        })
        .unwrap();
    submit_field(cx, handle, Form::New(key), "Sketch");
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    let tap_at = |cx: &mut TestAppContext, pos| {
        dispatch_touch(cx, handle, TouchPhase::Started, pos);
        dispatch_touch(cx, handle, TouchPhase::Ended, pos);
        cx.run_until_parked();
    };
    let tool = app.debug_bounds("wb-tool/rect").unwrap().center();
    tap_at(cx, tool);
    let from = point(px(64.), px(170.));
    let to = point(px(216.), px(260.));
    drag_touch(cx, handle, from, to, false);
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    let file = Path::new("Boards/Sketch.md");
    let saved = provider.read("", file).unwrap();
    assert!(saved.contains("rect"), "{saved}");
    let center = point(px(140.), px(215.));
    let moved = point(px(205.), px(302.));
    drag_touch(cx, handle, center, moved, false);
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    assert_ne!(saved, provider.read("", file).unwrap());
    assert!(app.debug_bounds("wb-inline-editor").is_none());
    tap_at(cx, moved);
    let edit = app.debug_bounds("wb-inline-editor").unwrap();
    assert!(edit.contains(&moved), "{edit:?}");
    app.simulate_resize(size(px(360.), px(260.)));
    // Repaint with the new canvas bounds after the keyboard or toolbar resizes it.
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.run_until_parked();
    let input = app.debug_bounds("wb-inline-editor").unwrap();
    assert!(input.bottom() < px(260.), "{input:?}");
    cx.simulate_input(handle.into(), "[[");
    app.run_until_parked();
    let menu = app.debug_bounds("link-completion").unwrap();
    assert!(
        menu.bottom() <= input.top() || menu.top() >= input.bottom(),
        "{menu:?} {input:?}"
    );
    cx.simulate_input(handle.into(), "Pla");
    app.run_until_parked();
    tap_at(
        cx,
        app.debug_bounds("link-completion-option-0")
            .unwrap()
            .center(),
    );
    assert!(app.debug_bounds("wb-inline-editor").is_some());
    assert!(app.debug_bounds("link-completion").is_none());
    tap_at(cx, from);
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    assert!(app.debug_bounds("wb-inline-editor").is_none());
    let saved = provider.read("", file).unwrap();
    assert!(saved.contains("Plan]]"), "{saved}");
    app.simulate_resize(size(px(360.), px(640.)));
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.run_until_parked();
    tap_at(cx, moved);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(PLAN)));
        })
        .unwrap();
    tap_at(cx, point(px(26.), px(27.)));
    app.run_until_parked();
    assert!(app.debug_bounds("wb-tool/rect").is_some());
    assert!(app.debug_bounds("mobile-reveal-bars").is_none());
    tap_at(cx, point(px(26.), px(27.)));
    assert!(app.debug_bounds("wb-tool/rect").is_none());
}

#[gpui::test]
fn sprint_panel_opens_and_closes_on_mobile(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    crate::plugins::test_fixtures::install_writing_sprints_fixture(&files.path().join("config"));
    let (handle, _) = open_local_draft(cx, files.path());
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    tap(&mut app, "mobile-panel/official.writing-sprints:timer");
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-countdown").is_some());
    handle
        .update(cx, |view, window, cx| view.mobile_back(window, cx))
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-countdown").is_none());
    assert!(
        app.debug_bounds("mobile-panel/official.writing-sprints:timer")
            .is_some()
    );
}

#[gpui::test]
fn mindmap_fits_phone_and_renames_inside_topic(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    crate::plugins::test_fixtures::install_canvas_fixture(&files.path().join("config"));
    let handle = open_story(cx, files.path(), &provider);
    let key = handle
        .update(cx, |view, _, _| {
            view.templates
                .find_local("official.canvas.mindmap")
                .unwrap()
                .0
        })
        .unwrap();
    submit_field(cx, handle, Form::New(key), "Ideas");
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.dispatch_plugin_action(
                0,
                "official.canvas",
                "add",
                Some("root".into()),
                window,
                cx,
            );
        })
        .unwrap();
    // Repaint with the new canvas bounds after the keyboard or toolbar resizes it.
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.run_until_parked();
    let branch = app.debug_bounds("map-topic/topic-1").unwrap();
    assert!(branch.right() <= px(360.));
    assert!(app.debug_bounds("map-topic/root").unwrap().left() >= px(0.));
    dispatch_touch(cx, handle, gpui::TouchPhase::Started, branch.center());
    dispatch_touch(cx, handle, gpui::TouchPhase::Ended, branch.center());
    app.run_until_parked();
    let input = app.debug_bounds("map-inline-editor").unwrap();
    assert!(branch.contains(&input.center()));
    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "[[Mir");
    app.run_until_parked();
    tap(&mut app, "link-completion-option-0");
    app.run_until_parked();
    assert!(app.debug_bounds("map-inline-editor").is_some());
    assert!(app.debug_bounds("link-completion").is_none());
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    assert!(app.debug_bounds("map-inline-editor").is_none());
    let saved = provider.read("", Path::new("Boards/Ideas.md")).unwrap();
    assert!(saved.contains("Mira]]"), "{saved}");
    let pos = app.debug_bounds("plugin-links/topic").unwrap().center();
    touch_at(cx, handle, pos, true);
    assert!(app.debug_bounds("wiki-preview-card").is_some());
    assert!(app.debug_bounds("map-inline-editor").is_none());
    handle
        .update(cx, |view, window, cx| view.mobile_back(window, cx))
        .unwrap();
    app.run_until_parked();
    dispatch_touch(cx, handle, gpui::TouchPhase::Started, pos);
    dispatch_touch(cx, handle, gpui::TouchPhase::Ended, pos);
    app.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(Path::new(PERSON)));
        })
        .unwrap();
}

#[gpui::test]
fn smart_typography_does_not_corrupt_short_plugin_json_saves_on_mobile(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let board_path = "Boards/Empty.md";
    let marker = "<!-- twome: template local.mini.board -->\n";
    let initial = format!("{marker}{{\"shapes\":[],\"links\":[]}}");
    provider.write("", Path::new(board_path), None, &initial).unwrap();

    let pdir = files.path().join("config/plugins/mini");
    fs::create_dir_all(&pdir).unwrap();
    fs::write(
        pdir.join("plugin.toml"),
        r#"
version = 2
id = "local.mini"
name = "Mini"
entry = "main.lua"
permissions = ["editor.write"]

[[templates]]
id = "board"
name = "Mini Board"
default_folder = "Boards"
starter = "board.md"

[[views]]
id = "board"
name = "Mini Board"
placement = "page"
template = "board"
handler = "render_board"
"#,
    )
    .unwrap();
    fs::write(pdir.join("board.md"), "{\"shapes\":[],\"links\":[]}").unwrap();
    fs::write(
        pdir.join("main.lua"),
        r#"
function render_board()
    return stwdiu.ui.button("Save", "save")
end
function on_action(action)
    if action == "save" then
        stwdiu.editor.set_text('{"shapes":[],"links":[]}')
    end
end
"#,
    )
    .unwrap();

    let handle = open_story(cx, files.path(), &provider);
    let app = VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.appearance.layout.smart_typography = true;
            view.follow_mobile(PathBuf::from(board_path), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.dispatch_plugin_action(0, "local.mini", "save", None, window, cx);
        })
        .unwrap();
    cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
    app.run_until_parked();
    let saved = provider.read("", Path::new(board_path)).unwrap();
    assert!(
        saved.contains("{\"shapes\":[],\"links\":[]}"),
        "smart typography corrupted plugin JSON: {saved:?}"
    );
}

#[test]
fn android_style_plugin_import_uses_list_plugin_files_without_polluting_list() {
    struct FilteredProvider {
        files: std::collections::BTreeMap<PathBuf, String>,
    }
    impl VaultProvider for FilteredProvider {
        fn check_access(&self, _: &str) -> Result<()> { Ok(()) }
        fn pick(&self) -> Result<Option<(String, String)>> { Ok(None) }
        fn pick_template_folder(&self) -> Result<Option<String>> { Ok(Some("tree".into())) }
        fn pick_image(&self, _: &Path) -> Result<bool> { Ok(false) }
        fn read_image(&self, _: &str, _: &Path, _: &Path) -> Result<()> { Ok(()) }
        fn create_image(&self, _: &str, _: &Path, _: &Path) -> Result<()> { Ok(()) }
        fn list(&self, _: &str, _: &Path) -> Result<Vec<FolderItem>> {
            // Mirror VaultDocuments.java: ordinary list() omits .toml and .lua files.
            Ok(self
                .files
                .keys()
                .filter(|p| p.extension().is_some_and(|e| e == "md"))
                .map(|p| FolderItem {
                    name: p.to_string_lossy().into_owned(),
                    folder: false,
                    version: None,
                })
                .collect())
        }
        fn list_plugin_files(&self, _: &str, _: &Path) -> Result<Vec<FolderItem>> {
            Ok(self
                .files
                .keys()
                .map(|p| FolderItem {
                    name: p.to_string_lossy().into_owned(),
                    folder: false,
                    version: None,
                })
                .collect())
        }
        fn read(&self, _: &str, path: &Path) -> Result<String> {
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("missing {}", path.display()))
        }
        fn optional(&self, _: &str, path: &Path) -> Result<Option<String>> {
            Ok(self.files.get(path).cloned())
        }
        fn trash(&self, _: &str, _: &Path) -> Result<()> { Ok(()) }
        fn write(&self, _: &str, _: &Path, _: Option<&str>, _: &str) -> Result<()> { Ok(()) }
        fn remove(&self, _: &str, _: &Path, _: &str) -> Result<()> { Ok(()) }
        fn create_folder(&self, _: &str, _: &Path) -> Result<()> { Ok(()) }
        fn forget(&self, _: &str) -> Result<()> { Ok(()) }
    }

    let config = tempfile::tempdir().unwrap();
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        PathBuf::from("plugin.toml"),
        "version = 2\nid = \"local.filtered\"\nname = \"Filtered\"\nentry = \"main.lua\"\n[[templates]]\nid = \"card\"\nname = \"Card\"\nstarter = \"starter.md\"\n".into(),
    );
    files.insert(PathBuf::from("main.lua"), "function ping() return 'ok' end".into());
    files.insert(PathBuf::from("starter.md"), "# {{title}}\n".into());
    let provider = FilteredProvider { files };

    assert!(provider.list("", Path::new("")).unwrap().iter().all(|i| i.name.ends_with(".md")));
    let imported = crate::mobile_storage::import_template(&provider, config.path()).unwrap();
    assert!(imported);
    let reg = crate::plugins::PluginRegistry::load(config.path(), None);
    assert!(reg.errors.is_empty(), "{:?}", reg.errors);
    assert!(reg.plugin("local.filtered").is_some());
}

#[test]
fn mobile_dictionary_download_preserves_latin1_bytes_without_curl() {
    let files = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let entry = crate::spellcheck::downloadable_dictionary("de_DE").unwrap();
    let aff_url = format!(
        "{}/{}.aff",
        "https://raw.githubusercontent.com/LibreOffice/dictionaries/master", entry.remote_stem
    );
    let dic_url = format!(
        "{}/{}.dic",
        "https://raw.githubusercontent.com/LibreOffice/dictionaries/master", entry.remote_stem
    );
    // Include Latin-1 byte 0xe4 ('ä'), which is invalid UTF-8 and would corrupt via http_get.
    let aff = b"SET ISO8859-1\nTRY ae\xe4\n".to_vec();
    let dic = b"2\nHaus\nH\xe4user\n".to_vec();
    provider.remote_files.lock().unwrap().insert(aff_url, aff.clone());
    provider.remote_files.lock().unwrap().insert(dic_url, dic.clone());

    let info = crate::spellcheck::download_dictionary(config.path(), entry, Some(&*provider))
        .unwrap();
    assert_eq!(info.code, "de_DE");
    assert_eq!(fs::read(&info.aff).unwrap(), aff);
    assert_eq!(fs::read(&info.dic).unwrap(), dic);
}

#[gpui::test]
fn mobile_metadata_sync_merges_dictionary_and_plugin_effects_use_saf(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    provider
        .write("", Path::new(".twome/dictionary.txt"), None, "alpha\nbeta\n")
        .unwrap();
    let sessions = crate::mobile_storage::Sessions::default();
    let root = files.path().join("linked/1/work");
    fs::create_dir_all(root.join(".twome")).unwrap();
    assert!(sessions.pull(&*provider, "", &root, None).unwrap());
    // Simulate concurrent edit on device B vs device A: push merges lines.
    provider
        .write(
            "",
            Path::new(".twome/dictionary.txt"),
            Some("alpha\nbeta\n"),
            "alpha\nbeta\ngamma\n",
        )
        .unwrap();
    fs::write(root.join(".twome/dictionary.txt"), "alpha\nbeta\ndelta\n").unwrap();
    sessions.push_metadata(&*provider, "", &root).unwrap();
    let merged = provider.read("", Path::new(".twome/dictionary.txt")).unwrap();
    for word in ["alpha", "beta", "gamma", "delta"] {
        assert!(merged.contains(word), "missing {word} in {merged:?}");
    }

    // Verify plugin CreateDocument + WriteDocument batch through SAF on linked mobile vault.
    let pdir = files.path().join("config/plugins/writer");
    fs::create_dir_all(&pdir).unwrap();
    fs::write(
        pdir.join("plugin.toml"),
        r#"
version = 2
id = "local.writer"
name = "Writer"
entry = "main.lua"
permissions = ["vault.write"]

[[commands]]
id = "make_pair"
name = "Make pair"
handler = "make_pair"
"#,
    )
    .unwrap();
    fs::write(
        pdir.join("main.lua"),
        r##"
function make_pair()
    stwdiu.vault.create("Notes/One.md", "# One\n", false)
    stwdiu.vault.create("Notes/Two.md", "# Two\n", false)
end
"##,
    )
    .unwrap();
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            view.run_plugin_command(0, "local.writer:make_pair", window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.read("", Path::new("Notes/One.md")).unwrap(), "# One\n");
    assert_eq!(provider.read("", Path::new("Notes/Two.md")).unwrap(), "# Two\n");
}

#[gpui::test]
fn mobile_standalone_plugin_view_panels_and_mindmap_toolbar_work(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let pdir = files.path().join("config/plugins/multi");
    fs::create_dir_all(&pdir).unwrap();
    fs::write(
        pdir.join("plugin.toml"),
        r#"
version = 2
id = "local.multi"
name = "Multi"
entry = "main.lua"
permissions = ["editor.write"]

[[templates]]
id = "mm"
name = "Map"
default_folder = "Maps"
starter = "mm.md"

[[views]]
id = "dash"
name = "Dashboard"
placement = "page"
handler = "render_dash"

[[views]]
id = "mm"
name = "Map"
placement = "page"
template = "mm"
handler = "render_mm"

[[views]]
id = "panel-a"
name = "Panel A"
placement = "panel"
handler = "render_panel"

[[views]]
id = "panel-b"
name = "Panel B"
placement = "panel"
handler = "render_panel"
"#,
    )
    .unwrap();
    fs::write(pdir.join("mm.md"), "# Map").unwrap();
    fs::write(
        pdir.join("main.lua"),
        r#"
function render_dash()
    return stwdiu.ui.heading(2, "Mobile Dashboard")
end
function render_panel()
    return stwdiu.ui.text("Panel ready")
end
function render_mm()
    local added = stwdiu.state.get("added", false)
    local kids = added and { { key = "k1", text = "Child" } } or {}
    return stwdiu.ui.mindmap(
        { key = "root", text = "Root", children = kids },
        { id = "mm", on_add = "add", on_select = "sel", on_rename = "ren", on_remove = "rem", on_viewport = "vp" }
    )
end
function on_action(action, payload)
    if action == "add" then
        stwdiu.state.set("added", true)
    end
end
"#,
    )
    .unwrap();
    provider
        .write("", Path::new("Texts/Note.md"), None, "# Note\n\nBody.")
        .unwrap();
    provider
        .write(
            "",
            Path::new("Maps/Test.md"),
            None,
            "<!-- twome: template local.multi.mm -->\n# Map",
        )
        .unwrap();
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);

    // 1. Standalone page view opens on mobile and navigates Back to Home.
    handle
        .update(cx, |view, window, cx| {
            view.open_plugin_view(0, "local.multi:dash", false, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-view/local.multi:dash").is_some());
    handle
        .update(cx, |view, window, cx| {
            view.mobile_back(window, cx);
            assert!(matches!(view.phone().library.current, Location::Home { .. }));
        })
        .unwrap();

    // 2. Two plugin panel buttons are both visible on mobile editor header (not clipped at 44px).
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(PathBuf::from("Texts/Note.md"), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    let a = app.debug_bounds("mobile-panel/local.multi:panel-a");
    let b = app.debug_bounds("mobile-panel/local.multi:panel-b");
    assert!(a.is_some() && b.is_some(), "panel buttons missing: {a:?} {b:?}");
    assert!(b.unwrap().left() >= a.unwrap().right() - px(2.), "panel B overlaps/clipped");

    // 3. MindMap touch toolbar adds a child without a hardware keyboard.
    handle
        .update(cx, |view, window, cx| {
            view.follow_mobile(PathBuf::from("Maps/Test.md"), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("map-toolbar").is_some());
    tap(&mut app, "map-tool/add-child");
    app.run_until_parked();
    assert!(app.debug_bounds("map-topic/k1").is_some());
}

#[gpui::test]
fn mobile_kanban_moodboard_modules_pinch_and_back_navigation(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let handle = cx.open_window(size(px(390.), px(844.)), |window, cx| {
        Workspace::mobile(
            files.path().to_owned(),
            Arc::new(FakeProvider::default()),
            window,
            cx,
        )
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);

    // 1. Create a local mobile vault and confirm Built-in modules appear in Settings even when
    //    the official plugin registry is off.
    let (kanban_path, board_path, sub_path) = handle
        .update(cx, |view, window, cx| {
            view.create_mobile_local_vault("GameDev", window, cx);
            assert!(!view.official_plugins_enabled);
            view.open_settings_tab(crate::workspace::settings::Tab::Plugins, window, cx);
            (PathBuf::new(), PathBuf::new(), PathBuf::new())
        })
        .unwrap();
    let _ = (kanban_path, board_path, sub_path);
    app.run_until_parked();
    assert!(
        app.debug_bounds("module-toggle-moodboards").is_some(),
        "Built-in Moodboards toggle must be visible on mobile even with official catalog off"
    );
    assert!(
        app.debug_bounds("module-toggle-kanban").is_some(),
        "Built-in Kanban toggle must be visible on mobile even with official catalog off"
    );

    // Enable both modules by tapping the mobile chips, then close Settings.
    tap(&mut app, "module-toggle-moodboards");
    app.run_until_parked();
    tap(&mut app, "module-toggle-kanban");
    app.run_until_parked();

    let (kanban_path, board_path, sub_path, note_id) = handle
        .update(cx, |view, window, cx| {
            assert!(view.module_enabled(crate::vault::VaultModule::Moodboards));
            assert!(view.module_enabled(crate::vault::VaultModule::Kanban));
            view.mobile_back(window, cx);

            let vault = view.vault.as_mut().unwrap();
            let wiki_root = vault.create_wiki("World", "Game lore").unwrap();
            let enemies = vault
                .create_wiki_category(&wiki_root, "Enemies", "Foes")
                .unwrap();
            vault.create_in(Kind::Wiki, &enemies, "Slime").unwrap();
            vault.create_in(Kind::Wiki, &enemies, "Golem").unwrap();

            let kanban_path = vault
                .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Sprint")
                .unwrap();
            vault
                .create_kanban_card_from_wiki_category(&kanban_path, "backlog", &enemies)
                .unwrap();

            let board_path = vault
                .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Art")
                .unwrap();
            let mut board = vault.moodboards[&board_path].0.clone();
            let note_id = board.add_item(crate::moodboard::BoardItem {
                kind: crate::moodboard::BoardItemKind::Note,
                title: Some("Pillar".into()),
                text: Some("Moody lighting".into()),
                x: 60.0,
                y: 80.0,
                w: 220.0,
                h: 120.0,
                ..Default::default()
            });
            vault.save_moodboard(&board_path, board).unwrap();
            let (sub_path, _) = vault
                .create_sub_moodboard(&board_path, "Biomes", 60.0, 240.0)
                .unwrap();
            (kanban_path, board_path, sub_path, note_id)
        })
        .unwrap();
    app.run_until_parked();

    // 2. Navigate to Mobile Kanban, test lane switching, checklist collapse, Card Sheet, List view, Back.
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Kanban(kanban_path.clone()), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-kanban-page").is_some());
    assert!(app.debug_bounds("mobile-kanban-lanes").is_some());
    assert!(app.debug_bounds("mobile-kanban-card/enemies").is_some());

    // Toggle checklist collapse on the mobile card.
    tap(&mut app, "mobile-kanban-chk-toggle/enemies");
    app.run_until_parked();
    tap(&mut app, "mobile-kanban-chk-toggle/enemies");
    app.run_until_parked();

    // Tap the card title to open the full Mobile Card Sheet, then Back closes sheet first.
    tap(&mut app, "mobile-kanban-card-title/enemies");
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-kanban-card-sheet").is_some());
    handle
        .update(cx, |view, window, cx| {
            view.mobile_back(window, cx);
            assert!(matches!(
                view.phone().library.current,
                Location::Kanban { .. }
            ));
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-kanban-card-sheet").is_none());

    // Switch to In Progress lane, then List view.
    tap(&mut app, "mobile-kanban-lane/in-progress");
    app.run_until_parked();
    tap(&mut app, "mobile-kanban-mode-toggle");
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-kanban-list").is_some());

    // 3. Navigate to Mobile Moodboard, test dock, pinch zoom, selection bar, sub-board breadcrumbs, Back.
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Moodboard(board_path.clone()), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-moodboard-page").is_some());
    assert!(app.debug_bounds("mobile-moodboard-dock").is_some());
    assert!(app.debug_bounds("mobile-moodboard-capture").is_some());

    // Android starts with a raw contact, then reports a pinch. A claimed
    // pinch cancels the contact even if it has already begun panning.
    let canvas = app.debug_bounds("moodboard-canvas").unwrap();
    let center = canvas.center();
    let finger = center + gpui::point(px(50.), px(0.));
    dispatch_touch(cx, handle, gpui::TouchPhase::Started, finger);
    dispatch_touch(
        cx,
        handle,
        gpui::TouchPhase::Moved,
        finger + gpui::point(px(20.), px(0.)),
    );
    let viewport = |cx: &mut TestAppContext| {
        handle
            .update(cx, |view, _, _| view.moodboard_panes[0].viewport)
            .unwrap()
    };
    let before = viewport(cx);
    let local = center - canvas.origin;
    let anchor = before.to_canvas((local.x.into(), local.y.into()));
    pinch_board(cx, handle, finger, center);
    app.run_until_parked();
    let after = viewport(cx);
    let (x, y) = after.to_view(anchor);
    assert!((after.zoom - before.zoom * 1.35).abs() < 0.001);
    assert!((x - f32::from(local.x) - 24.).abs() < 0.01);
    assert!((y - f32::from(local.y) + 35.).abs() < 0.01);

    // Select a card and verify mobile contextual selection bar appears, then drill into sub-board.
    handle
        .update(cx, |view, _, cx| {
            view.moodboard_panes[0].selected =
                Some(crate::workspace::moodboard_view::BoardSelection::Item(note_id.clone()));
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-moodboard-selection").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.open_sub_moodboard(0, &board_path, sub_path.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("mobile-moodboard-breadcrumbs").is_some());

    // 4. Disabling Moodboards module while on a Mobile Moodboard cleanly returns to Mobile Home.
    handle
        .update(cx, |view, window, cx| {
            view.set_vault_module(crate::vault::VaultModule::Moodboards, false, window, cx);
            assert!(matches!(view.phone().library.current, Location::Home { .. }));
        })
        .unwrap();
}

#[gpui::test]
#[cfg(target_os = "linux")]
fn mobile_update_uses_android_default_and_installer_dropdown(cx: &mut TestAppContext) {
    use crate::config::{AndroidInstaller, android_installer};

    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let config = files.path().join("config");
    let provider = Arc::new(FakeProvider::default());
    provider.update_available.store(true, Ordering::Relaxed);
    provider.valid_download.store(true, Ordering::Relaxed);
    provider.expect_system_install.store(true, Ordering::Relaxed);
    let handle = cx.open_window(size(px(360.), px(640.)), |window, cx| {
        Workspace::mobile(files.path().to_owned(), provider.clone(), window, cx)
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    tap(&mut app, "review-update");
    app.run_until_parked();

    assert!(app.debug_bounds("android-installer-picker").is_some());
    assert!(app.debug_bounds("android-installer-session").is_none());
    assert!(app.debug_bounds("android-installer-system").is_none());
    for (selector, expected) in [
        (None, AndroidInstaller::AndroidDefault),
        (Some("context-menu/action/Ask every time"), AndroidInstaller::System),
        (
            Some("context-menu/action/Example Installer"),
            AndroidInstaller::App("org.example.installer".into()),
        ),
        (Some("context-menu/action/Android default"), AndroidInstaller::AndroidDefault),
    ] {
        if let Some(selector) = selector {
            tap(&mut app, "android-installer-picker");
            tap(&mut app, selector);
            app.run_until_parked();
        }
        assert_eq!(android_installer(&config), expected);
        tap(&mut app, "install-update");
        app.run_until_parked();
        assert!(!provider.permission_requested.load(Ordering::Relaxed));
        assert_eq!(provider.install_mode.lock().unwrap().take(), Some(expected));
    }
}

#[gpui::test]
fn linked_card_sheet_writes_through_provider_without_loading(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story(files.path(), BOOK);
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let board = vault.create_kanban(Path::new("Kanban"), "Alpha").unwrap();
    let path = vault
        .create_kanban_card(
            &board,
            "backlog",
            crate::kanban::KanbanCard::parse("", "ship").unwrap(),
        )
        .unwrap();
    provider.docs.lock().unwrap().extend([
        (board.clone(), vault.kanbans[&board].1.clone()),
        (path.clone(), vault.entries[&path].text.clone()),
    ]);
    let handle = open_story(cx, files.path(), &provider);
    handle
        .update(cx, |view, window, cx| {
            assert!(view.linked_mobile());
            assert!(view.vault.as_ref().unwrap().kanbans.contains_key(&board));
            view.navigate(0, Page::Kanban(board.clone()), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.open_kanban_card_drawer(0, board.clone(), "ship".into(), window, cx);
            let d = view.native_kanban[0].drawer.as_mut().unwrap();
            d.body_input.update(cx, |i, cx| {
                i.set_text("important draft\n- [ ] Approve", window, cx)
            });
            d.dirty = true;
            assert!(view.flush_kanban_drawer(0, cx));
            let source = view.vault.as_ref().unwrap().entries[&path]
                .text
                .replace("[ ] Approve", "[x] Approve");
            view.save_rendered_markdown(&path, source, window, cx)
                .unwrap();
            let d = view.native_kanban[0].drawer.as_ref().unwrap();
            assert!(d.body_input.read(cx).text().contains("[x] Approve"));
            assert!(view.board_save_pending());
            assert!(!view.phone().loading);
        })
        .unwrap();
    cx.run_until_parked();
    let saved = provider.read("", &path).unwrap();
    assert!(saved.contains("important draft"));
    assert!(saved.contains("[x] Approve"));
}

#[gpui::test]
fn retry_photo_after_failed_manifest_write(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let board = PathBuf::from("Boards/Art/board.toml");
    let model = crate::moodboard::Moodboard::new("Art");
    let raw = model.to_toml().unwrap();
    provider
        .docs
        .lock()
        .unwrap()
        .insert(board.clone(), raw.clone());
    let handle = open_story(cx, files.path(), &provider);
    *provider.fail_write.lock().unwrap() = Some(board.clone());
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Moodboard(board.clone()), window, cx);
            view.insert_moodboard_asset(
                0,
                &board,
                Some("Photo"),
                "png",
                b"picture",
                (130., 100.),
                cx,
            )
            .unwrap();
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.images.lock().unwrap().len(), 1);
    assert_eq!(provider.read("", &board).unwrap(), raw);
    *provider.fail_write.lock().unwrap() = None;
    // A different file at that name must never be accepted or overwritten.
    let asset = provider
        .images
        .lock()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    provider
        .images
        .lock()
        .unwrap()
        .insert(asset.clone(), b"other".to_vec());
    handle
        .update(cx, |view, _, cx| view.write_next_board_patch(cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.images.lock().unwrap()[&asset], b"other");
    assert_eq!(provider.read("", &board).unwrap(), raw);
    handle
        .update(cx, |view, _, _| {
            assert!(view.phone().boards.error.is_some())
        })
        .unwrap();
    provider
        .images
        .lock()
        .unwrap()
        .insert(asset, b"picture".to_vec());
    handle
        .update(cx, |view, _, cx| view.write_next_board_patch(cx))
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert!(
                view.phone().boards.error.is_none(),
                "retry failed {:?}",
                view.phone().boards.error
            )
        })
        .unwrap();
    assert_ne!(provider.read("", &board).unwrap(), raw);
}

#[gpui::test]
fn linked_boards_accept_rapid_edits_retry_and_defer_navigation(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let board = PathBuf::from("Boards/Art/board.toml");
    let model = crate::moodboard::Moodboard::new("Art");
    let raw = model.to_toml().unwrap();
    provider
        .docs
        .lock()
        .unwrap()
        .insert(board.clone(), raw.clone());
    let handle = open_story(cx, files.path(), &provider);
    *provider.fail_write.lock().unwrap() = Some(board.clone());
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Moodboard(board.clone()), window, cx);
            for i in 1..=4 {
                let mut next = view.vault.as_ref().unwrap().moodboards[&board].0.clone();
                next.title = format!("Revision {i}");
                view.apply_board_edit(cx, |v| v.save_moodboard(&board, next))
                    .unwrap();
                assert!(!view.phone().loading);
            }
            view.mobile_back(window, cx);
            assert!(matches!(
                view.phone().library.current,
                Location::Moodboard { .. }
            ));
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(provider.read("", &board).unwrap(), raw);
    *provider.fail_write.lock().unwrap() = None;
    handle
        .update(cx, |view, window, cx| {
            assert!(view.phone().boards.error.is_some());
            assert_eq!(
                view.vault.as_ref().unwrap().moodboards[&board].0.title,
                "Revision 4"
            );
            view.write_next_board_patch(cx);
            view.mobile_back(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(provider.read("", &board).unwrap().contains("Revision 4"));
    handle
        .update(cx, |view, _, _| {
            assert!(!view.board_save_pending());
            assert!(matches!(
                view.phone().library.current,
                Location::Home { .. }
            ));
        })
        .unwrap();
}

#[gpui::test]
fn mobile_board_controls_create_edit_move_draw_and_connect_by_touch(cx: &mut TestAppContext) {
    use crate::moodboard::{BoardItem, BoardItemKind, Moodboard};
    use gpui::point;
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let board = PathBuf::from("Boards/Art/board.toml");
    let kanban = PathBuf::from("Kanban/Work/kanban.toml");
    let mut model = Moodboard::new("Art");
    model.add_item(BoardItem {
        kind: BoardItemKind::Note,
        x: 20.,
        y: 18.,
        w: 150.,
        h: 98.,
        title: Some("Reference".into()),
        ..Default::default()
    });
    provider.docs.lock().unwrap().extend([
        (board.clone(), model.to_toml().unwrap()),
        (
            kanban.clone(),
            crate::kanban::KanbanBoard::new("Work").to_toml().unwrap(),
        ),
    ]);
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    let touch = |app: &mut VisualTestContext, cx: &mut TestAppContext, selector: &'static str| {
        let bounds = app
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(360.),
            "{selector} {bounds:?}"
        );
        touch_at(cx, handle, bounds.center(), false);
        app.run_until_parked();
    };
    handle
        .update(cx, |v, w, cx| {
            v.navigate(0, Page::Kanban(kanban.clone()), w, cx)
        })
        .unwrap();
    app.run_until_parked();
    touch(&mut app, cx, "mobile-kanban-add-card");
    cx.simulate_input(handle.into(), "Paint");
    app.run_until_parked();
    touch(&mut app, cx, "mobile-kanban-save-card");
    assert!(app.debug_bounds("mobile-kanban-card/paint").is_some());
    touch(&mut app, cx, "mobile-kanban-card-actions/paint");
    assert!(app.debug_bounds("context-menu/action/Delete card").is_none());
    touch(&mut app, cx, "context-menu/action/Move to In Progress");
    assert!(app.debug_bounds("mobile-kanban-card/paint").is_none());
    touch(&mut app, cx, "mobile-kanban-lane/in-progress");
    assert!(app.debug_bounds("mobile-kanban-card/paint").is_some());
    assert!(
        provider
            .read("", Path::new("Kanban/Work/cards/paint.md"))
            .unwrap()
            .contains("Paint")
    );
    handle
        .update(cx, |v, w, cx| {
            v.navigate(0, Page::Moodboard(board.clone()), w, cx)
        })
        .unwrap();
    app.run_until_parked();
    touch(&mut app, cx, "mobile-moodboard-capture");
    touch(&mut app, cx, "mobile-add-Note");
    assert!(app.debug_bounds("mobile-moodboard-editor").is_some());
    cx.simulate_input(handle.into(), "New sketch");
    app.run_until_parked();
    touch(&mut app, cx, "mobile-moodboard-save");
    let read = || Moodboard::parse(&provider.read("", &board).unwrap()).unwrap();
    let saved = read();
    let note = saved.items.last().unwrap();
    assert_eq!(note.text.as_deref(), Some("New sketch"));
    let origin = app.debug_bounds("moodboard-canvas").unwrap().origin;
    let center = origin + point(px(note.x + note.w / 2.), px(note.y + note.h / 2.));
    assert!((center.x - px(180.)).abs() < px(15.));
    let moved = center + point(px(25.), px(65.));
    drag_touch(cx, handle, center, moved, false);
    assert!((read().items.last().unwrap().x - note.x - 25.).abs() < 1.);
    let grip = moved + point(px(note.w / 2. - 10.), px(note.h / 2. - 10.));
    drag_touch(cx, handle, grip, grip + point(px(18.), px(20.)), false);
    let resized = read();
    let resized = resized.items.last().unwrap();
    assert!((resized.w - note.w - 18.).abs() < 1.);
    assert!((resized.h - note.h - 20.).abs() < 1.);
    touch(&mut app, cx, "mobile-mb-tool-draw");
    drag_touch(
        cx,
        handle,
        origin + point(px(20.), px(150.)),
        origin + point(px(120.), px(174.)),
        false,
    );
    assert_eq!(read().strokes.len(), 1);
    touch(&mut app, cx, "mobile-mb-tool-connect");
    drag_touch(cx, handle, origin + point(px(100.), px(70.)), moved, false);
    let saved = read();
    assert_eq!(saved.links.len(), 1);
    assert!(matches!(
        saved.links[0].to,
        crate::moodboard::ConnectorEndpoint::Attached { .. }
    ));
}

#[gpui::test]
fn failed_board_write_can_be_recovered_in_a_private_vault(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let board = PathBuf::from("Boards/Art/board.toml");
    let mut model = crate::moodboard::Moodboard::new("Art");
    let original = model.to_toml().unwrap();
    provider
        .docs
        .lock()
        .unwrap()
        .insert(board.clone(), original.clone());
    let handle = open_story(cx, files.path(), &provider);
    *provider.fail_write.lock().unwrap() = Some(board.clone());
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Moodboard(board.clone()), window, cx);
            model.title = "Local revision".into();
            view.apply_board_edit(cx, |v| v.save_moodboard(&board, model))
                .unwrap();
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert!(view.phone().boards.error.is_some());
            view.recover_boards(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            let id = view.phone().library.current.id().unwrap();
            assert!(view.is_local_vault(id));
            let vault = Vault::open(&view.mobile_vault_root(id).unwrap()).unwrap();
            assert_eq!(vault.moodboards[&board].0.title, "Local revision");
            assert!(!view.board_save_pending());
        })
        .unwrap();
    assert_eq!(provider.read("", &board).unwrap(), original);
}

#[gpui::test]
fn mobile_board_picker_links_existing_vault_files(cx: &mut TestAppContext) {
    use crate::{
        kanban::{KanbanBoard, KanbanCard},
        moodboard::{BoardItemKind, Moodboard},
    };
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    let board = PathBuf::from("Boards/Art/board.toml");
    let kanban = PathBuf::from("Kanban/Work/kanban.toml");
    provider.docs.lock().unwrap().extend([
        (board.clone(), Moodboard::new("Art").to_toml().unwrap()),
        (kanban.clone(), KanbanBoard::new("Work").to_toml().unwrap()),
    ]);
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    let touch = |app: &mut VisualTestContext, cx: &mut TestAppContext, selector: &'static str| {
        let bounds = app
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(360.),
            "{selector} {bounds:?}"
        );
        touch_at(cx, handle, bounds.center(), false);
        app.run_until_parked();
    };
    handle
        .update(cx, |v, w, cx| {
            v.navigate(0, Page::Kanban(kanban.clone()), w, cx)
        })
        .unwrap();
    app.run_until_parked();
    touch(&mut app, cx, "mobile-kanban-lane/in-progress");
    touch(&mut app, cx, "mobile-kanban-mode-toggle");
    touch(&mut app, cx, "mobile-kanban-from-file");
    assert!(app.debug_bounds("mobile-board-picker").is_some());
    cx.simulate_input(handle.into(), "texts/sec");
    app.run_until_parked();
    assert!(app.debug_bounds("board-file/Texts/First.md").is_none());
    touch(&mut app, cx, "board-file/Texts/Second.md");
    assert!(app.debug_bounds("mobile-kanban-list").is_some());
    let raw = provider
        .read("", Path::new("Kanban/Work/cards/second.md"))
        .unwrap();
    let card = KanbanCard::parse(&raw, "second").unwrap();
    assert_eq!(card.meta.column, "in-progress");
    assert_eq!(card.meta.links, ["../../../Texts/Second.md"]);
    touch(&mut app, cx, "mobile-kanban-open-link/second");
    handle
        .update(cx, |v, _, _| {
            assert_eq!(v.panes[0].document(), Some(Path::new(TWO)))
        })
        .unwrap();

    handle
        .update(cx, |v, w, cx| {
            v.navigate(0, Page::Moodboard(board.clone()), w, cx)
        })
        .unwrap();
    app.run_until_parked();
    touch(&mut app, cx, "mobile-moodboard-capture");
    touch(&mut app, cx, "mobile-moodboard-from-file");
    cx.simulate_input(handle.into(), "Art/board");
    app.run_until_parked();
    assert!(
        app.debug_bounds("board-file/Boards/Art/board.toml")
            .is_none()
    );
    handle.update(cx, |v, w, cx| v.mobile_back(w, cx)).unwrap();
    app.run_until_parked();
    touch(&mut app, cx, "mobile-moodboard-from-file");
    cx.simulate_input(handle.into(), "Mira");
    app.run_until_parked();
    touch(&mut app, cx, "board-file/Wiki/People/Mira.md");
    assert!(app.debug_bounds("mobile-moodboard-selection").is_some());
    let saved = Moodboard::parse(&provider.read("", &board).unwrap()).unwrap();
    assert_eq!(saved.items.len(), 1);
    let item = &saved.items[0];
    assert_eq!(item.kind, BoardItemKind::Doc);
    assert_eq!(item.path.as_deref(), Some("../../Wiki/People/Mira.md"));
    assert_eq!(item.title.as_deref(), Some("Mira"));
    assert!(!provider.read("", Path::new(PERSON)).unwrap().is_empty());
}

#[gpui::test]
fn mobile_template_board_picker_adds_linked_notes_and_cards(cx: &mut TestAppContext) {
    cx.update(contwr::init_for_tests);
    let files = tempfile::tempdir().unwrap();
    let provider = story_home(files.path());
    crate::plugins::test_fixtures::install_canvas_fixture(&files.path().join("config"));
    crate::plugins::test_fixtures::install_kanban_fixture(&files.path().join("config"));
    let handle = open_story(cx, files.path(), &provider);
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    for (template, title, button) in [
        ("official.canvas.whiteboard", "Sketch", "wb-from-file"),
        ("official.kanban.board", "Sprint", "kanban-from-file/1"),
    ] {
        let key = handle
            .update(cx, |v, _, _| v.templates.find_local(template).unwrap().0)
            .unwrap();
        submit_field(cx, handle, Form::New(key), title);
        app.run_until_parked();
        let at = app.debug_bounds(button).unwrap().center();
        touch_at(cx, handle, at, false);
        app.run_until_parked();
        assert!(
            app.debug_bounds("mobile-board-picker").is_some(),
            "{button}"
        );
        cx.simulate_input(handle.into(), "Plan");
        app.run_until_parked();
        let at = app
            .debug_bounds("board-file/Outlines/Plan.md")
            .unwrap()
            .center();
        touch_at(cx, handle, at, false);
        cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
        app.run_until_parked();
        assert!(app.debug_bounds("mobile-board-picker").is_none());
        let path = PathBuf::from(format!("Boards/{title}.md"));
        let saved = provider.read("", &path).unwrap();
        assert!(saved.contains("Plan]]"), "{saved}");
        if title == "Sketch" {
            // The linked note should track the moving zoom anchor even after
            // the first finger releases. The next one-finger pan still works.
            let note = "plugin-links/shape/s-1";
            let anchor = app.debug_bounds(note).unwrap().origin;
            let finger = gpui::point(px(310.), px(200.));
            dispatch_touch(cx, handle, gpui::TouchPhase::Started, finger);
            pinch_board(cx, handle, finger, anchor);
            app.run_until_parked();
            let moved = app.debug_bounds(note).unwrap().origin;
            assert!((moved.x - anchor.x - px(24.)).abs() < px(2.));
            assert!((moved.y - anchor.y + px(35.)).abs() < px(2.));
            dispatch_touch(cx, handle, gpui::TouchPhase::Started, finger);
            let down = finger + gpui::point(px(0.), px(20.));
            dispatch_touch(cx, handle, gpui::TouchPhase::Moved, down);
            dispatch_touch(cx, handle, gpui::TouchPhase::Cancelled, down);
            app.run_until_parked();
            assert!((app.debug_bounds(note).unwrap().origin.y - moved.y - px(20.)).abs() < px(2.));
            tap(&mut app, "wb-undo");
            cx.dispatcher.advance_clock(crate::workspace::AUTOSAVE);
            app.run_until_parked();
            assert!(!provider.read("", &path).unwrap().contains("Plan]]"));
        }
        handle.update(cx, |v, w, cx| v.mobile_back(w, cx)).unwrap();
        app.run_until_parked();
    }
}
