use super::*;
use crate::config::Preference;
use gpui::{KeyDownEvent, Keystroke, TestAppContext, px, size};

fn split_chapter_at_caret(cx: &mut TestAppContext, window: gpui::AnyWindowHandle) {
    cx.simulate_keystrokes(window, "ctrl-space");
    cx.simulate_input(window, "> Split chapter at caret");
    cx.simulate_keystrokes(window, "enter");
}

fn right_click(app: &mut gpui::VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    let modifiers = gpui::Modifiers::default();
    app.simulate_mouse_move(position, None, modifiers);
    app.simulate_event(gpui::MouseDownEvent {
        position,
        modifiers,
        button: gpui::MouseButton::Right,
        click_count: 1,
        first_mouse: false,
    });
    app.simulate_event(gpui::MouseUpEvent {
        position,
        modifiers,
        button: gpui::MouseButton::Right,
        click_count: 1,
    });
}

fn read_test_session(directory: &Path) -> Session {
    let mut session = Session::load(directory).unwrap();
    let device = config::device_id(directory).unwrap();
    for history in &mut session.vaults {
        history.load_portable(&device).unwrap();
    }
    session
}

#[gpui::test]
fn settings_color_picker_floats_over_palette(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::Settings, window, cx)
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(120));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let tab = app.debug_bounds("settings-appearance").unwrap();
    app.simulate_click(tab.center(), gpui::Modifiers::default());
    let swatch = app.debug_bounds("settings-swatch-Background").unwrap();
    let next_row = app.debug_bounds("settings-color-Pane background").unwrap();
    app.simulate_click(swatch.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("settings-color-popover").is_some());
    assert_eq!(
        app.debug_bounds("settings-color-Pane background").unwrap(),
        next_row
    );
    let before = config::Appearance::load(config.path())
        .unwrap()
        .palette_color(Preference::Background);
    let hue = app.debug_bounds("color-picker-hue").unwrap();
    app.simulate_click(hue.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("settings-color-popover").is_some());
    let saved = config::Appearance::load(config.path())
        .unwrap()
        .palette_color(Preference::Background);
    assert_ne!(saved, before);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.appearance.palette_color(Preference::Background), saved);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "escape");
    assert!(app.debug_bounds("settings-color-popover").is_none());
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::Settings)))
        })
        .unwrap();
    app.simulate_click(gpui::point(px(30.), px(400.)), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();
}

#[gpui::test]
fn panel_motion_reverses_without_jumping_and_honors_reduced_motion(cx: &mut TestAppContext) {
    let mut reveal = contwr::surfaces::Reveal::default();
    cx.update(|cx| assert!(reveal.set(true, cx)));
    cx.dispatcher.advance_clock(Duration::from_millis(38));
    let opening = cx.update(|cx| {
        let (amount, moving) = reveal.position(cx);
        assert!(moving && amount > 0. && amount < 1.);
        assert!(reveal.set(false, cx));
        assert_eq!(reveal.position(cx), (amount, true));
        amount
    });
    cx.dispatcher.advance_clock(Duration::from_millis(35));
    cx.update(|cx| {
        let (amount, moving) = reveal.position(cx);
        assert!(moving && amount > 0. && amount < opening);
        assert!(reveal.set(true, cx));
        assert_eq!(reveal.position(cx), (amount, true));
        cx.set_reduce_motion(true);
        assert_eq!(reveal.position(cx), (1., false));
        reveal.set(false, cx);
        assert_eq!(reveal.position(cx), (0., false));
    });
}

#[gpui::test]
fn settings_reduce_motion_is_live_and_survives_theme_changes(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::Settings, window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let tab = app.debug_bounds("settings-appearance").unwrap();
    app.simulate_click(tab.center(), gpui::Modifiers::default());
    let switch = app.debug_bounds("settings-reduce-motion").unwrap();
    app.simulate_click(switch.center(), gpui::Modifiers::default());
    app.update(|_, cx| assert!(cx.reduce_motion()));
    assert!(
        config::write_preset(config.path(), false)
            .unwrap()
            .layout
            .reduce_motion
    );
    cx.simulate_keystrokes(handle.into(), "escape");
    assert!(app.debug_bounds("toolbar-form").is_none());
    assert!(
        Appearance::load(config.path())
            .unwrap()
            .layout
            .reduce_motion
    );
}

#[gpui::test]
fn settings_corner_radius_applies_and_persists(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::Settings, window, cx)
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(120));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let tab = app.debug_bounds("settings-appearance").unwrap();
    app.simulate_click(tab.center(), gpui::Modifiers::default());
    let slider = app.debug_bounds("settings-slider-Corner radius").unwrap();
    app.simulate_click(slider.center(), gpui::Modifiers::default());
    cx.simulate_keystrokes(handle.into(), "home");
    app.update(|window, cx| {
        assert_eq!(
            contwr::theme::corner_radius(cx).to_pixels(window.rem_size()),
            px(0.)
        );
        assert_eq!(
            contwr::surfaces::page_radius(cx).to_pixels(window.rem_size()),
            px(0.)
        );
    });
    let saved = Appearance::load(config.path()).unwrap();
    assert_eq!(saved.layout.corner_radius, 0.);
}

#[gpui::test]
fn bookshelf_drag_persists_without_changing_vault_recency(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let first = directory.path().join("First draft");
    let second = directory.path().join("Research");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    let first = first.canonicalize().unwrap();
    let second = second.canonicalize().unwrap();
    // Load the format used before shelves existed.
    fs::write(
        config.path().join("session.toml"),
        format!("[[vaults]]\npath = {:?}\n[[vaults]]\npath = {:?}\n", first, second),
    )
    .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let modifiers = gpui::Modifiers::default();
    let add_vault = app.debug_bounds("add-vault-tile").unwrap().center();
    app.simulate_click(add_vault, modifiers);
    let menu = app.debug_bounds("context-menu-panel").unwrap();
    assert!(menu.contains(&app.debug_bounds("context-menu/open-folder/Open folder").unwrap().center()));
    assert!(menu.contains(&app.debug_bounds("context-menu/create-vault/New vault").unwrap().center()));
    cx.simulate_keystrokes(handle.into(), "escape");
    assert!(app.debug_bounds("context-menu-panel").is_none());

    let new_shelf = app.debug_bounds("new-shelf").unwrap().center();
    app.simulate_click(new_shelf, modifiers);
    let input = app.debug_bounds("shelf-name-input").unwrap();
    let shelf = app.debug_bounds("bookshelf-1").unwrap();
    assert_eq!(input.top(), shelf.top());
    assert_eq!(read_test_session(config.path()).shelves[1].name, "New shelf");
    handle
        .update(cx, |view, _, cx| {
            let input = view.form_input.read(cx);
            assert_eq!(input.text(), "New shelf");
            assert_eq!(input.selection(), 0.."New shelf".len());
        })
        .unwrap();
    cx.simulate_input(handle.into(), "In progress");
    cx.simulate_keystrokes(handle.into(), "enter");
    let drag = |app: &mut gpui::VisualTestContext, from, to| {
        app.simulate_mouse_move(from, None, modifiers);
        app.simulate_event(gpui::MouseDownEvent {
            position: from,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count: 1,
            first_mouse: false,
        });
        app.simulate_mouse_move(to, gpui::MouseButton::Left, modifiers);
        app.simulate_event(gpui::MouseUpEvent {
            position: to,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count: 1,
        });
    };
    let first_book = format!("vault/{}", first.display()).leak();
    let second_book = format!("vault/{}", second.display()).leak();
    let from = app.debug_bounds(first_book).unwrap().center();
    let to = app.debug_bounds("bookshelf-1").unwrap().center();
    drag(&mut app, from, to);
    let from = app.debug_bounds(second_book).unwrap().center();
    let to = app.debug_bounds(first_book).unwrap().center();
    drag(&mut app, from, to);

    let session = read_test_session(config.path());
    assert_eq!(session.vaults[0].path, first);
    assert_eq!(session.shelves[1].name, "In progress");
    assert_eq!(session.shelves[1].vaults, [second.clone(), first.clone()]);
    assert!(session.shelves[0].vaults.is_empty());

    let position = app.debug_bounds("shelf-title-1").unwrap().center();
    app.simulate_click(position, modifiers);
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();
    app.simulate_event(gpui::MouseDownEvent {
        position,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    app.simulate_event(gpui::MouseUpEvent {
        position,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 2,
    });
    let input = app.debug_bounds("shelf-name-input").unwrap();
    assert!((input.center().y - position.y).abs() < px(16.));
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.form, Some((0, Form::RenameShelf(1))));
            assert_eq!(view.form_input.read(cx).text(), "In progress");
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Writing");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert_eq!(read_test_session(config.path()).shelves[1].name, "Writing");

    let shelf_options = app.debug_bounds("shelf-options-1").unwrap().center();
    app.simulate_click(shelf_options, modifiers);
    assert!(app.debug_bounds("context-menu-panel").is_some());
    let rename = app.debug_bounds("context-menu/rename-shelf/Rename shelf").unwrap().center();
    app.simulate_click(rename, modifiers);
    assert!(app.debug_bounds("context-menu-panel").is_none());
    assert!(app.debug_bounds("shelf-name-input").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");

    let options_position = app.debug_bounds(second_book).unwrap().center();
    app.simulate_mouse_move(options_position, None, modifiers);
    app.simulate_event(gpui::MouseDownEvent {
        position: options_position,
        modifiers,
        button: gpui::MouseButton::Right,
        click_count: 1,
        first_mouse: false,
    });
    app.simulate_event(gpui::MouseUpEvent {
        position: options_position,
        modifiers,
        button: gpui::MouseButton::Right,
        click_count: 1,
    });
    let menu = app.debug_bounds("context-menu-panel").unwrap();
    handle
        .update(cx, |view, _, _| {
            assert!(view.vault.is_none());
            assert!(view.form.is_none());
        })
        .unwrap();
    let blue = app.debug_bounds("cover-color-Blue").unwrap().center();
    assert!(menu.contains(&blue));
    app.simulate_click(blue, modifiers);
    assert!(app.debug_bounds("context-menu-panel").is_none());

    let second_position = app.debug_bounds(second_book).unwrap().center();
    app.simulate_click(second_position, modifiers);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.vault.as_ref().unwrap().root, second)
        })
        .unwrap();
    let session = read_test_session(config.path());
    assert_eq!(session.vaults[0].path, second);
    assert_eq!(session.vaults[0].cover_color(), Some(0x668ac3));
    assert_eq!(session.shelves[1].vaults, [second, first]);
}

#[gpui::test]
fn dashboard_tracks_saved_words_goal_and_focused_time(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    vault.save(&draft, "Imported words.".into()).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle.update(cx, |_, window, _| window.activate_window()).unwrap();
    let goal = app.debug_bounds("daily-word-goal").unwrap().center();
    app.simulate_click(goal, gpui::Modifiers::default());
    cx.simulate_input(handle.into(), "50");
    cx.simulate_keystrokes(handle.into(), "enter");

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            view.start_editor(0, draft, None, window, cx);
            let editor = view.panes[0].writing_input().unwrap().clone();
            editor.update(cx, |input, cx| {
                let end = input.text().len();
                input.select(end..end, cx);
            });
        })
        .unwrap();
    cx.simulate_input(handle.into(), "\n\nThree **new** words.");
    cx.dispatcher.advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    app.deactivate_window();
    cx.dispatcher.advance_clock(Duration::from_secs(20));
    cx.run_until_parked();

    let session = read_test_session(config.path());
    let activity = session.vaults[0].activity_summary();
    let today = chrono::Local::now().date_naive();
    assert_eq!(activity.daily_goal, Some(50));
    assert_eq!(activity.words_on(today), 3);
    assert_eq!(activity.streak(today), 1);
    assert_eq!(activity.focused_millis, 3_000);

    handle
        .update(cx, |view, window, cx| {
            window.activate_window();
            view.vault_home_only(window, cx);
        })
        .unwrap();
    let words_left = app.debug_bounds("daily-word-goal").unwrap().center();
    app.simulate_click(words_left, gpui::Modifiers::default());
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.form, Some((0, Form::DailyGoal)));
            assert_eq!(view.form_input.read(cx).text(), "50");
        })
        .unwrap();
    cx.simulate_input(handle.into(), "100");
    cx.simulate_keystrokes(handle.into(), "escape");
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();
    assert_eq!(
        read_test_session(config.path()).vaults[0]
            .activity_summary()
            .daily_goal,
        Some(50)
    );
}

#[gpui::test]
fn vault_home_browses_one_category_in_a_grid(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    vault.create(Kind::Manuscript, "First").unwrap();
    vault.create(Kind::Manuscript, "Second").unwrap();
    let wiki = vault.create_wiki("World", "").unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let first = app.debug_bounds("home-card/Manuscripts/First.md").unwrap();
    let second = app.debug_bounds("home-card/Manuscripts/Second.md").unwrap();
    assert_eq!(first.top(), second.top());
    assert!(first.right() < second.left());
    for (width, stacked) in [(480., true), (1240., false)] {
        app.simulate_resize(size(px(width), px(810.)));
        app.update(|window, cx| window.simulate_next_frame(cx));
        let first = app.debug_bounds("home-card/Manuscripts/First.md").unwrap();
        let second = app.debug_bounds("home-card/Manuscripts/Second.md").unwrap();
        assert_eq!(
            first.bottom() <= second.top(),
            stacked,
            "{first:?} {second:?}"
        );
        assert_eq!(first.size.width, second.size.width);
    }
    assert!(app.debug_bounds("home-card/Wikis/World").is_none());
    let wikis = app.debug_bounds("home-category-Wikis").unwrap();
    app.simulate_click(wikis.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("home-card/Manuscripts/First.md").is_none());
    let world = app.debug_bounds("home-card/Wikis/World").unwrap();
    app.simulate_click(world.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert!(view.panes[0].page == Page::Wiki(wiki))
        })
        .unwrap();
}

#[gpui::test]
fn enter_shortcuts_apply_only_in_manuscripts(cx: &mut TestAppContext) {
    let vault_dir = tempfile::tempdir().unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(vault_dir.path()).unwrap();
    let manuscript = vault.create(Kind::Manuscript, "Book").unwrap();
    let chapter = vault.create(Kind::Text, "First").unwrap();
    let following = vault.create(Kind::Text, "Last").unwrap();
    let wiki = vault.create(Kind::Wiki, "Entry").unwrap();
    vault.save(&chapter, "before après".into()).unwrap();
    vault.save(&following, "Existing prose.".into()).unwrap();
    vault.save(&wiki, "before après".into()).unwrap();
    vault.attach(&manuscript, &chapter).unwrap();
    vault.attach(&manuscript, &following).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(vault_dir.path().to_owned()),
            config_dir.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, manuscript.clone(), window, cx);
            view.start_editor(0, chapter.clone(), Some(7), window, cx);
        })
        .unwrap();
    let current_text = |cx: &mut TestAppContext| {
        handle
            .update(cx, |view, _, cx| {
                view.panes[0]
                    .editor()
                    .unwrap()
                    .input
                    .read(cx)
                    .text()
                    .to_owned()
            })
            .unwrap()
    };

    cx.simulate_keystrokes(handle.into(), "enter backspace");
    assert_eq!(current_text(cx), "before après");
    cx.simulate_keystrokes(handle.into(), "enter enter backspace");
    assert_eq!(current_text(cx), "before après");
    cx.simulate_input(handle.into(), "typed");
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    assert_eq!(current_text(cx), "before après");
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-z");
    assert_eq!(current_text(cx), "before typedaprès");
    cx.simulate_keystrokes(handle.into(), "ctrl-z enter enter ctrl-z");
    assert_eq!(current_text(cx), "before après");
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-z");
    assert_eq!(current_text(cx), "before \n\n***\n\naprès");
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    assert_eq!(current_text(cx), "before après");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert_eq!(current_text(cx), "before \n\naprès");
    gpui::VisualTestContext::from_window(handle.into(), cx).simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
        is_held: true,
        prefer_character_input: false,
    });
    assert_eq!(current_text(cx), "before \n\naprès");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert_eq!(current_text(cx), "before \n\n***\n\naprès");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert_eq!(current_text(cx), "before \n\n***\n\n\n\naprès");
    handle
        .update(cx, |view, _, _| {
            assert!(view.form.is_none());
            assert_eq!(view.panes[0].editor().unwrap().path, chapter);
        })
        .unwrap();
    assert_eq!(
        Vault::open(vault_dir.path())
            .unwrap()
            .chapters(&manuscript)
            .len(),
        2
    );
    cx.simulate_keystrokes(handle.into(), "backspace ctrl-z");
    assert_eq!(current_text(cx), "before après");
    split_chapter_at_caret(cx, handle.into());
    assert_eq!(current_text(cx), "après");

    let saved = Vault::open(vault_dir.path()).unwrap();
    let paths: Vec<_> = saved
        .chapters(&manuscript)
        .into_iter()
        .filter_map(|chapter| chapter.path)
        .collect();
    assert_eq!(
        paths,
        [
            chapter.clone(),
            PathBuf::from("Texts/Chapter 2.md"),
            following
        ]
    );
    assert_eq!(saved.entries[&chapter].text, "before ");
    assert_eq!(saved.entries[&paths[1]].text, "après");
    cx.simulate_keystrokes(handle.into(), "backspace");
    assert_eq!(current_text(cx), "before après");
    assert!(!vault_dir.path().join(&paths[1]).exists());
    assert_eq!(
        Vault::open(vault_dir.path())
            .unwrap()
            .chapters(&manuscript)
            .len(),
        2
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-z");
    assert_eq!(current_text(cx), "après");
    assert!(vault_dir.path().join(&paths[1]).is_file());
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    assert_eq!(current_text(cx), "before après");

    for path in [&chapter, &wiki] {
        handle
            .update(cx, |view, window, cx| {
                view.open_document(0, path.clone(), window, cx);
                view.start_editor(0, path.clone(), Some(7), window, cx);
            })
            .unwrap();
        for count in 1..=3 {
            cx.simulate_keystrokes(handle.into(), "enter");
            assert_eq!(
                current_text(cx),
                format!("before {}après", "\n".repeat(count))
            );
        }
        cx.simulate_keystrokes(handle.into(), "shift-enter");
        assert_eq!(current_text(cx), "before \n\n\n\naprès");
        cx.simulate_keystrokes(handle.into(), "backspace");
        assert_eq!(current_text(cx), "before \n\n\naprès");
        cx.simulate_keystrokes(handle.into(), "ctrl-z");
        assert_eq!(current_text(cx), "before \n\n\n\naprès");
        handle
            .update(cx, |view, _, _| {
                assert_eq!(view.panes[0].document(), Some(path.as_path()));
                assert!(view.form.is_none());
            })
            .unwrap();
    }
    assert!(!vault_dir.path().join("Texts/First - 2.md").exists());
}

#[gpui::test]
fn manuscript_deletion_and_reattachment_preserve_the_editor_and_existing_file(
    cx: &mut TestAppContext,
) {
    let vault_dir = tempfile::tempdir().unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(vault_dir.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let plan = vault.create(Kind::Outline, "Plan").unwrap();
    vault.create(Kind::Text, "First").unwrap();
    let previous = vault.create(Kind::Text, "Previous").unwrap();
    let removed = vault.create(Kind::Text, "Existing").unwrap();
    vault.create(Kind::Text, "Last").unwrap();
    let prose = "A paragraph.\n\nLast line.";
    vault.save(&previous, format!("{prose}\n\n")).unwrap();
    vault
        .save(
            &plan,
            "- [[First]]\n- [[Previous]]\n- [[Existing]]\n- [[Last]]\n".into(),
        )
        .unwrap();
    vault.attach(&book, &plan).unwrap();
    let outline = vault.entries[&plan].text.clone();
    let files = vault.entries.len();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(vault_dir.path().to_owned()),
            config_dir.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            view.start_editor(0, removed.clone(), None, window, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "backspace");
    handle
        .update(cx, |view, _, cx| {
            let editor = view.panes[0].editor().unwrap();
            assert_eq!(editor.path, previous);
            assert_eq!(editor.input.read(cx).cursor(), prose.len());
            let vault = view.vault.as_mut().unwrap();
            assert!(
                !vault
                    .chapters(&book)
                    .iter()
                    .any(|chapter| chapter.path.as_ref() == Some(&removed))
            );
            vault.save(&removed, "Existing draft.".into()).unwrap();
        })
        .unwrap();

    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let existing = app.debug_bounds("manuscript-start-Existing").unwrap().center();
    app.simulate_click(existing, gpui::Modifiers::default());
    handle
        .update(cx, |view, _, cx| {
            let editor = view.panes[0].editor().unwrap();
            assert_eq!(editor.path, removed);
            assert_eq!(editor.input.read(cx).text(), "Existing draft.");
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.entries.len(), files);
            assert_eq!(vault.entries[&plan].text, outline);
            assert_eq!(vault.chapters(&book)[2].path.as_ref(), Some(&removed));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    let saved = Vault::open(vault_dir.path()).unwrap();
    assert!(
        !saved
            .chapters(&book)
            .iter()
            .any(|chapter| chapter.path.as_ref() == Some(&removed))
    );
    assert_eq!(saved.entries[&removed].text, "Existing draft.");
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-z");
    let saved = Vault::open(vault_dir.path()).unwrap();
    assert_eq!(saved.chapters(&book)[2].path.as_ref(), Some(&removed));
    assert_eq!(saved.entries[&removed].text, "Existing draft.");
}

#[gpui::test]
fn manuscript_shows_outline_sections_and_starts_planned_chapters_in_place(
    cx: &mut TestAppContext,
) {
    let vault_dir = tempfile::tempdir().unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(vault_dir.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let plan = vault.create(Kind::Outline, "Plan").unwrap();
    let draft = vault.create(Kind::Text, "Third").unwrap();
    let duplicate = vault.create(Kind::Text, "Chapter 4").unwrap();
    let later = vault.create(Kind::Text, "Later").unwrap();
    let source = "- Arc\n  - Third\n    Note\n    - → Third (text file)\n    - [[Chapter 4]]\n  - Planned\n- Next arc\n  - Later [[Later]]\n- Final arc\n  - Across arcs\n";
    vault.save(&plan, source.into()).unwrap();
    vault.save(&draft, "before after".into()).unwrap();
    vault.attach(&book, &plan).unwrap();
    vault.import_outline_chapters(&book).unwrap();
    let source = vault.entries[&plan].text.clone();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(vault_dir.path().to_owned()),
            config_dir.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            view.start_editor(0, later.clone(), None, window, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "backspace");
    handle
        .update(cx, |view, _, _| {
            assert!(
                !view
                    .vault
                    .as_ref()
                    .unwrap()
                    .chapters(&book)
                    .iter()
                    .any(|chapter| chapter.path.as_ref() == Some(&later))
            );
        })
        .unwrap();
    assert!(vault_dir.path().join(&later).is_file());
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    assert_eq!(
        fs::read_to_string(vault_dir.path().join(&plan)).unwrap(),
        source
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-z");
    assert!(
        !Vault::open(vault_dir.path())
            .unwrap()
            .chapters(&book)
            .iter()
            .any(|chapter| chapter.path.as_ref() == Some(&later))
    );
    assert_eq!(
        fs::read_to_string(vault_dir.path().join(&plan)).unwrap(),
        source
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    handle
        .update(cx, |view, window, cx| {
            view.start_editor(0, draft.clone(), Some(7), window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let arc = app.debug_bounds("manuscript-section-Arc").unwrap();
    let planned_button = app.debug_bounds("manuscript-start-Planned").unwrap();
    let next_arc = app.debug_bounds("manuscript-section-Next arc").unwrap();
    let empty = app.debug_bounds("manuscript-start-Later").unwrap();
    assert!(arc.bottom() < planned_button.top() && planned_button.bottom() < next_arc.top());
    assert!(next_arc.bottom() < empty.top());
    app.simulate_click(planned_button.center(), gpui::Modifiers::default());
    let planned = PathBuf::from("Texts/Planned.md");
    assert!(vault_dir.path().join(&planned).is_file());
    cx.simulate_keystrokes(handle.into(), "backspace");
    assert!(!vault_dir.path().join(&planned).exists());
    assert_eq!(
        fs::read_to_string(vault_dir.path().join(&plan)).unwrap(),
        source
    );
    let planned_button = app.debug_bounds("manuscript-start-Planned").unwrap();
    app.simulate_click(planned_button.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].editor().unwrap().path, planned);
            assert_eq!(
                view.panes[0].editors[&draft].input.read(cx).text(),
                "before after"
            );
            view.start_editor(0, draft.clone(), Some(7), window, cx);
        })
        .unwrap();
    split_chapter_at_caret(cx, handle.into());
    let saved = Vault::open(vault_dir.path()).unwrap();
    let outline = Outline::read(&saved, &plan);
    let new = PathBuf::from("Texts/Chapter 2.md");
    let row = outline.chapter_row(&draft).unwrap();
    assert_eq!(outline.rows[row].chapters, [draft.clone(), duplicate]);
    assert!(outline.chapter_row(&new).is_some());
    assert!(outline.chapter_row(&planned).is_some());
    assert_eq!(saved.chapters(&book)[2].path.as_ref(), Some(&planned));
    assert_eq!(saved.entries[&draft].text, "before ");
    assert_eq!(saved.entries[&new].text, "after");
    cx.simulate_keystrokes(handle.into(), "backspace");
    let restored = Vault::open(vault_dir.path()).unwrap();
    assert!(!restored.entries.contains_key(&new));
    assert_eq!(restored.entries[&draft].text, "before after");
    let restored_outline = Outline::read(&restored, &plan);
    assert!(restored_outline.chapter_row(&new).is_none());
    assert!(restored_outline.chapter_row(&planned).is_some());
    split_chapter_at_caret(cx, handle.into());
    fs::write(vault_dir.path().join(&new), "Edited elsewhere").unwrap();
    cx.simulate_keystrokes(handle.into(), "backspace");
    assert_eq!(
        fs::read_to_string(vault_dir.path().join(&new)).unwrap(),
        "Edited elsewhere"
    );

    handle
        .update(cx, |view, window, cx| {
            view.refresh(window, cx);
            view.show_document_rename(0, new.clone(), "Chapter 2", window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "A better name");
    cx.simulate_keystrokes(handle.into(), "enter");
    let renamed = Vault::open(vault_dir.path()).unwrap();
    assert_eq!(
        renamed
            .chapters(&book)
            .into_iter()
            .find(|chapter| chapter.path.as_ref() == Some(&new))
            .unwrap()
            .title,
        "A better name"
    );
}

#[gpui::test]
fn manuscript_add_popup_grows_from_the_bottom_and_opens_chapter_actions(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    let existing = vault.create(Kind::Text, "Existing draft").unwrap();
    vault
        .save(&outline, "- Part One\n  - Planned first\n".into())
        .unwrap();
    vault.attach(&book, &outline).unwrap();
    vault.save(&existing, "Already written.".into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1040.), px(900.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx)
        })
        .unwrap();
    let clock = cx.dispatcher.clone();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let modifiers = gpui::Modifiers::default();
    let advance_frame = |app: &mut gpui::VisualTestContext, ms| {
        clock.advance_clock(Duration::from_millis(ms));
        app.update(|window, cx| window.simulate_next_frame(cx));
    };
    let show_popup = |app: &mut gpui::VisualTestContext| {
        let edge = app.debug_bounds("manuscript-add-edge-0").unwrap();
        assert!(app.debug_bounds("manuscript-add-popup-0").is_none());
        assert!(app.debug_bounds("manuscript-new-chapter").is_none());
        app.simulate_mouse_move(edge.center(), None, modifiers);
        let start = app.debug_bounds("manuscript-add-popup-0").unwrap();
        advance_frame(app, 120);
        let open = app.debug_bounds("manuscript-add-popup-0").unwrap();
        assert_eq!(start, open);
        assert_eq!(edge.bottom(), open.bottom());
        open
    };
    assert!(app.debug_bounds("manuscript-section-Part One").is_some());
    let first = app.debug_bounds("manuscript-start-Planned first").unwrap();
    app.simulate_click(first.center(), modifiers);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(
                view.panes[0].editor().unwrap().path,
                Path::new("Texts/Planned first.md")
            );
        })
        .unwrap();
    let popup = show_popup(&mut app);
    app.simulate_mouse_move(
        gpui::point(popup.left() - px(20.), popup.center().y),
        None,
        modifiers,
    );
    advance_frame(&mut app, 120);
    show_popup(&mut app);
    let create = app.debug_bounds("manuscript-new-chapter").unwrap();
    app.simulate_mouse_move(create.center(), None, modifiers);
    app.simulate_click(create.center(), modifiers);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::NewChapter)))
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Opening");
    cx.simulate_keystrokes(handle.into(), "enter");

    advance_frame(&mut app, 120);
    show_popup(&mut app);
    let attach = app.debug_bounds("manuscript-add-file").unwrap();
    app.simulate_mouse_move(attach.center(), None, modifiers);
    app.simulate_click(attach.center(), modifiers);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::Attach(None))))
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Existing draft");
    cx.simulate_keystrokes(handle.into(), "enter");
    let saved = Vault::open(directory.path()).unwrap();
    let chapters: Vec<_> = saved
        .chapters(&book)
        .into_iter()
        .map(|chapter| chapter.path.unwrap())
        .collect();
    assert_eq!(
        chapters,
        [
            PathBuf::from("Texts/Planned first.md"),
            PathBuf::from("Texts/Opening.md"),
            existing.clone(),
        ]
    );
    assert_eq!(saved.entries[&existing].text, "Already written.");
}

#[gpui::test]
fn manuscript_add_popup_only_opens_at_the_scroll_end(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let chapter = vault.create(Kind::Text, "Crossing").unwrap();
    vault
        .save(&chapter, "Another paragraph in the manuscript.\n\n".repeat(90))
        .unwrap();
    vault.attach(&book, &chapter).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1040.), px(900.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let scroll = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book, window, cx);
            view.panes[0].scroll.clone()
        })
        .unwrap();
    let clock = cx.dispatcher.clone();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let step = |app: &mut gpui::VisualTestContext| {
        clock.advance_clock(Duration::from_millis(120));
        app.update(|window, cx| window.simulate_next_frame(cx));
    };
    let edge = app.debug_bounds("manuscript-add-edge-0").unwrap();
    let viewport = scroll.bounds();
    assert_eq!(
        edge.bottom(),
        viewport.bottom() + px(documents::DOCUMENT_STATUS_HEIGHT)
    );
    assert!(scroll.max_offset().y > px(100.));
    let hover = gpui::point(edge.center().x, viewport.bottom() - px(4.));
    app.simulate_mouse_move(hover, None, gpui::Modifiers::default());
    step(&mut app);
    assert!(app.debug_bounds("manuscript-add-popup-0").is_none());

    let reach = scroll.max_offset().y;
    app.simulate_event(gpui::ScrollEvent {
        position: hover,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -reach)),
        ..Default::default()
    });
    step(&mut app);
    step(&mut app);
    assert_eq!(scroll.offset().y, -reach);
    let open = app.debug_bounds("manuscript-add-popup-0").unwrap();
    assert_eq!(open.bottom(), edge.bottom());

    app.simulate_event(gpui::ScrollEvent {
        position: hover,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(80.))),
        ..Default::default()
    });
    step(&mut app);
    assert!(scroll.offset().y > -reach);
    assert!(app.debug_bounds("manuscript-add-popup-0").is_none());
}

#[gpui::test]
fn double_clicking_document_titles_renames_every_markdown_kind(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let documents = [
        (Kind::Text, "Draft", "Revision"),
        (Kind::Manuscript, "Book", "Final Book"),
        (Kind::Outline, "Plan", "Final Plan"),
        (Kind::Wiki, "Wize", "New Wize"),
    ]
    .map(|(kind, title, renamed)| (kind, vault.create(kind, title).unwrap(), title, renamed));
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    for (_, path, title, renamed) in &documents {
        handle
            .update(cx, |view, window, cx| {
                view.open_document(0, path.clone(), window, cx);
            })
            .unwrap();
        let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
        let position = app.debug_bounds("document-title").unwrap().center();
        let modifiers = gpui::Modifiers::default();
        app.simulate_click(position, modifiers);
        handle
            .update(cx, |view, _, _| assert!(view.form.is_none()))
            .unwrap();
        app.simulate_event(gpui::MouseDownEvent {
            position,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
        app.simulate_event(gpui::MouseUpEvent {
            position,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count: 2,
        });
        handle
            .update(cx, |view, _, cx| {
                assert_eq!(view.form, Some((0, Form::RenameDocument)));
                assert_eq!(view.form_input.read(cx).text(), *title);
                let input = view.form_input.read(cx).bounds(cx).unwrap();
                assert!((input.center().x - position.x).abs() <= px(2.));
                assert!(input.size.width < px(160.));
            })
            .unwrap();
        cx.simulate_input(handle.into(), renamed);
        cx.simulate_keystrokes(handle.into(), "enter");
        handle
            .update(cx, |view, _, _| assert!(view.form.is_none()))
            .unwrap();
    }

    let reopened = Vault::open(directory.path()).unwrap();
    for (kind, path, _, renamed) in documents {
        let entry = &reopened.entries[&path];
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.title, renamed);
        assert!(directory.path().join(path).is_file());
    }
}

#[gpui::test]
fn adding_an_outline_keeps_drafts_and_renames_sync_across_views(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let first = vault.create(Kind::Text, "First").unwrap();
    let second = vault.create(Kind::Text, "Second").unwrap();
    let third = vault.create(Kind::Text, "Third").unwrap();
    let plan = vault.create(Kind::Outline, "Plan").unwrap();
    vault
        .save(
            &plan,
            "- Second\n  Keep this note.\n- First [[First]]\n".into(),
        )
        .unwrap();
    for chapter in [&first, &second, &third] {
        vault.attach(&book, chapter).unwrap();
    }
    assert!(vault.outline(&book).is_none());
    assert_eq!(vault.chapters(&book).len(), 3);

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            view.show_form(0, Form::Contents, window, cx);
            assert_eq!(view.form, Some((0, Form::Contents)));
            view.show_form(0, Form::LinkOutline, window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Plan");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, window, cx| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.outline(&book), Some(plan.clone()));
            assert_eq!(vault.outline_chapters(&plan), std::slice::from_ref(&first));
            assert!(vault.entries[&plan].text.contains("  Keep this note."));
            assert_eq!(vault.chapters(&book)[0].path.as_ref(), Some(&first));
            view.toggle_split(window, cx);
            view.open_document(1, first.clone(), window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Draft still open.");
    handle
        .update(cx, |view, window, cx| {
            view.show_document_rename(1, first.clone(), "First", window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Crossing");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, window, cx| {
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.entries[&first].title, "Crossing");
            assert!(vault.entries[&first].text.contains("Draft still open."));
            assert!(vault.entries[&plan].text.contains("- Crossing [[First]]"));
            assert_eq!(vault.chapters(&book)[0].title, "Crossing");
            view.show_document_rename(0, first.clone(), "Crossing", window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Harbour");
    cx.simulate_keystrokes(handle.into(), "enter");
    let vault = Vault::open(directory.path()).unwrap();
    assert_eq!(vault.entries[&first].title, "Harbour");
    assert!(vault.entries[&plan].text.contains("- Harbour [[First]]"));
    assert_eq!(vault.resolve(&plan, "First", true), Some(first.clone()));
    let standalone = vault.entries[&book]
        .text
        .replace("outline = [[Plan]]", "outline =");
    fs::write(directory.path().join(&book), standalone).unwrap();
    let vault = Vault::open(directory.path()).unwrap();
    assert_eq!(
        vault
            .chapters(&book)
            .into_iter()
            .map(|chapter| chapter.path.unwrap())
            .collect::<Vec<_>>(),
        [first, second, third]
    );
    assert_eq!(vault.chapters(&book)[0].title, "Harbour");
}

#[gpui::test]
fn manuscript_chapters_keep_their_edits_when_focus_and_panes_change(cx: &mut TestAppContext) {
    let vault_dir = tempfile::tempdir().unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(vault_dir.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    let first = vault.create(Kind::Text, "First").unwrap();
    let second = vault.create(Kind::Text, "Second").unwrap();
    for chapter in [&first, &second] {
        vault.save(chapter, String::new()).unwrap();
        vault.attach(&outline, chapter).unwrap();
    }
    vault.attach(&book, &outline).unwrap();
    vault.import_outline_chapters(&book).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(vault_dir.path().to_owned()),
            config_dir.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            assert_eq!(view.panes[0].editors.len(), 2);
        })
        .unwrap();
    let focus = |path: &Path, cx: &mut TestAppContext| {
        handle
            .update(cx, |view, window, cx| {
                let focus = view.panes[0].editors[path].input.read(cx).focus().clone();
                window.focus(&focus, cx);
            })
            .unwrap();
    };
    focus(&first, cx);
    cx.simulate_input(handle.into(), "First **draft**");
    let assert_bold = |cx: &mut TestAppContext| {
        handle
            .update(cx, |view, _, cx| {
                let chapter = view.panes[0].editors[&first].input.read(cx);
                assert!(
                    super::live::source_highlights(chapter.text(), cx)
                        .iter()
                        .any(|(range, style)| {
                            &chapter.text()[range.clone()] == "draft"
                                && *style == contwr::markdown::Style::Strong
                        })
                );
            })
            .unwrap();
    };
    assert_bold(cx);
    focus(&second, cx);
    assert_bold(cx);
    cx.simulate_input(handle.into(), "Second draft");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].editor().unwrap().path, second);
            let input = view.panes[0].editors[&second].input.clone();
            view.toggle_split(window, cx);
            view.open_document(1, second.clone(), window, cx);
            assert!(view.panes[1].editor().unwrap().input == input);
            assert!(view.dirty(0, cx));
            assert!(view.dirty(1, cx));
        })
        .unwrap();
    cx.simulate_input(handle.into(), " continues");
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let edge = app.debug_bounds("manuscript-panel-edge-left-0").unwrap();
    app.simulate_mouse_move(edge.center(), None, gpui::Modifiers::default());
    cx.dispatcher.advance_clock(Duration::from_millis(410));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let chapter = app.debug_bounds("jump-to-manuscript-chapter-0-1").unwrap();
    app.simulate_click(chapter.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].editor().unwrap().path, second);
            assert!(view.panes[1].editor().is_none());
        })
        .unwrap();
    let body = app.debug_bounds("click-to-edit").unwrap();
    app.simulate_click(body.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[1].editor().unwrap().path, second);
            assert!(view.flush(cx));
            view.open_document(1, outline.clone(), window, cx);
            view.start_editor(1, outline.clone(), None, window, cx);
            view.create_chapter(0, "Third", window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            let outline = view.panes[1].editor().unwrap().input.read(cx).text();
            assert!(outline.contains("Third.md"));
            assert_eq!(view.panes[0].editors.len(), 3);
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.chapters(&book)[2].title, "Third");
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(vault_dir.path().join(first)).unwrap(),
        "First **draft**"
    );
    assert_eq!(
        fs::read_to_string(vault_dir.path().join(second)).unwrap(),
        "Second draft continues"
    );
}

#[gpui::test]
fn panes_open_in_edit_mode_and_keep_their_own_changes(cx: &mut TestAppContext) {
    let vault_dir = tempfile::tempdir().unwrap();
    let another_vault = tempfile::tempdir().unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(vault_dir.path()).unwrap();
    let left = vault.create(Kind::Text, "Draft").unwrap();
    let right = vault.create(Kind::Text, "Notes").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(vault_dir.path().to_owned()),
            config_dir.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            assert!(view.panes[0].page == Page::Home);
            view.open_document(0, left.clone(), window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "First draft");
    handle
        .update(cx, |view, window, cx| {
            view.toggle_split(window, cx);
            view.open_document(1, right.clone(), window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Research");
    handle
        .update(cx, |view, window, cx| {
            view.open_document(1, left.clone(), window, cx);
            assert_eq!(view.active, 0);
            assert_eq!(view.panes[1].document(), Some(right.as_path()));
            view.close_pane(0, window, cx);
            assert!(!view.split);
            assert_eq!(view.panes[0].document(), Some(right.as_path()));
        })
        .unwrap();
    cx.simulate_input(handle.into(), " notes");
    handle
        .update(cx, |view, window, cx| {
            view.toggle_split(window, cx);
            view.open_document(1, left.clone(), window, cx);
            view.vault_home_only(window, cx);
            assert!(!view.split);
            for pane in &view.panes {
                assert!(pane.page == Page::Home);
                assert!(pane.history.is_empty() && pane.forward.is_empty());
                assert!(pane.editors.is_empty());
            }
            view.open_folder(another_vault.path(), window, cx);
            view.close_vault(window, cx);
            assert!(view.vault.is_none());
        })
        .unwrap();
    assert!(
        fs::read_to_string(vault_dir.path().join(left))
            .unwrap()
            .ends_with("First draft")
    );
    assert!(
        fs::read_to_string(vault_dir.path().join(right))
            .unwrap()
            .ends_with("Research notes")
    );
    let session = read_test_session(config_dir.path());
    assert_eq!(session.vaults.len(), 2);
    assert_eq!(session.vaults[1].recent_documents().len(), 2);
}

#[test]
fn outline_changes_preserve_nested_sections_and_attachments() {
    let directory = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let path = vault.create(Kind::Outline, "Plan").unwrap();
    let chapter = vault.create(Kind::Text, "Boar Hunt").unwrap();
    let body =
        "- Opening\n  Set the scene.\n  - The hunt\n    - → Boar Hunt (text file)\n- Ending\n";
    vault.save(&path, body.into()).unwrap();
    let outline = Outline::read(&vault, &path);
    assert_eq!(outline.rows.len(), 3);
    assert_eq!(outline.rows[1].parent, Some(0));
    assert_eq!(outline.rows[1].chapters, [chapter]);
    assert_eq!(outline.note(0, body), "Set the scene.");

    let updated = outline.add(body, Some(0), "On the road").unwrap();
    assert!(updated.contains("    - → Boar Hunt (text file)\n  - On the road\n- Ending"));
    vault.save(&path, updated.clone()).unwrap();
    let outline = Outline::read(&vault, &path);
    let updated = outline
        .set_note(&updated, 2, "The beginning of the journey.")
        .unwrap();
    assert!(updated.contains("  - On the road\n    The beginning of the journey.\n- Ending"));
}

#[gpui::test]
fn outline_shortcuts_create_inline_siblings_and_open_notes(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let outline = vault.create(Kind::Outline, "Story").unwrap();
    let path = directory.path().join(&outline);
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, outline, window, cx);
            view.show_form(0, Form::OutlineAdd(None), window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Opening");
    cx.simulate_keystrokes(handle.into(), "shift-enter");
    cx.simulate_input(handle.into(), "New scene");
    let control = cx.read(|cx| {
        if cx.platform_info().is_mac() {
            "cmd-enter"
        } else {
            "ctrl-enter"
        }
    });
    cx.simulate_keystrokes(handle.into(), control);
    cx.simulate_input(handle.into(), "Sketch the setting");
    cx.simulate_keystrokes(handle.into(), "shift-enter");
    cx.simulate_input(handle.into(), "Introduce the guide");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .contains("- Opening\n- New scene\n  Sketch the setting\n  Introduce the guide\n")
    );
    let long_note = "An outline note should wrap to the available page width. ".repeat(12);
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::OutlineNote(1), window, cx);
            view.form_input
                .update(cx, |input, cx| input.set_text(&long_note, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            let lines = view
                .form_input
                .read(cx)
                .bounds_for_range(0..long_note.len(), cx);
            assert!(lines.last().unwrap().top() > lines[0].top());
        })
        .unwrap();
}

#[test]
fn outline_drag_moves_a_branch_with_its_notes_and_children() {
    let directory = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let path = vault.create(Kind::Outline, "Plan").unwrap();
    let text = "- Opening\n  Note.\n  - Scene\n- Ending\n";
    vault.save(&path, text.into()).unwrap();
    let outline = Outline::read(&vault, &path);
    assert_eq!(
        outline.move_row(text, 0, 2).unwrap(),
        "- Ending\n- Opening\n  Note.\n  - Scene\n"
    );
    assert!(outline.move_row(text, 0, 1).is_err());
}

#[gpui::test]
fn links_open_beside_and_the_split_divider_drags(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let target = vault.create(Kind::Text, "Target").unwrap();
    let wiki = vault.create_wiki("World", "").unwrap();
    let label = "[A link]";
    vault.save(&draft, format!("{label}(Target.md)")).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            view.start_editor(0, draft.clone(), None, window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let link = handle
        .update(cx, |view, _, _| {
            let editor = view.panes[0].editor().unwrap();
            editor.visual.caret(label.len() / 2).unwrap().center()
        })
        .unwrap();
    app.simulate_click(
        link,
        gpui::Modifiers {
            control: true,
            ..Default::default()
        },
    );
    handle
        .update(cx, |view, _, _| {
            assert!(view.split);
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
            assert_eq!(view.panes[1].document(), Some(target.as_path()));
        })
        .unwrap();

    let divider = app.debug_bounds("split-divider").unwrap().center();
    let modifiers = gpui::Modifiers::default();
    app.simulate_event(gpui::MouseDownEvent {
        position: divider,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 1,
        first_mouse: false,
    });
    let moved = divider + gpui::point(px(100.), px(0.));
    app.simulate_mouse_move(moved, gpui::MouseButton::Left, modifiers);
    assert_eq!(
        app.debug_bounds("split-divider").unwrap().center().x,
        moved.x
    );
    app.simulate_event(gpui::MouseUpEvent {
        position: moved,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 1,
    });
    std::fs::write(
        config.path().join("theme.toml"),
        "[appearance.layout]\ncorner_radius = 3.0\n",
    )
    .unwrap();
    handle
        .update(cx, |view, window, cx| {
            assert!(view.split_resize.is_none());
            view.update_theme(Appearance::load(config.path()), cx);
            view.navigate(1, Page::Wiki(wiki.clone()), window, cx);
            view.panes[1].wiki_hidden = Some(false);
        })
        .unwrap();
    let sidebar = app.debug_bounds("wiki-sidebar").unwrap();
    let wiki_divider = app.debug_bounds("wiki-sidebar-divider").unwrap();
    let radius = px(3.);
    assert_eq!(wiki_divider.center().x, sidebar.left() + radius);
    let pane = app.debug_bounds("pane-frame-1").unwrap();
    assert_eq!(sidebar.top(), pane.top());
    assert_eq!(sidebar.bottom(), pane.bottom());
    handle
        .update(cx, |view, window, cx| {
            view.swap_panes(window, cx);
            assert_eq!(view.active, 0);
            assert!(view.panes[0].page == Page::Wiki(wiki));
            assert_eq!(view.panes[1].document(), Some(draft.as_path()));
        })
        .unwrap();
    assert_eq!(
        app.debug_bounds("split-divider").unwrap().center().x,
        moved.x
    );
    let sidebar = app.debug_bounds("wiki-sidebar").unwrap();
    let wiki_divider = app.debug_bounds("wiki-sidebar-divider").unwrap();
    assert_eq!(wiki_divider.center().x, sidebar.right() - radius);
    let pane = app.debug_bounds("pane-frame-0").unwrap();
    assert_eq!(sidebar.top(), pane.top());
    assert_eq!(sidebar.bottom(), pane.bottom());
}

#[gpui::test]
fn command_panel_opens_files_and_preserves_pane_history(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let wiki = vault.create(Kind::Wiki, "A place").unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            assert!(!view.split);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let toolbar_bottom = px(super::view::TOOLBAR_HEIGHT);
    let clock = cx.dispatcher.clone();
    let advance_frame = |app: &mut gpui::VisualTestContext, ms| {
        clock.advance_clock(Duration::from_millis(ms));
        app.update(|window, cx| window.simulate_next_frame(cx));
    };
    let start = app.debug_bounds("command-panel").unwrap();
    assert_eq!(start.top(), toolbar_bottom);
    advance_frame(&mut app, 45);
    assert_eq!(app.debug_bounds("command-panel").unwrap(), start);
    advance_frame(&mut app, 75);
    assert_eq!(
        app.debug_bounds("command-panel").unwrap().top(),
        toolbar_bottom
    );
    let result = app.debug_bounds("command-file/Wiki/A place.md").unwrap();
    app.simulate_click(
        result.center(),
        gpui::Modifiers {
            control: true,
            ..Default::default()
        },
    );
    handle
        .update(cx, |view, window, cx| {
            assert!(view.split && view.form.is_none());
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
            assert_eq!(view.panes[1].document(), Some(wiki.as_path()));
            view.close_pane(1, window, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "a place");
    cx.simulate_keystrokes(handle.into(), "enter");
    let pane = app.debug_bounds("pane-frame-0").unwrap();
    for (direction, expected) in [
        (gpui::NavigationDirection::Back, &draft),
        (gpui::NavigationDirection::Forward, &wiki),
        (gpui::NavigationDirection::Back, &draft),
    ] {
        app.simulate_event(gpui::MouseDownEvent {
            position: pane.center(),
            modifiers: gpui::Modifiers::default(),
            button: gpui::MouseButton::Navigate(direction),
            click_count: 1,
            first_mouse: false,
        });
        handle
            .update(cx, |view, _, _| {
                assert!(view.form.is_none() && !view.split);
                assert_eq!(view.panes[0].document(), Some(expected.as_path()));
            })
            .unwrap();
    }
    handle
        .update(cx, |view, window, cx| {
            view.toggle_split(window, cx);
            view.split_fraction = 0.63;
            assert!(view.split);
            view.open_document(1, wiki.clone(), window, cx);
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
            assert_eq!(view.panes[1].document(), Some(wiki.as_path()));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "otlns/pln");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((1, Form::PlaceDocument)))
        })
        .unwrap();
    assert_eq!(
        app.debug_bounds("pane-chooser").unwrap().top(),
        toolbar_bottom
    );
    advance_frame(&mut app, 120);
    assert_eq!(
        app.debug_bounds("pane-chooser").unwrap().top(),
        toolbar_bottom
    );
    assert_eq!(
        app.debug_bounds("pane-chooser").unwrap().center().x,
        app.debug_bounds("split-divider").unwrap().center().x,
    );
    cx.simulate_keystrokes(handle.into(), "left");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(outline.as_path()));
            assert_eq!(view.panes[1].document(), Some(wiki.as_path()));
            view.close_pane(1, window, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "drft");
    cx.simulate_keystrokes(handle.into(), "ctrl-enter");
    handle
        .update(cx, |view, _, _| {
            assert!(view.split);
            assert_eq!(view.panes[0].document(), Some(outline.as_path()));
            assert_eq!(view.panes[1].document(), Some(draft.as_path()));
            assert!(view.form.is_none());
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "a place");
    advance_frame(&mut app, 120);
    let beside = app
        .debug_bounds("command-file/Wiki/A place.md/open-beside")
        .unwrap();
    app.simulate_click(beside.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert!(view.split && view.form.is_none());
            assert_eq!(view.panes[0].document(), Some(wiki.as_path()));
            assert_eq!(view.panes[1].document(), Some(draft.as_path()));
        })
        .unwrap();
}

#[gpui::test]
fn command_panel_filters_and_runs_commands_with_mouse_and_keyboard(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    vault.create(Kind::Text, "New manuscript").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });

    cx.simulate_keystrokes(handle.into(), "ctrl-space ctrl-space");
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();

    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "> new");
    cx.simulate_keystrokes(handle.into(), "down down up enter");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::new_document(Kind::Text))))
        })
        .unwrap();

    cx.simulate_keystrokes(handle.into(), "escape");
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let search = app.debug_bounds("command-panel-toggle").unwrap();
    app.simulate_click(search.center(), gpui::Modifiers::default());
    cx.simulate_input(handle.into(), "new manuscript");
    assert!(
        app.debug_bounds("command-file/Texts/New manuscript.md")
            .is_some()
    );
    cx.dispatcher.advance_clock(Duration::from_millis(120));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let filter = app.debug_bounds("command-filter").unwrap();
    app.simulate_click(filter.center(), gpui::Modifiers::default());
    assert!(
        app.debug_bounds("command-file/Texts/New manuscript.md")
            .is_none()
    );
    let command = app.debug_bounds("command/New manuscript").unwrap();
    app.simulate_click(command.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::new_document(Kind::Manuscript))))
        })
        .unwrap();

    cx.simulate_keystrokes(handle.into(), "escape ctrl-space");
    cx.simulate_input(handle.into(), "no such result");
    cx.simulate_keystrokes(handle.into(), "down enter");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::Commands)))
        })
        .unwrap();
    cx.dispatcher.advance_clock(Duration::from_millis(120));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let open = app.debug_bounds("command-panel").unwrap().top();
    cx.simulate_keystrokes(handle.into(), "escape");
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();
    cx.dispatcher.advance_clock(Duration::from_millis(55));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(app.debug_bounds("command-panel").unwrap().top(), open);
    cx.dispatcher.advance_clock(Duration::from_millis(65));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("command-panel").is_none());

    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "> return to library");
    cx.simulate_keystrokes(handle.into(), "enter ctrl-space");
    cx.simulate_input(handle.into(), "sttngs");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, _, _| {
            assert!(view.vault.is_none());
            assert_eq!(view.form, Some((0, Form::Settings)));
        })
        .unwrap();
}

#[gpui::test]
fn search_dialogs_reuse_the_toolbar_band_without_duplicating_the_search_bar(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let path = vault.create(Kind::Text, "Draft").unwrap();
    vault
        .save_editor_text(&path, "Searchable prose.".into())
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let toolbar_height = px(super::view::TOOLBAR_HEIGHT);

    assert!(app.debug_bounds("command-panel-toggle").is_some());
    assert!(app.debug_bounds("toolbar-search-bar").is_none());

    for (form, panel_selector) in [
        (Form::Commands, "command-panel"),
        (Form::VaultSearch, "vault-search-panel"),
    ] {
        handle
            .update(cx, |view, window, cx| view.show_form(0, form, window, cx))
            .unwrap();
        cx.dispatcher.advance_clock(Duration::from_millis(200));
        app.update(|window, cx| window.simulate_next_frame(cx));

        assert!(
            app.debug_bounds("command-panel-toggle").is_none(),
            "{form:?} should hide the duplicate toolbar search trigger"
        );
        let search_bar = app.debug_bounds("toolbar-search-bar").unwrap();
        let panel = app.debug_bounds(panel_selector).unwrap();
        assert!(
            search_bar.top() >= px(0.) && search_bar.bottom() <= toolbar_height,
            "{form:?} search bar should sit inside the toolbar band: {search_bar:?}"
        );
        assert_eq!(panel.top(), toolbar_height);
        assert_eq!(search_bar.left(), panel.left());
        assert_eq!(search_bar.right(), panel.right());

        // Clicking outside the centered search bar in the toolbar band dismisses the popup.
        app.simulate_click(
            gpui::point(px(12.), toolbar_height / 2.),
            gpui::Modifiers::default(),
        );
        handle
            .update(cx, |view, _, _| assert!(view.form.is_none()))
            .unwrap();
        cx.dispatcher.advance_clock(Duration::from_millis(200));
        app.update(|window, cx| window.simulate_next_frame(cx));
        assert!(app.debug_bounds("command-panel-toggle").is_some());
        assert!(app.debug_bounds("toolbar-search-bar").is_none());
    }
}

#[gpui::test]
fn clicking_outside_an_outline_title_cancels_the_edit(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let outline = vault.create(Kind::Outline, "Story").unwrap();
    let original = "- Morning [[Scene]]\n";
    let path = directory.path().join(&outline);
    vault.create(Kind::Text, "Scene").unwrap();
    vault.save(&outline, original.into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, outline, window, cx);
            view.show_form(0, Form::OutlineTitle(0), window, cx);
            assert_eq!(view.form_input.read(cx).text(), "Morning");
        })
        .unwrap();
    cx.simulate_input(handle.into(), " at dawn");
    gpui::VisualTestContext::from_window(handle.into(), cx)
        .simulate_click(gpui::point(px(860.), px(610.)), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}

#[test]
fn imported_and_inserted_scene_breaks_share_the_same_markdown_rule() {
    let source = "A scene.\n\n---\n\nAnother scene.\n\n***\n\n```\n---\n```\n";
    let spans: Vec<_> = live::scene_breaks(source)
        .map(|span| &source[span])
        .collect();
    assert_eq!(spans, ["---", "***"]);
}

#[gpui::test]
fn wiki_hover_card_stays_open_under_the_pointer_and_follows_the_link(cx: &mut TestAppContext) {
    use contwr::theme::ActiveTheme;

    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    fs::write(
        config.path().join("theme.toml"),
        "[appearance.colors]\nsurface = \"#292138\"\ntext_primary = \"#f5e7ff\"\n\
         [appearance.typography]\nwriting_font = \"Maple Mono NL\"\ninterface_font = \"Inter\"\n",
    )
    .unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let wiki = vault.create(Kind::Wiki, "Town").unwrap();
    vault.create(Kind::Wiki, "Oak").unwrap();
    vault
        .save(
            &wiki,
            format!(
                "# Town\n\n## Overview\n\n> An old saying.\n\n**A town** with Oak and [[Draft|the draft]] on the river. {}\n\nThe second paragraph.\n",
                "A town on the river. ".repeat(18)
            ),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            let colors = &cx.theme().colors;
            assert_eq!(cx.theme().font_family.as_ref(), "Maple Mono NL");
            assert_eq!(colors.tooltip_bg, gpui::rgb(0x292138).into());
            assert_eq!(colors.tooltip_fg, gpui::rgb(0xf5e7ff).into());
            view.open_document(0, draft.clone(), window, cx);
            view.panes[0].link_hover = Some(LinkHover {
                source: gpui::ElementId::View(view.panes[0].editor().unwrap().input.entity_id()),
                target: HoverTarget::Document(wiki.clone()),
                range: 0..4,
                location: gpui::point(px(950.), px(620.)),
                on_card: false,
            });
            view.delay_hover_close(0, cx);
            cx.notify();
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let excerpt = app.debug_bounds("wiki-preview-excerpt").unwrap();
    let card = app.debug_bounds("wiki-preview-card").unwrap();
    let reference_block = app.debug_bounds("formatted-reference-block").unwrap();
    assert!(excerpt.contains(&reference_block.origin));
    assert!(excerpt.size.height > px(96.));
    assert!(card.right() <= px(1000.) && card.bottom() <= px(680.));
    let position = excerpt.center();
    app.simulate_mouse_move(position, None, gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert!(view.panes[0].link_hover.as_ref().unwrap().on_card);
            assert!(view.panes[0].hover_close.is_none());
        })
        .unwrap();
    app.simulate_click(position, gpui::Modifiers::default());
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(wiki.as_path()));
            assert!(!view.split);
            view.travel(0, false, window, cx);
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
        })
        .unwrap();
}

#[test]
fn wiki_hover_excerpt_uses_only_the_first_prose_paragraph() {
    use contwr::markdown::{MarkdownBlock, Style};

    let bold = "é".repeat(240);
    let source = format!(
        "## Overview\n\n> An epigraph\n\n- A list\n\n**{bold}** and *emphasis* with `code`.\n\nA second paragraph."
    );
    let Some(MarkdownBlock::Paragraph(excerpt)) = super::view::wiki_preview_paragraph(&source)
    else {
        panic!("expected the formatted paragraph");
    };
    assert_eq!(excerpt.text, format!("{bold} and emphasis with code."));
    for (text, style) in [
        (&*bold, Style::Strong),
        ("emphasis", Style::Emphasis),
        ("code", Style::Code),
    ] {
        assert!(
            excerpt
                .styles
                .iter()
                .any(|(range, found)| { *found == style && &excerpt.text[range.clone()] == text })
        );
    }
}

#[gpui::test]
fn outline_enter_inserts_a_sibling_and_alt_enter_inserts_a_child(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    vault
        .save(&outline, "- Opening\n- Ending\n".into())
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, outline.clone(), window, cx);
            view.show_form(0, Form::OutlineTitle(0), window, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Middle");
    cx.simulate_keystrokes(handle.into(), "alt-enter");
    cx.simulate_input(handle.into(), "A scene");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert_eq!(
        fs::read_to_string(directory.path().join(outline)).unwrap(),
        "- Opening\n- Middle\n  - A scene\n- Ending\n"
    );
}

#[test]
fn outline_numbering_and_removal_preserve_other_sections_and_linked_files() {
    let directory = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let path = vault.create(Kind::Outline, "Plan").unwrap();
    let scene = vault.create(Kind::Text, "Scene").unwrap();
    let source = "- Part One\n  - Opening [[Scene]]\n    - Beat\n  - Middle\n    - Another beat\n- Part Two\n  - Ending\n";
    vault.save(&path, source.into()).unwrap();
    let outline = Outline::read(&vault, &path);
    assert_eq!(
        outline.numbering(),
        ["I", "1", "1.1", "2", "2.1", "II", "1"]
    );
    let updated = outline.remove(source, 1).unwrap();
    assert_eq!(
        updated,
        "- Part One\n  - Middle\n    - Another beat\n- Part Two\n  - Ending\n"
    );
    vault.save(&path, updated).unwrap();
    assert!(directory.path().join(scene).is_file());
    assert_eq!(
        Outline::read(&vault, &path).numbering(),
        ["I", "1", "1.1", "II", "1"]
    );
}

#[gpui::test]
fn outline_chapter_link_stays_under_the_pointer_when_actions_appear(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    let chapter = vault.create(Kind::Text, "Arrival").unwrap();
    vault
        .save(
            &outline,
            "- First section [[Arrival]]\n  - A scene\n- Next section\n".into(),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, outline.clone(), window, cx)
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let link = app.debug_bounds("outline-chapter-0-0").unwrap();
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Home, window, cx)
        })
        .unwrap();
    app.simulate_mouse_move(link.center(), None, gpui::Modifiers::default());
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, outline.clone(), window, cx)
        })
        .unwrap();
    app.simulate_mouse_move(
        link.center() + gpui::point(px(1.), px(0.)),
        None,
        gpui::Modifiers::default(),
    );
    assert_eq!(app.debug_bounds("outline-chapter-0-0").unwrap(), link);
    let menu = app.debug_bounds("outline-actions-0").unwrap();
    assert!(menu.left() >= link.right());
    app.simulate_click(menu.center(), gpui::Modifiers::default());
    assert!(
        app.debug_bounds("context-menu/action/New chapter for this section")
            .is_some()
    );
    cx.simulate_keystrokes(handle.into(), "escape");
    app.simulate_click(link.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(chapter.as_path()));
        })
        .unwrap();
}

#[gpui::test]
fn wiki_sidebar_fuzzy_matches_categories_titles_aliases_and_tags(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let root = vault.create_wiki("Sangea", "").unwrap();
    let category = vault.create_wiki_category(&root, "Characters", "").unwrap();
    let entry = vault
        .create_in(Kind::Wiki, &category, "Captain Mira")
        .unwrap();
    vault.create_in(Kind::Wiki, &root, "Weather").unwrap();
    vault.set_metadata(&entry, true, "Star Sailor").unwrap();
    vault.set_metadata(&entry, false, "night-watch").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Wiki(root), window, cx);
            view.panes[0].wiki_closed.insert(category.clone());
            cx.notify();
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let category_row = "category/Wikis/Sangea/Characters";
    let entry_row = "entry/Wikis/Sangea/Characters/Captain Mira.md";
    let unrelated_row = "entry/Wikis/Sangea/Weather.md";
    for (query, show_entry) in [
        ("chrctrs", false),
        ("cpt mr", true),
        ("str slr", true),
        ("#nghtwtch", true),
    ] {
        handle
            .update(cx, |view, window, cx| {
                view.wiki_search[0].update(cx, |input, cx| input.set_text(query, window, cx));
            })
            .unwrap();
        assert!(app.debug_bounds(category_row).is_some(), "{query}");
        assert_eq!(app.debug_bounds(entry_row).is_some(), show_entry, "{query}");
        assert!(app.debug_bounds(unrelated_row).is_none(), "{query}");
    }
    let category_location = app.debug_bounds(category_row).unwrap().center();
    right_click(&mut app, category_location);
    let new_entry = app.debug_bounds("context-menu/action/New entry here").unwrap().center();
    app.simulate_click(new_entry, gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert!(view.panes[0].page == Page::Wiki(category.clone()));
            assert_eq!(view.form, Some((0, Form::new_document(Kind::Wiki))));
            assert_eq!(
                view.creation_fields.destination.as_ref(),
                Some(&category),
            );
        })
        .unwrap();
}

#[gpui::test]
fn wiki_category_defaults_and_infobox_stay_connected_to_markdown(cx: &mut TestAppContext) {
    use crate::vault::wiki_facts;

    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let root = vault.create_wiki("Sangea", "").unwrap();
    let category = vault.create_wiki_category(&root, "Characters", "").unwrap();
    let species = vault.create_in(Kind::Wiki, &root, "Demikin").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Wiki(category.clone()), window, cx);
        })
        .unwrap();

    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let description = app
        .debug_bounds("wiki-editable-CategoryDescription")
        .unwrap()
        .center();
    app.simulate_click(description, gpui::Modifiers::default());
    assert!(app.debug_bounds("wiki-inline-field").is_some());
    cx.simulate_input(handle.into(), "People in the story.");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Includes major and minor characters.");
    cx.simulate_keystrokes(handle.into(), "enter enter");
    cx.simulate_input(handle.into(), "A second paragraph.");
    assert!(app.debug_bounds("wiki-inline-field").is_some());
    assert_eq!(
        Vault::open(directory.path())
            .unwrap()
            .wiki_category(&category)
            .unwrap()
            .description,
        "People in the story.\nIncludes major and minor characters.\n\nA second paragraph."
    );
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Wiki(root.clone()), window, cx);
        })
        .unwrap();
    let summary = app.debug_bounds("wiki-category-description").unwrap();
    assert!(summary.size.height > px(0.));
    assert!(summary.size.height < px(51.));
    app.simulate_click(summary.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert!(view.panes[0].page == Page::Wiki(category.clone()));
        })
        .unwrap();
    let saved_description = app
        .debug_bounds("wiki-editable-CategoryDescription")
        .unwrap();
    app.simulate_click(saved_description.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("wiki-inline-field").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");
    let edit = |cx: &mut TestAppContext, form, value: &str| {
        handle
            .update(cx, |view, window, cx| view.show_form(0, form, window, cx))
            .unwrap();
        let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
        assert!(app.debug_bounds("wiki-inline-field").is_some(), "{form:?}");
        let current = handle
            .update(cx, |view, _, cx| view.form_input.read(cx).text().to_owned())
            .unwrap();
        cx.simulate_keystrokes(handle.into(), "ctrl-z");
        handle
            .update(cx, |view, _, cx| {
                assert_eq!(view.form_input.read(cx).text(), current);
            })
            .unwrap();
        cx.simulate_input(handle.into(), value);
        cx.simulate_keystrokes(handle.into(), "enter");
        handle
            .update(cx, |view, _, _| assert!(view.form.is_none()))
            .unwrap();
    };
    for name in ["Age", "Race"] {
        edit(cx, Form::CategoryFact, name);
    }
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let divider = app.debug_bounds("wiki-sidebar-divider").unwrap().center();
    let modifiers = gpui::Modifiers::default();
    app.simulate_event(gpui::MouseDownEvent {
        position: divider,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 1,
        first_mouse: false,
    });
    let expanded = divider + gpui::point(px(65.), px(0.));
    app.simulate_mouse_move(expanded, gpui::MouseButton::Left, modifiers);
    app.simulate_event(gpui::MouseUpEvent {
        position: expanded,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 1,
    });
    assert!(app.debug_bounds("wiki-sidebar-divider").unwrap().center().x > divider.x);

    let entry = category.join("Wize.md");
    handle
        .update(cx, |view, window, cx| {
            view.create_document(0, TemplateKey::Builtin(Kind::Wiki), "Wize", window, cx);
            let facts = wiki_facts(&view.vault.as_ref().unwrap().entries[&entry].text);
            assert_eq!(
                facts
                    .iter()
                    .map(|fact| (fact.name, fact.value))
                    .collect::<Vec<_>>(),
                [("Age", ""), ("Race", "")]
            );
        })
        .unwrap();
    edit(cx, Form::WikiAlias(None), "Little Vesper");
    edit(cx, Form::WikiAlias(Some(0)), "Vesper");
    edit(cx, Form::WikiFact(Some(1)), "A Demikin traveler");
    edit(cx, Form::WikiFact(None), "Affiliation: None");
    edit(cx, Form::WikiTags, "character");
    handle
        .update(cx, |view, window, cx| {
            let body = view.panes[0].editor().unwrap().input.read(cx).text();
            assert!(!body.contains("Also known as"));
            assert!(!body.contains("Tags:"));
            assert!(!body.contains("Affiliation"));
            assert!(!body.contains("Demikin"));
            let field = view.panes[0].editor().unwrap().input.clone();
            field.update(cx, |input, cx| {
                let at = input.text().len();
                input.select(at..at, cx);
                input.insert("Young traveler.", window, cx);
            });
            assert!(view.save_pane(0, cx));
        })
        .unwrap();

    let mut reopened = Vault::open(directory.path()).unwrap();
    assert_eq!(
        reopened.wiki_category(&category).unwrap().description,
        "People in the story.\nIncludes major and minor characters.\n\nA second paragraph."
    );
    assert_eq!(reopened.aliases(&entry).collect::<Vec<_>>(), ["Vesper"]);
    assert_eq!(reopened.saved_tags(&entry), ["character"]);
    let facts = wiki_facts(&reopened.entries[&entry].text);
    assert_eq!(
        facts.iter().map(|fact| fact.name).collect::<Vec<_>>(),
        ["Age", "Race", "Affiliation"]
    );
    assert_eq!(
        reopened.wiki_fact_target(&entry, facts[1].value),
        Some(species)
    );
    assert!(reopened.entries[&entry].text.contains("Young traveler."));
    reopened.set_wiki_fact(&entry, Some(0), None).unwrap();
    assert_eq!(wiki_facts(&reopened.entries[&entry].text).len(), 2);
    assert_eq!(
        reopened.wiki_category(&category).unwrap().facts,
        ["Age", "Race"]
    );
    assert_eq!(
        wiki_facts("# Imported\n\n- **Age:** 17\n\nBody")[0].value,
        "17"
    );
}

#[gpui::test]
fn history_and_continue_restore_a_manuscript_chapter_and_caret(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let first = vault.create(Kind::Text, "First").unwrap();
    let second = vault.create(Kind::Text, "Second").unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let text = format!(
        "{}Landing.",
        "Several lines above the caret.\n\n".repeat(45)
    );
    let caret = text.find("Landing").unwrap() + 4;
    vault.save(&second, text).unwrap();
    vault.attach(&book, &first).unwrap();
    vault.attach(&book, &second).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let assert_position = |view: &Workspace, cx: &gpui::App| {
        assert_eq!(view.panes[0].document(), Some(book.as_path()));
        let editor = view.panes[0].editor().unwrap();
        assert_eq!(editor.path, second);
        assert_eq!(editor.input.read(cx).cursor(), caret);
    };
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            view.start_editor(0, second.clone(), Some(caret), window, cx);
            view.open_document(0, draft.clone(), window, cx);
            view.travel(0, false, window, cx);
            assert_position(view, cx);
            view.travel(0, true, window, cx);
            view.open_document(0, book.clone(), window, cx);
            assert_position(view, cx);
            view.open_document(0, second.clone(), window, cx);
            assert_eq!(
                view.panes[0].editor().unwrap().input.read(cx).cursor(),
                caret
            );
            view.open_document(0, book.clone(), window, cx);
            assert_position(view, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    assert!(app.simulate_close());

    let resumed = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    let mut app = gpui::VisualTestContext::from_window(resumed.into(), cx);
    let button = app.debug_bounds("continue-writing").unwrap();
    app.simulate_click(button.center(), gpui::Modifiers::default());
    let assert_centered = |cx: &mut TestAppContext| {
        resumed
            .update(cx, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
        resumed
            .update(cx, |view, _, cx| {
                let pane = &view.panes[0];
                let editor = pane.editor().unwrap();
                let input = editor.input.read(cx);
                let caret = editor
                    .visual
                    .caret(input.cursor())
                    .or_else(|| input.caret_bounds(cx))
                    .unwrap();
                let center = pane.scroll.bounds().center().y;
                assert!(
                    (caret.center().y - center).abs() <= px(2.),
                    "caret at {:?}, viewport center at {center:?}",
                    caret.center().y
                );
            })
            .unwrap();
    };
    assert_centered(cx);
    resumed
        .update(cx, |view, window, cx| {
            assert_position(view, cx);
            view.open_document(0, draft.clone(), window, cx);
        })
        .unwrap();
    assert_centered(cx);
}

#[gpui::test]
fn wiki_entries_edit_and_select_across_paragraphs(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let page = vault.create(Kind::Wiki, "Copper").unwrap();
    let target = vault.create(Kind::Wiki, "Currency").unwrap();
    let original = "# Copper\n\n<!-- twome: wiki -->\n\n*Also known as: Coppers*\n\n## Minting\n\nFirst [[Currency|coins]].\n\nSecond paragraph.\n\nThird paragraph.";
    vault.save(&page, original.into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
        })
        .unwrap();

    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let input = handle
        .update(cx, |view, _, cx| {
            let input = view.panes[0].writing_input().unwrap().clone();
            let first = input.read(cx).text().find("First").unwrap();
            input.update(cx, |input, cx| input.select(first..first, cx));
            input
        })
        .unwrap();
    assert!(app.debug_bounds("visual-markdown-editor").is_some());
    assert!(app.debug_bounds("markdown-heading-level-2").is_some());
    let cursor = |cx: &mut TestAppContext| {
        handle
            .update(cx, |_, _, cx| input.read(cx).cursor())
            .unwrap()
    };
    let (first, second, third) = handle
        .update(cx, |_, _, cx| {
            let text = input.read(cx).text();
            assert!(text.starts_with("## Minting"));
            assert!(!text.contains("<!-- twome: wiki -->"));
            assert!(!text.contains("Also known as"));
            (
                text.find("First").unwrap(),
                text.find("Second").unwrap(),
                text.find("Third").unwrap(),
            )
        })
        .unwrap();
    assert_eq!(cursor(cx), first);
    cx.simulate_keystrokes(handle.into(), "tab");
    assert_eq!(cursor(cx), second);
    cx.simulate_keystrokes(handle.into(), "tab");
    assert_eq!(cursor(cx), third);
    cx.simulate_keystrokes(handle.into(), "shift-tab");
    assert_eq!(cursor(cx), second);

    let (drag_start, drag_end, second_bounds) = handle
        .update(cx, |view, _, _| {
            let visual = &view.panes[0].editor().unwrap().visual;
            (
                visual.caret(first).unwrap().center(),
                visual.caret(third).unwrap().center(),
                visual.caret(second).unwrap(),
            )
        })
        .unwrap();
    let modifiers = gpui::Modifiers::default();
    app.simulate_mouse_down(drag_start, gpui::MouseButton::Left, modifiers);
    app.simulate_mouse_move(drag_end, gpui::MouseButton::Left, modifiers);
    app.simulate_mouse_up(drag_end, gpui::MouseButton::Left, modifiers);
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(
                view.panes[0].editor().unwrap().visual.caret(second),
                Some(second_bounds)
            );
            let selection = input.read(cx).selection();
            assert!(selection.start < second && selection.end >= third);
            input.update(cx, |input, cx| input.select(second..second, cx));
        })
        .unwrap();

    cx.simulate_keystrokes(handle.into(), "up up");
    assert_eq!(cursor(cx), first);
    cx.simulate_keystrokes(handle.into(), "shift-down shift-down");
    handle
        .update(cx, |_, _, cx| {
            assert_eq!(input.read(cx).selection(), first..second);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "backspace");
    handle
        .update(cx, |_, _, cx| {
            assert!(!input.read(cx).text().contains("First"));
            assert!(input.read(cx).text().contains("Second paragraph."));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    assert!(
        handle
            .update(cx, |_, _, cx| input.read(cx).text().contains("First"))
            .unwrap()
    );

    handle
        .update(cx, |_, _, cx| {
            input.update(cx, |input, cx| input.select(second..second, cx))
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "backspace backspace");
    assert!(
        handle
            .update(cx, |_, _, cx| input
                .read(cx)
                .text()
                .contains("coins]].Second"))
            .unwrap()
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    handle
        .update(cx, |_, _, cx| {
            input.update(cx, |input, cx| {
                let paragraph_end =
                    input.text().find("Second paragraph.").unwrap() + "Second paragraph.".len();
                input.select(paragraph_end..paragraph_end, cx);
            });
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "delete delete");
    assert!(
        handle
            .update(cx, |_, _, cx| input
                .read(cx)
                .text()
                .contains("Second paragraph.Third"))
            .unwrap()
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    let caret = |cx: &mut TestAppContext, offset| {
        handle
            .update(cx, |view, _, _| {
                view.panes[0]
                    .editor()
                    .unwrap()
                    .visual
                    .caret(offset)
                    .unwrap()
            })
            .unwrap()
    };
    assert_eq!(
        caret(cx, second - 1).size.height,
        caret(cx, second).size.height
    );
    let third_before = caret(cx, third).top();
    handle
        .update(cx, |_, _, cx| {
            input.update(cx, |input, cx| input.select(third - 2..third - 2, cx));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "enter enter");
    assert_eq!(cursor(cx), third);
    assert!(caret(cx, third + 2).top() > third_before);
    cx.simulate_keystrokes(handle.into(), "backspace backspace");
    assert_eq!(caret(cx, third).top(), third_before);

    handle
        .update(cx, |_, _, cx| {
            let field = input.read(cx);
            let end = field.text().len();
            input.update(cx, |input, cx| input.select(end..end, cx));
        })
        .unwrap();
    let old_end = cursor(cx);
    cx.simulate_keystrokes(handle.into(), "enter enter");
    assert_eq!(cursor(cx), old_end + 2);
    assert!(caret(cx, old_end + 2).top() > caret(cx, old_end).bottom());
    assert_eq!(
        caret(cx, old_end + 1).size.height,
        caret(cx, old_end).size.height
    );
    assert!(app.debug_bounds("markdown-blank-line").is_some());
    cx.simulate_input(handle.into(), "  Saved edit.");
    handle
        .update(cx, |_, _, cx| {
            assert!(
                input
                    .read(cx)
                    .text()
                    .ends_with("Third paragraph.\n\n  Saved edit.")
            );
        })
        .unwrap();
    handle
        .update(cx, |view, _, cx| {
            let editor = view.panes[0].editor().unwrap();
            let text = editor.input.read(cx).text();
            let start = text.find("  Saved edit.").unwrap();
            let before = editor.visual.caret(start).unwrap();
            let after = editor.visual.caret(start + 2).unwrap();
            assert!(after.left() > before.left());
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-s");
    let saved = fs::read_to_string(directory.path().join(&page)).unwrap();
    assert!(saved.ends_with("\n\n  Saved edit."));
    assert!(saved.starts_with("# Copper\n"));
    assert!(saved.contains("<!-- twome: wiki -->"));
    assert!(saved.contains("*Also known as: Coppers*"));
    assert!(saved.contains("[[Currency|coins]]."));
    assert_eq!(
        Vault::open(directory.path())
            .unwrap()
            .resolve(&page, "Currency", true),
        Some(target)
    );
}

#[gpui::test]
fn files_browser_moves_a_selection_and_preserves_the_open_editor(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let first = vault.create(Kind::Text, "Crossing").unwrap();
    let second = vault.create(Kind::Text, "Harbour").unwrap();
    vault.save(&first, "First draft".into()).unwrap();
    vault.save(&second, "[[./Crossing.md]]".into()).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, first.clone(), window, cx);
            view.start_editor(0, first.clone(), Some(5), window, cx);
        })
        .unwrap();

    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), ">new folder");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Sangu");
    cx.simulate_keystrokes(handle.into(), "enter ctrl-space");
    cx.simulate_input(handle.into(), ">browse files");
    cx.simulate_keystrokes(handle.into(), "enter");

    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(180));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let panel = app.debug_bounds("vault-files-panel").unwrap();
    assert_eq!(panel.top(), px(view::TOOLBAR_HEIGHT));
    let texts = app.debug_bounds("folder/Texts").unwrap().center();
    right_click(&mut app, texts);
    let open = app.debug_bounds("context-menu/action/Open folder").unwrap().center();
    app.simulate_click(open, gpui::Modifiers::default());
    let crossing = app.debug_bounds("browse/Texts/Crossing.md").unwrap().center();
    let harbour = app.debug_bounds("browse/Texts/Harbour.md").unwrap().center();
    app.simulate_click(crossing, gpui::Modifiers::default());
    app.simulate_click(harbour, gpui::Modifiers { shift: true, ..Default::default() });
    right_click(&mut app, crossing);
    let move_files = app.debug_bounds("context-menu/action/Move to folder").unwrap().center();
    app.simulate_click(move_files, gpui::Modifiers::default());
    drop(app);
    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "Sangu");
    cx.simulate_keystrokes(handle.into(), "enter escape");

    let new = PathBuf::from("Sangu/Crossing.md");
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.panes[0].document(), Some(new.as_path()));
            let editor = view.panes[0].editor().unwrap();
            assert_eq!(editor.path, new);
            assert_eq!(editor.input.read(cx).cursor(), 5);
            assert!(view.form.is_none());
        })
        .unwrap();
    cx.simulate_input(handle.into(), " revised");
    cx.simulate_keystrokes(handle.into(), "ctrl-s");
    let vault = Vault::open(directory.path()).unwrap();
    assert_eq!(vault.entries[&new].text, "First revised draft");
    assert_eq!(
        vault.resolve(Path::new("Sangu/Harbour.md"), "./Crossing.md", true),
        Some(new.clone())
    );
    let session = read_test_session(config.path());
    assert!(session.vaults[0].recent_documents().contains(&new));
    assert!(!session.vaults[0].recent_documents().contains(&first));
}

#[gpui::test]
fn deleting_an_open_file_requires_confirmation_and_keeps_a_recoverable_copy(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let path = vault.create(Kind::Text, "Crossing").unwrap();
    vault.save(&path, "My draft.".into()).unwrap();
    let art = vault.create_folder("Texts/Art").unwrap();
    fs::write(directory.path().join(&art).join("map.png"), b"image bytes").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()), config.path().to_owned(), window, cx,
        )
    });
    handle.update(cx, |view, window, cx| {
        view.open_document(0, path.clone(), window, cx);
        view.show_form(0, Form::Files, window, cx);
    }).unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let modifiers = gpui::Modifiers::default();
    cx.dispatcher.advance_clock(Duration::from_millis(180));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let folder = app.debug_bounds("folder/Texts").unwrap().center();
    app.simulate_click(folder, modifiers);
    for cancel in [true, false] {
        let file = app.debug_bounds("browse/Texts/Crossing.md").unwrap().center();
        right_click(&mut app, file);
        let delete = app.debug_bounds("context-menu/action/Delete file").unwrap().center();
        app.simulate_click(delete, modifiers);
        assert!(directory.path().join(&path).exists());
        handle.update(cx, |view, window, cx| {
            assert_eq!(view.form, Some((0, Form::DeleteVaultItem { from_files: true, folder: false })));
            if !cancel {
                view.submit_form(window, cx);
            }
        }).unwrap();
        if cancel {
            cx.simulate_keystrokes(handle.into(), "escape");
            cx.dispatcher.advance_clock(Duration::from_millis(180));
            app.update(|window, cx| window.simulate_next_frame(cx));
        }
    }
    assert!(!directory.path().join(&path).exists());
    let trash = fs::read_dir(directory.path().join(".twome/trash")).unwrap()
        .next().unwrap().unwrap().path();
    assert_eq!(fs::read_to_string(trash.join(&path)).unwrap(), "My draft.");
    handle.update(cx, |view, _, _| {
        assert_eq!(view.form, Some((0, Form::Files)));
        assert!(view.panes[0].page == Page::Home);
        assert!(!view.vault.as_ref().unwrap().entries.contains_key(&path));
    }).unwrap();

    cx.dispatcher.advance_clock(Duration::from_millis(180));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let location = app.debug_bounds("folder/Texts/Art").unwrap().center();
    right_click(&mut app, location);
    let delete = app.debug_bounds("context-menu/action/Delete folder").unwrap().center();
    app.simulate_click(delete, modifiers);
    let asset = art.join("map.png");
    assert!(directory.path().join(&asset).exists());
    handle.update(cx, |view, window, cx| {
        assert_eq!(view.form, Some((0, Form::DeleteVaultItem { from_files: true, folder: true })));
        view.submit_form(window, cx);
        assert!(!view.vault.as_ref().unwrap().folders.contains(&art));
    }).unwrap();
    assert!(!directory.path().join(&art).exists());
    let recovered = fs::read_dir(directory.path().join(".twome/trash")).unwrap()
        .flatten().find_map(|entry| fs::read(entry.path().join(&asset)).ok())
        .unwrap();
    assert_eq!(recovered, b"image bytes");
}

#[gpui::test]
fn dragging_files_opens_folders_and_moves_the_selection(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let first = vault.create(Kind::Text, "Crossing").unwrap();
    let second = vault.create(Kind::Text, "Harbour").unwrap();
    vault.create_folder("Drafts/Book").unwrap();
    vault.save(&second, "[[./Crossing.md]]".into()).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()), config.path().to_owned(), window, cx,
        )
    });
    handle.update(cx, |view, window, cx| view.show_form(0, Form::Files, window, cx)).unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(180));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let modifiers = gpui::Modifiers::default();
    let folder = app.debug_bounds("folder/Texts").unwrap().center();
    app.simulate_click(folder, modifiers);
    let crossing = app.debug_bounds("browse/Texts/Crossing.md").unwrap().center();
    let harbour = app.debug_bounds("browse/Texts/Harbour.md").unwrap().center();
    let ctrl = gpui::Modifiers { control: true, ..Default::default() };
    app.simulate_click(crossing, ctrl);
    app.simulate_click(harbour, ctrl);

    let parent = app.debug_bounds("files-parent").unwrap();
    let list = app.debug_bounds("vault-files-list").unwrap();
    assert_eq!(parent.size.width, list.size.width);
    assert!(parent.bottom() <= list.top());

    let source = app.debug_bounds("browse/Texts/Crossing.md").unwrap().center();
    let left = gpui::MouseButton::Left;
    app.simulate_mouse_move(source, None, modifiers);
    app.simulate_event(gpui::MouseDownEvent {
        position: source, modifiers, button: left, click_count: 1, first_mouse: false,
    });
    app.simulate_mouse_move(gpui::point(source.x + px(16.), source.y), left, modifiers);

    for (target, folder) in [("files-parent", ""), ("folder/Drafts", "Drafts"), ("folder/Drafts/Book", "Drafts/Book")] {
        let location = app.debug_bounds(target).unwrap().center();
        app.simulate_mouse_move(location, left, modifiers);
        cx.dispatcher.advance_clock(Duration::from_millis(700));
        app.update(|window, cx| window.simulate_next_frame(cx));
        handle.update(cx, |view, _, _| {
            assert_eq!(view.file_browser.folder, Path::new(folder));
            assert_eq!(view.form, Some((0, Form::Files)));
        }).unwrap();
    }
    assert!(directory.path().join(&first).exists());
    let destination = app.debug_bounds("vault-files-list").unwrap().center();
    app.simulate_mouse_move(destination, left, modifiers);
    app.simulate_event(gpui::MouseUpEvent {
        position: destination, modifiers, button: left, click_count: 1,
    });
    assert!(!directory.path().join(first).exists());
    assert!(!directory.path().join(second).exists());
    let vault = Vault::open(directory.path()).unwrap();
    assert_eq!(
        vault.resolve(Path::new("Drafts/Book/Harbour.md"), "./Crossing.md", true),
        Some(PathBuf::from("Drafts/Book/Crossing.md")),
    );
    handle.update(cx, |view, _, _| assert_eq!(view.form, Some((0, Form::Files)))).unwrap();
}

#[gpui::test]
fn manuscript_panel_opens_on_hover_and_reorders_chapters(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let first = vault.create(Kind::Text, "Crossing").unwrap();
    let second = vault.create(Kind::Text, "Harbour").unwrap();
    vault
        .save(&first, "Long first chapter.\n\n".repeat(90))
        .unwrap();
    vault.attach(&book, &first).unwrap();
    vault.attach(&book, &second).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let (scroll, surface) = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            (
                view.panes[0].scroll.clone(),
                view.manuscript_surfaces[0].clone(),
            )
        })
        .unwrap();

    let clock = cx.dispatcher.clone();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let advance_frame = |app: &mut gpui::VisualTestContext, ms| {
        clock.advance_clock(Duration::from_millis(ms));
        app.update(|window, cx| window.simulate_next_frame(cx));
    };
    let modifiers = gpui::Modifiers::default();
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
    assert!(app.debug_bounds("manuscript-panel-edge-right-0").is_none());
    let right = gpui::point(scroll.bounds().right() - px(3.), scroll.bounds().center().y);
    app.simulate_mouse_move(right, None, modifiers);
    advance_frame(&mut app, 500);
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
    let hover = app
        .debug_bounds("manuscript-panel-edge-left-0")
        .unwrap()
        .center();
    app.simulate_mouse_move(hover, None, modifiers);
    advance_frame(&mut app, 160);
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
    app.simulate_mouse_move(hover + gpui::point(px(0.), px(16.)), None, modifiers);
    advance_frame(&mut app, 140);
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
    app.simulate_mouse_move(scroll.bounds().center(), None, modifiers);
    advance_frame(&mut app, 400);
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
    app.simulate_mouse_move(hover, None, modifiers);
    advance_frame(&mut app, 270);
    let start = app.debug_bounds("manuscript-panel-0").unwrap();
    advance_frame(&mut app, 20);
    let _ = app.debug_bounds("manuscript-panel-0");
    advance_frame(&mut app, 25);
    let middle = app.debug_bounds("manuscript-panel-0").unwrap();
    let renders = app.update(|_, cx| surface.read(cx).renders);
    advance_frame(&mut app, 22);
    let _ = app.debug_bounds("manuscript-panel-0");
    assert_eq!(app.update(|_, cx| surface.read(cx).renders), renders);
    advance_frame(&mut app, 53);
    let end = app.debug_bounds("manuscript-panel-0").unwrap();
    assert_eq!(start, middle);
    assert_eq!(middle, end);
    assert_eq!(end.left(), scroll.bounds().left());
    assert!(app.debug_bounds("chapter-marker-0-0").is_none());
    app.simulate_mouse_move(scroll.bounds().center(), None, modifiers);
    advance_frame(&mut app, 100);
    assert_eq!(app.debug_bounds("manuscript-panel-0"), Some(end));
    app.simulate_mouse_move(end.center(), None, modifiers);
    advance_frame(&mut app, 350);
    assert_eq!(app.debug_bounds("manuscript-panel-0"), Some(end));
    app.simulate_mouse_move(scroll.bounds().center(), None, modifiers);
    advance_frame(&mut app, 160);
    advance_frame(&mut app, 45);
    assert_eq!(app.debug_bounds("manuscript-panel-0"), Some(end));
    advance_frame(&mut app, 75);
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
    let writing = gpui::point(px(300.), px(300.));
    app.simulate_mouse_move(writing, None, modifiers);
    app.simulate_event(gpui::ScrollEvent {
        position: writing,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -px(420.))),
        ..Default::default()
    });
    let precise = scroll.offset().y;
    assert!(precise < -px(100.));
    app.simulate_event(gpui::ScrollEvent {
        position: writing,
        delta: gpui::ScrollDelta::Lines(gpui::point(0., -3.)),
        ..Default::default()
    });
    assert_eq!(scroll.offset().y, precise);
    advance_frame(&mut app, 60);
    let easing = scroll.offset().y;
    assert!(easing < precise);
    advance_frame(&mut app, 70);
    assert!(
        scroll.offset().y < easing,
        "precise={precise:?}, easing={easing:?}, final={:?}",
        scroll.offset().y
    );
    app.simulate_mouse_move(hover, None, modifiers);
    advance_frame(&mut app, 270);
    advance_frame(&mut app, 120);

    let grip = app
        .debug_bounds("manuscript-chapter-grip-0-1")
        .unwrap()
        .center();
    let target = app
        .debug_bounds("manuscript-panel-chapter-0-0")
        .unwrap()
        .center();
    app.simulate_mouse_move(grip, None, modifiers);
    app.simulate_event(gpui::MouseDownEvent {
        position: grip,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 1,
        first_mouse: false,
    });
    app.simulate_mouse_move(target, gpui::MouseButton::Left, modifiers);
    app.simulate_event(gpui::MouseUpEvent {
        position: target,
        modifiers,
        button: gpui::MouseButton::Left,
        click_count: 1,
    });
    let jump = app
        .debug_bounds("jump-to-manuscript-chapter-0-1")
        .unwrap()
        .center();
    app.simulate_click(jump, modifiers);

    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].editor().unwrap().path, first);
        })
        .unwrap();
    let reopened = Vault::open(directory.path()).unwrap();
    let chapters: Vec<_> = reopened
        .chapters(&book)
        .into_iter()
        .map(|chapter| chapter.path.unwrap())
        .collect();
    assert_eq!(chapters, [second, first]);
}

#[gpui::test]
fn creation_picker_preserves_the_title_and_links_the_exact_outline(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let plan = vault.create(Kind::Outline, "Plan").unwrap();
    // Name resolution relative to the book would incorrectly pick this one.
    vault
        .create_in(Kind::Outline, Path::new("Manuscripts/Outlines"), "Plan")
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(730.), px(560.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let click = |app: &mut gpui::VisualTestContext, id: &'static str| {
        let bounds = app
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        app.simulate_click(bounds.center(), gpui::Modifiers::default());
    };
    cx.simulate_keystrokes(handle.into(), "ctrl-n");
    cx.simulate_input(handle.into(), "Crossing.md");
    cx.dispatcher.advance_clock(Duration::from_millis(160));
    app.update(|window, cx| window.simulate_next_frame(cx));
    click(&mut app, "creation-Template");
    cx.simulate_input(handle.into(), "manuscript");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert!(app.debug_bounds("creation-Outline").is_some());
    cx.simulate_keystrokes(handle.into(), "tab");
    cx.simulate_keystrokes(handle.into(), "enter");
    // GPUI activates focused buttons on release. simulate_keystrokes only sends key down.
    app.simulate_event(gpui::KeyUpEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
    });
    assert!(app.debug_bounds("creation-picker").is_some());
    cx.simulate_input(handle.into(), "Scratch/Nested");
    cx.simulate_keystrokes(handle.into(), "escape");
    assert!(app.debug_bounds("creation-picker").is_none());
    assert!(!directory.path().join("Scratch").exists());
    click(&mut app, "creation-Outline");
    assert!(app.debug_bounds("creation-picker").is_some());
    cx.simulate_input(handle.into(), "Plan");
    cx.dispatcher.advance_clock(Duration::from_millis(160));
    app.update(|window, cx| window.simulate_next_frame(cx));
    // The local Plan sorts first. Choose the vault-level Plan with the same title.
    cx.simulate_keystrokes(handle.into(), "down enter");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.creation_fields.outline.as_ref(), Some(&plan));
            assert_eq!(view.form_input.read(cx).text(), "Crossing.md");
            assert!(view.form_input.read(cx).focus().is_focused(window));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "enter");
    let vault = Vault::open(directory.path()).unwrap();
    assert_eq!(
        vault.outline(Path::new("Manuscripts/Crossing.md")),
        Some(plan)
    );
}

#[gpui::test]
fn creation_from_files_keeps_the_folder_and_rejects_duplicate_names(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let folder = Path::new("Drafts/Act One");
    let existing = vault.create_in(Kind::Text, folder, "Night").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(820.), px(620.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.file_browser.folder = folder.to_owned();
            view.show_form(0, Form::Files, window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(160));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let button = app.debug_bounds("new-file-here").unwrap();
    app.simulate_click(button.center(), gpui::Modifiers::default());
    cx.simulate_input(handle.into(), "Night");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.creation_fields.destination.as_deref(), Some(folder));
            assert!(view.form_error.as_ref().unwrap().contains("already exists"));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "escape");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::Files)));
            assert_eq!(view.file_browser.folder, folder);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-n");
    cx.simulate_input(handle.into(), "Dawn");
    cx.simulate_keystrokes(handle.into(), "enter");
    let reopened = Vault::open(directory.path()).unwrap();
    assert_eq!(
        reopened.entries[&existing].text,
        vault.entries[&existing].text
    );
    assert!(reopened.entries.contains_key(&folder.join("Dawn.md")));
}

#[gpui::test]
fn creation_panels_use_folder_and_initial_content(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::new_document(Kind::Text), window, cx)
        })
        .unwrap();
    cx.simulate_input(handle.into(), "Discard this draft");
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.simulate_click(gpui::point(px(30.), px(400.)), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();
    assert!(
        !directory
            .path()
            .join("Texts/Discard this draft.md")
            .exists()
    );

    let manuscript = PathBuf::from("Project/Book.md");
    let chapter = PathBuf::from("Project/Drafts/Crossing.md");
    for (form, title, folder, initial) in [
        (
            Form::new_document(Kind::Manuscript),
            "Book",
            "Project",
            "Outlines/Plan.md",
        ),
        (
            Form::NewChapter,
            "Crossing",
            "Project/Drafts",
            "First paragraph.",
        ),
    ] {
        handle
            .update(cx, |view, window, cx| {
                view.show_form(0, form, window, cx);
            })
            .unwrap();
        cx.dispatcher.advance_clock(Duration::from_millis(160));
        app.update(|window, cx| window.simulate_next_frame(cx));
        cx.simulate_input(handle.into(), title);
        let button = app.debug_bounds("creation-Folder").unwrap();
        app.simulate_click(button.center(), gpui::Modifiers::default());
        assert!(app.debug_bounds("creation-picker").is_some());
        cx.simulate_input(handle.into(), folder);
        cx.simulate_keystrokes(handle.into(), "enter");
        assert!(!directory.path().join(folder).exists());
        assert!(app.debug_bounds("creation-picker").is_none());
        if form == Form::NewChapter {
            let toggle = app.debug_bounds("creation-initial").unwrap();
            app.simulate_click(toggle.center(), gpui::Modifiers::default());
            cx.simulate_input(handle.into(), initial);
            cx.simulate_keystrokes(handle.into(), "ctrl-enter");
        } else {
            let select = app.debug_bounds("creation-Outline").unwrap();
            app.simulate_click(select.center(), gpui::Modifiers::default());
            cx.simulate_input(handle.into(), initial);
            cx.simulate_keystrokes(handle.into(), "enter");
            assert!(app.debug_bounds("creation-picker").is_none());
            cx.simulate_keystrokes(handle.into(), "enter");
        }
        handle
            .update(cx, |view, _, _| assert!(view.form.is_none()))
            .unwrap();
    }
    let vault = Vault::open(directory.path()).unwrap();
    assert_eq!(vault.outline(&manuscript), Some(outline));
    assert_eq!(vault.chapters(&manuscript)[0].path.as_ref(), Some(&chapter));
    assert!(vault.entries[&chapter].text.contains("First paragraph."));
}

#[gpui::test]
fn local_template_documents_use_the_shared_editor_and_keep_their_binding(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    vault.create_folder("Outlines").unwrap();
    vault.create(Kind::Text, "Scratch").unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let tile = "create-template/local.character-sheet";
    let collection = "home-template/local.character-sheet";
    assert!(app.debug_bounds(tile).is_none());
    assert!(app.debug_bounds(collection).is_none());
    let folder = config.path().join("plugins/character-sheet");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("plugin.toml"),
        include_str!("../../examples/plugins/character-sheet/plugin.toml"),
    )
    .unwrap();
    fs::write(
        folder.join("starter.md"),
        include_str!("../../examples/plugins/character-sheet/starter.md"),
    )
    .unwrap();
    fs::write(
        folder.join("style.toml"),
        include_str!("../../examples/plugins/character-sheet/style.toml"),
    )
    .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "> refresh vault from disk");
    cx.simulate_keystrokes(handle.into(), "enter");
    assert!(app.debug_bounds(tile).is_some());
    assert!(app.debug_bounds(collection).is_some());

    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "> new character sheet");
    assert!(
        app.debug_bounds("command-template/local.character-sheet")
            .is_some()
    );
    cx.simulate_keystrokes(handle.into(), "escape");
    cx.dispatcher.advance_clock(Duration::from_millis(120));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let position = app.debug_bounds(tile).unwrap().center();
    app.simulate_click(position, gpui::Modifiers::default());
    cx.simulate_input(handle.into(), "Mara");
    cx.simulate_keystrokes(handle.into(), "enter");

    let path = Path::new("Characters/Mara.md");
    let marker = "<!-- twome: template local.character-sheet -->\n";
    let saved = fs::read_to_string(directory.path().join(path)).unwrap();
    assert!(saved.starts_with(&format!("{marker}# Mara\n\n## Overview")));
    assert!(app.debug_bounds("template-entry-heading").is_some());
    assert!(app.debug_bounds("visual-markdown-editor").is_some());
    assert!(app.debug_bounds("markdown-heading-level-2").is_some());
    let overview = app.debug_bounds("template-section/Overview").unwrap();
    let background = app.debug_bounds("template-section/Background").unwrap();
    assert!(overview.bottom() <= background.top());
    assert!(app.debug_bounds("template-fields").is_some());
    let role = app.debug_bounds("empty-template-field/Role").unwrap();
    app.simulate_click(role.center(), gpui::Modifiers::default());
    cx.simulate_input(handle.into(), " Cartographer");
    cx.simulate_keystrokes(handle.into(), "ctrl-s");
    assert!(
        fs::read_to_string(directory.path().join(path))
            .unwrap()
            .contains("- **Role**: Cartographer")
    );

    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "## Background\n\nFrom the coast.");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Now living inland.");
    cx.dispatcher.advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let body = "## Background\n\nFrom the coast.\nNow living inland.";
    assert_eq!(
        fs::read_to_string(directory.path().join(path)).unwrap(),
        format!("{marker}{body}")
    );

    let moved = Path::new("Outlines/Mara.md");
    handle
        .update(cx, |view, window, cx| {
            view.rename_document(path, "Mara the navigator", cx)
                .unwrap();
            view.move_current_document(0, window, cx);
            view.submit_move_files(0, "Outlines", window, cx);
            assert_eq!(view.panes[0].document(), Some(moved));
            view.refresh(window, cx);
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.entries[moved].kind, Kind::Text);
            assert_eq!(vault.entries[moved].title, "Mara the navigator");
            let editor = view.panes[0].editor().unwrap().input.read(cx);
            assert!(!editor.text().contains(marker.trim_end()));
            assert_eq!(editor.cursor(), editor.text().len());
        })
        .unwrap();
    let moved_path = directory.path().join(moved);
    assert!(fs::read_to_string(&moved_path).unwrap().starts_with(marker));
    assert!(!directory.path().join(path).exists());

    handle
        .update(cx, |view, window, cx| view.vault_home_only(window, cx))
        .unwrap();
    let texts = app.debug_bounds("home-category-Texts").unwrap();
    app.simulate_click(texts.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("home-card/Texts/Scratch.md").is_some());
    assert!(app.debug_bounds("home-card/Outlines/Mara.md").is_none());

    let tab = app.debug_bounds(collection).unwrap();
    app.simulate_click(tab.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("home-card/Texts/Scratch.md").is_none());
    let card = app.debug_bounds("home-card/Outlines/Mara.md").unwrap();
    app.simulate_click(card.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(moved));
            view.travel(0, false, window, cx);
        })
        .unwrap();
    assert!(app.debug_bounds("home-card/Outlines/Mara.md").is_some());

    let position = app.debug_bounds(tile).unwrap().center();
    app.simulate_click(position, gpui::Modifiers::default());
    cx.dispatcher.advance_clock(Duration::from_millis(120));
    app.update(|window, cx| window.simulate_next_frame(cx));
    fs::rename(folder, config.path().join("character-sheet-disabled")).unwrap();
    handle
        .update(cx, |view, window, cx| view.refresh(window, cx))
        .unwrap();
    assert!(app.debug_bounds(tile).is_none());
    assert!(app.debug_bounds(collection).is_none());
    assert!(app.debug_bounds("home-card/Outlines/Mara.md").is_some());

    let fresh_config = tempfile::tempdir().unwrap();
    let fallback = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            fresh_config.path().to_owned(),
            window,
            cx,
        )
    });
    fallback
        .update(cx, |view, window, cx| {
            assert_eq!(view.templates.iter().count(), 4);
            view.open_document(0, moved.to_owned(), window, cx);
        })
        .unwrap();
    let mut fallback_app = gpui::VisualTestContext::from_window(fallback.into(), cx);
    assert!(
        fallback_app
            .debug_bounds("visual-markdown-editor")
            .is_some()
    );
    cx.simulate_input(fallback.into(), "Added without the plugin. ");
    cx.simulate_keystrokes(fallback.into(), "ctrl-s");
    let saved = fs::read_to_string(moved_path).unwrap();
    assert!(saved.starts_with(marker));
    assert!(saved.contains("Added without the plugin."));
}

#[gpui::test]
fn template_fields_edit_inline_without_raw_markdown_and_notices_auto_fade(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let plugin = config.path().join("plugins").join("character");
    fs::create_dir_all(plugin.join("templates")).unwrap();
    fs::write(
        plugin.join("plugin.toml"),
        r#"version = 2
id = "official.char-inline"
name = "Character Inline"

[[templates]]
id = "sheet"
name = "character sheet"
default_folder = "Characters"
starter = "templates/sheet.md"
style = "templates/sheet.style.toml"

[[templates.fields]]
key = "role"
label = "Role"
kind = "select"
options = ["Protagonist", "Supporting"]
default = "Supporting"

[[templates.fields]]
key = "goal"
label = "Goal"
default = ""
"#,
    )
    .unwrap();
    fs::write(
        plugin.join("templates/sheet.md"),
        "## Overview\n\n- **Role**: {{role}}\n- **Goal**: {{goal}}\n\n## Background\n\n## Notes\n",
    )
    .unwrap();
    fs::write(
        plugin.join("templates/sheet.style.toml"),
        "[sections.Overview]\nlayout = \"grid\"\ncolumns = 2\n\n[sections.Notes]\nlayout = \"collapsed\"\n",
    )
    .unwrap();

    Vault::open(directory.path()).unwrap();
    let doc_path = Path::new("Characters/Elena.md");
    fs::create_dir_all(directory.path().join("Characters")).unwrap();
    fs::write(
        directory.path().join(doc_path),
        "<!-- twome: template official.char-inline.sheet -->\n# Elena\n\n## Overview\n\n- **Role**: Supporting\n- **Goal**:\n\n## Background\n\n## Notes\n",
    )
    .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, doc_path.to_owned(), window, cx);
        })
        .unwrap();
    app.run_until_parked();

    assert!(app.debug_bounds("template-entry-heading").is_some());
    assert!(app.debug_bounds("template-grid").is_some());

    // Clicking an empty field opens an inline input while keeping the grid structured (never raw Markdown).
    let goal = app.debug_bounds("empty-template-field/Goal").unwrap();
    app.simulate_click(goal.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("template-inline-field").is_some());
    assert!(app.debug_bounds("template-grid").is_some());
    cx.simulate_input(handle.into(), "Find the silver key");
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    assert!(app.debug_bounds("template-inline-field").is_none());
    assert!(app.debug_bounds("template-field/Goal").is_some());

    // Clicking a filled field also edits inline without exploding the property card.
    let role = app.debug_bounds("template-field/Role").unwrap();
    app.simulate_click(role.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("template-inline-field").is_some());
    assert!(app.debug_bounds("template-grid").is_some());
    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "Protagonist");
    cx.simulate_keystrokes(handle.into(), "ctrl-s");
    app.run_until_parked();

    let saved = fs::read_to_string(directory.path().join(doc_path)).unwrap();
    assert!(saved.contains("- **Role**: Protagonist"), "{saved}");
    assert!(saved.contains("- **Goal**: Find the silver key"), "{saved}");

    // Informational notices appear calmly in `notice` (not red `status`) and auto-fade.
    handle
        .update(cx, |view, _, cx| {
            view.set_notice("Installed demo", cx);
            assert_eq!(view.notice.as_deref(), Some("Installed demo"));
            assert!(view.status.is_none());
        })
        .unwrap();
    cx.dispatcher.advance_clock(Duration::from_secs(4));
    app.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert!(view.notice.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn splitting_a_templated_chapter_keeps_the_binding_through_undo(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let chapter = Path::new("Chapter.md");
    let marker = "<!-- twome: template local.draft -->\n";
    let original = format!("{marker}Opening paragraph. Second paragraph.");
    fs::write(directory.path().join(chapter), &original).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Draft").unwrap();
    vault.attach(&book, chapter).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let split_at = "Opening paragraph. ".len();
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book, window, cx);
            view.start_editor(0, chapter.to_owned(), Some(split_at), window, cx);
        })
        .unwrap();
    split_chapter_at_caret(cx, handle.into());
    let continuation = Path::new("Chapter 2.md");
    assert_eq!(
        fs::read_to_string(directory.path().join(chapter)).unwrap(),
        format!("{marker}Opening paragraph. "),
    );
    assert_eq!(
        fs::read_to_string(directory.path().join(continuation)).unwrap(),
        "Second paragraph.",
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    assert_eq!(
        fs::read_to_string(directory.path().join(chapter)).unwrap(),
        original
    );
    assert!(!directory.path().join(continuation).exists());
    handle
        .update(cx, |view, _, cx| {
            let editor = view.panes[0].editor().unwrap();
            assert_eq!(editor.path, chapter);
            assert_eq!(editor.input.read(cx).cursor(), split_at);
        })
        .unwrap();
}

#[gpui::test]
fn live_markdown_is_shared_across_text_wiki_and_manuscript(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let text = vault.create(Kind::Text, "Opening").unwrap();
    let source = "It began at dawn.\n\n# Heading\n## Heading\n### Heading\n#### Heading\n##### Heading\n###### Heading\n\n- First\n- Second\n\n3. Third\n";
    vault.save(&text, source.into()).unwrap();
    let book = vault.create(Kind::Manuscript, "Draft").unwrap();
    vault.attach(&book, &text).unwrap();
    let wiki = vault.create_wiki("World", source).unwrap();
    let entry = vault.create_in(Kind::Wiki, &wiki, "Village").unwrap();
    vault
        .save(&entry, format!("# Village\n\n{source}"))
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, text, window, cx)
        })
        .unwrap();
    let heading_heights = |app: &mut gpui::VisualTestContext| {
        let heights = [
            "markdown-heading-level-1",
            "markdown-heading-level-2",
            "markdown-heading-level-3",
            "markdown-heading-level-4",
            "markdown-heading-level-5",
            "markdown-heading-level-6",
        ]
        .map(|selector| app.debug_bounds(selector).unwrap().size.height);
        assert!(
            heights.windows(2).all(|pair| pair[0] > pair[1]),
            "{heights:?}"
        );
        heights
    };
    let text_heights = heading_heights(&mut app);
    assert!(app.debug_bounds("markdown-bullet-0").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Wiki(wiki), window, cx)
        })
        .unwrap();
    assert_eq!(heading_heights(&mut app), text_heights);
    assert!(app.debug_bounds("markdown-bullet-0").is_some());
    assert!(app.debug_bounds("wiki-entry-excerpt").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, entry, window, cx)
        })
        .unwrap();
    assert!(app.debug_bounds("visual-markdown-editor").is_some());
    assert_eq!(heading_heights(&mut app), text_heights);
    assert!(app.debug_bounds("markdown-bullet-0").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book, window, cx)
        })
        .unwrap();
    assert!(app.debug_bounds("chapter-drop-cap").is_some());
    let path = handle
        .update(cx, |view, _, _| {
            let book = view.panes[0].document().unwrap();
            view.vault.as_ref().unwrap().chapters(book)[0]
                .path
                .clone()
                .unwrap()
        })
        .unwrap();
    handle
        .update(cx, |view, window, cx| {
            view.start_editor(0, path, Some(0), window, cx);
        })
        .unwrap();
    assert!(app.debug_bounds("chapter-drop-cap").is_some());
    assert!(app.debug_bounds("visual-markdown-editor").is_some());
    assert_eq!(heading_heights(&mut app), text_heights);
    assert!(app.debug_bounds("markdown-bullet-0").is_some());
}

#[gpui::test]
fn explicit_wikilinks_use_the_link_color_and_solid_underline(cx: &mut TestAppContext) {
    use contwr::theme::ActiveTheme;
    use contwr::markdown::MarkdownBlock;

    let directory = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let note = vault.create(Kind::Text, "Note").unwrap();
    let oak = vault.create(Kind::Wiki, "Oak").unwrap();
    let document = live::Document::read(&vault, &note, "Oak and [[Oak|the oak]].");
    let [MarkdownBlock::Paragraph(inline)] = document.blocks[0].nodes.as_slice() else {
        panic!("Expected a paragraph");
    };
    assert_eq!(inline.text, "Oak and the oak.");
    assert!(
        inline
            .links
            .iter()
            .all(|(_, url)| internal_path(url) == Some(oak.clone()))
    );

    cx.update(contwr::init_for_tests);
    cx.update(|cx| {
        let theme = cx.theme();
        let highlights =
            references::inline_highlights(inline, &theme.colors, theme.underline_thickness());
        let [(range, style)] = highlights.as_slice() else {
            panic!("Expected only the explicit link to use the link highlight");
        };
        assert_eq!(&inline.text[range.clone()], "the oak");
        assert_eq!(style.color, Some(theme.colors.link));
        let underline = style.underline.unwrap();
        assert_eq!(underline.color, Some(theme.colors.link.opacity(0.4)));
        assert!(!underline.wavy);
    });
}

#[gpui::test]
fn markdown_pairs_only_skip_generated_closers_and_wrap_selections(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let note = vault.create(Kind::Text, "Note").unwrap();
    let prefix = "Start ";
    vault.save(&note, prefix.into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let input = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, note.clone(), window, cx);
            view.start_editor(0, note, Some(prefix.len()), window, cx);
            view.panes[0].writing_input().unwrap().clone()
        })
        .unwrap();
    let check = |cx: &mut TestAppContext, text: &str, selection: std::ops::Range<usize>| {
        handle
            .update(cx, |_, _, cx| {
                let field = input.read(cx);
                assert_eq!(field.text(), text);
                assert_eq!(field.selection(), selection);
            })
            .unwrap();
    };
    let reset = |cx: &mut TestAppContext, text: &str, selection: std::ops::Range<usize>| {
        handle
            .update(cx, |_, window, cx| {
                input.update(cx, |input, cx| {
                    input.set_text(text, window, cx);
                    input.select(selection, cx);
                });
            })
            .unwrap();
    };

    cx.simulate_input(handle.into(), "($");
    check(cx, "Start ($$)", 8..8);
    cx.simulate_input(handle.into(), "x$)");
    check(cx, "Start ($x$)", 11..11);
    cx.simulate_input(handle.into(), "[[");
    check(cx, "Start ($x$)[[]]", 13..13);
    cx.simulate_keystrokes(handle.into(), "backspace backspace");
    check(cx, "Start ($x$)", 11..11);

    reset(cx, "猫\r\n犬", 0.."猫\r\n犬".len());
    cx.simulate_input(handle.into(), "{");
    check(cx, "{猫\r\n犬}", 1..9);
    reset(cx, "End ]", 4..4);
    cx.simulate_input(handle.into(), "]");
    check(cx, "End ]]", 5..5);
    reset(cx, "", 0..0);
    cx.simulate_input(handle.into(), "[");
    cx.simulate_keystrokes(handle.into(), "left");
    cx.simulate_input(handle.into(), "猫");
    cx.simulate_keystrokes(handle.into(), "right");
    cx.simulate_input(handle.into(), "]");
    check(cx, "猫[]", 5..5);
    reset(cx, "", 0..0);
    cx.simulate_input(handle.into(), "don't \\*");
    check(cx, "don't \\*", 8..8);
    cx.simulate_input(handle.into(), "\"");
    check(cx, "don't \\*\"\"", 9..9);
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    check(cx, "don't \\*", 8..8);

    reset(cx, "", 0..0);
    cx.simulate_input(handle.into(), "* Item");
    check(cx, "* Item", 6..6);
    reset(cx, "", 0..0);
    cx.simulate_input(handle.into(), "***");
    cx.simulate_keystrokes(handle.into(), "enter");
    check(cx, "***\n", 4..4);
    reset(cx, "", 0..0);
    cx.simulate_input(handle.into(), "$$");
    check(cx, "$$$$", 2..2);
    cx.simulate_keystrokes(handle.into(), "enter");
    check(cx, "$$\n\n$$", 3..3);
    reset(cx, "", 0..0);
    cx.simulate_input(handle.into(), "```mermaid");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "flowchart LR");
    cx.simulate_keystrokes(handle.into(), "enter");
    check(cx, "```mermaid\nflowchart LR\n\n```", 24..24);
}

#[gpui::test]
fn markdown_link_completion_supports_text_files_and_preserves_a_display_name(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let note = vault.create(Kind::Text, "Note").unwrap();
    let docks = vault.create(Kind::Text, "North Docks").unwrap();
    let original = "[[Missing|Display name]] and ";
    vault.save(&note, original.into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let input = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, note.clone(), window, cx);
            view.start_editor(0, note.clone(), Some(original.len()), window, cx);
            view.panes[0].writing_input().unwrap().clone()
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.simulate_input(handle.into(), "[[North");
    handle
        .update(cx, |_, _, cx| {
            assert_eq!(input.read(cx).text(), format!("{original}[[North]]"));
        })
        .unwrap();
    assert!(app.debug_bounds("link-completion-option-0").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");
    assert!(app.debug_bounds("link-completion").is_none());
    cx.simulate_input(handle.into(), " D");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, _, cx| {
            let text = input.read(cx).text();
            assert!(text.starts_with(original) && text.ends_with("]]"));
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.mentions(&note, text)[0].target, docks);
            input.update(cx, |input, cx| input.select(2..9, cx));
        })
        .unwrap();
    cx.simulate_input(handle.into(), "North");
    let option = app
        .debug_bounds("link-completion-option-0")
        .unwrap()
        .center();
    app.simulate_click(option, gpui::Modifiers::default());
    handle
        .update(cx, |view, _, cx| {
            let text = input.read(cx).text();
            let mentions = view.vault.as_ref().unwrap().mentions(&note, text);
            assert_eq!(mentions.len(), 2);
            assert_eq!(mentions[0].label, "Display name");
            assert_eq!(mentions[0].target, docks);
        })
        .unwrap();
}

#[gpui::test]
fn markdown_hover_opens_previews_for_links_and_wiki_mentions(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let note = vault.create(Kind::Text, "Note").unwrap();
    let oak = vault.create(Kind::Wiki, "Oak").unwrap();
    let source = "First paragraph.\n\nOak and [[Oak|the oak]] and [site](https://example.com).";
    vault.save(&note, source.into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, note, window, cx)
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    for (text, target) in [
        ("Oak and", HoverTarget::Document(oak.clone())),
        ("the oak", HoverTarget::Document(oak)),
        ("site", HoverTarget::External("https://example.com".into())),
    ] {
        let offset = source.find(text).unwrap() + 1;
        let position = handle
            .update(&mut app, |view, _, _| {
                view.panes[0]
                    .editor()
                    .unwrap()
                    .visual
                    .caret(offset)
                    .unwrap()
                    .center()
            })
            .unwrap();
        app.simulate_mouse_move(position, None, gpui::Modifiers::default());
        assert!(app.debug_bounds("wiki-preview-card").is_some(), "{text}");
        handle
            .update(&mut app, |view, _, _| {
                assert!(view.panes[0].link_hover.as_ref().unwrap().target == target);
            })
            .unwrap();
    }
}

#[gpui::test]
fn wiki_heading_sizes_follow_the_markers_as_they_are_typed(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let wiki = vault.create(Kind::Wiki, "Heading test").unwrap();
    vault
        .save(
            &wiki,
            "# Heading test\n\n# Section\n\nThe paragraph.".into(),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, wiki, window, cx)
        })
        .unwrap();
    let mut height = app
        .debug_bounds("markdown-heading-level-1")
        .unwrap()
        .size
        .height;
    for selector in [
        "markdown-heading-level-2",
        "markdown-heading-level-3",
        "markdown-heading-level-4",
        "markdown-heading-level-5",
        "markdown-heading-level-6",
    ] {
        cx.simulate_input(handle.into(), "#");
        let next = app.debug_bounds(selector).unwrap().size.height;
        assert!(next < height);
        height = next;
    }

    let caret = |app: &mut gpui::VisualTestContext, offset| {
        handle
            .update(app, |view, _, _| {
                view.panes[0]
                    .editor()
                    .unwrap()
                    .visual
                    .caret(offset)
                    .unwrap()
            })
            .unwrap()
    };
    let heading_text = "###### ".len();
    let paragraph = "###### Section\n\n".len();
    let bottom = caret(&mut app, paragraph + 4).center();
    app.simulate_click(bottom, gpui::Modifiers::default());
    let title = caret(&mut app, heading_text + 2).center();
    assert_eq!(
        caret(&mut app, 0).left(),
        caret(&mut app, heading_text).left()
    );
    app.simulate_click(title, gpui::Modifiers::default());
    assert!(caret(&mut app, 0).left() < caret(&mut app, heading_text).left());
    assert_eq!(
        app.debug_bounds("markdown-heading-level-6")
            .unwrap()
            .size
            .height,
        height
    );
}

#[gpui::test]
fn manuscript_drop_cap_wraps_two_lines_and_stays_while_editing(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Draft").unwrap();
    let chapter = vault.create(Kind::Text, "Opening").unwrap();
    let paragraph =
        "An opening paragraph with enough words to fill several lines of the manuscript. "
            .repeat(5);
    vault.save(&chapter, paragraph).unwrap();
    vault.attach(&book, &chapter).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let cap_bounds = |app: &mut gpui::VisualTestContext| {
        let cap = app.debug_bounds("chapter-drop-cap").unwrap();
        let opening = app.debug_bounds("drop-cap-opening").unwrap();
        let continuation = app.debug_bounds("drop-cap-continuation").unwrap();
        assert_eq!(continuation.left(), cap.left());
        assert!(opening.left() > cap.left());
        assert!(continuation.top() >= cap.bottom());
        (opening.size, continuation.size)
    };
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book, window, cx)
        })
        .unwrap();
    let reading = cap_bounds(&mut app);
    handle
        .update(cx, |view, window, cx| {
            view.start_editor(0, chapter, Some(0), window, cx)
        })
        .unwrap();
    assert!(app.debug_bounds("visual-markdown-editor").is_some());
    assert_eq!(cap_bounds(&mut app), reading);
}

#[gpui::test]
fn wiki_description_joins_soft_lines_and_preserves_explicit_breaks(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let root = vault
        .create_wiki("World", "First line. Second line.")
        .unwrap();
    let soft = vault
        .create_wiki_category(&root, "Soft", "First line.\nSecond line.")
        .unwrap();
    let hard = vault
        .create_wiki_category(&root, "Hard", "First line.  \nSecond line.")
        .unwrap();
    let paragraphs = vault
        .create_wiki_category(&root, "Paragraphs", "First line.\n\nSecond line.")
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let height = |folder, cx: &mut TestAppContext, app: &mut gpui::VisualTestContext| {
        handle
            .update(cx, |view, window, cx| {
                view.navigate(0, Page::Wiki(folder), window, cx)
            })
            .unwrap();
        app.debug_bounds("wiki-editable-CategoryDescription")
            .unwrap()
            .size
            .height
    };
    let single_line = height(root, cx, &mut app);
    assert_eq!(height(soft, cx, &mut app), single_line);
    assert_eq!(height(hard, cx, &mut app), single_line * 2.);
    assert!(height(paragraphs, cx, &mut app) > single_line * 2.);
}
#[gpui::test]
fn image_menu_opens_edits_replaces_and_removes_a_linked_image(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let source = "Before.\n\n[![Old alt][graphic]](#after)\n\n## After {#after}\n\n[graphic]: ./image.svg \"Credits\"\n";
    let svg = include_bytes!("../../stwdiu_colored.svg");
    let replacement = files.path().join("replacement.svg");
    fs::write(&replacement, svg).unwrap();

    let mut vault = Vault::open(directory.path()).unwrap();
    let page = vault.create(Kind::Text, "Picture").unwrap();
    let original = directory
        .path()
        .join(page.parent().unwrap())
        .join("image.svg");
    fs::write(&original, svg).unwrap();
    vault.save(&page, source.into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1040.), px(720.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();

    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let image = app.debug_bounds("image-control").unwrap();
    assert!(image.size.width > px(0.) && image.size.height > px(0.));
    app.simulate_click(image.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("image-preview").is_some());
    app.simulate_keystrokes("escape");
    assert!(app.debug_bounds("image-preview").is_none());

    let image = app.debug_bounds("image-control").unwrap();
    right_click(&mut app, image.center());
    let edit = app
        .debug_bounds("context-menu/action/Edit alt text")
        .unwrap();
    app.simulate_click(edit.center(), gpui::Modifiers::default());
    app.simulate_input("New alt");
    app.simulate_keystrokes("enter");
    handle
        .update(cx, |view, _, cx| {
            let input = view.panes[0].editor().unwrap().input.read(cx);
            assert!(
                input
                    .text()
                    .contains("[![New alt](<./image.svg> \"Credits\")](#after)")
            );
            assert_eq!(input.cursor(), 0);
        })
        .unwrap();

    let image = app.debug_bounds("image-control").unwrap();
    right_click(&mut app, image.center());
    let replace = app
        .debug_bounds("context-menu/action/Replace image")
        .unwrap();
    app.simulate_click(replace.center(), gpui::Modifiers::default());
    cx.simulate_path_prompt_response(|_| Some(vec![replacement]));
    cx.run_until_parked();
    let asset = fs::read_dir(directory.path().join("Attachments"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read(&asset).unwrap(), svg);
    handle
        .update(cx, |view, _, cx| {
            let input = view.panes[0].editor().unwrap().input.read(cx);
            assert!(input.text().contains("[![New alt](<../Attachments/"));
            assert!(input.text().contains("> \"Credits\")](#after)"));
            assert!(view.save_pane(0, cx));
            view.panes[0].close_editor();
            cx.notify();
        })
        .unwrap();

    let image = app.debug_bounds("image-control").unwrap();
    right_click(&mut app, image.center());
    let remove = app
        .debug_bounds("context-menu/action/Remove image")
        .unwrap();
    app.simulate_click(remove.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| assert!(view.panes[0].editor().is_none()))
        .unwrap();
    let saved = fs::read_to_string(directory.path().join(page)).unwrap();
    assert!(!saved.contains("!["));
    assert!(!saved.contains("](#after)"));
    assert!(saved.contains("[graphic]: ./image.svg \"Credits\""));
    assert!(app.debug_bounds("image-control").is_none());
    assert!(original.is_file());
    assert!(asset.is_file());
}

#[gpui::test]
fn wiki_cover_can_open_and_be_removed_without_removing_the_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let wiki = vault.create_wiki("World", "Places").unwrap();
    let page = vault.create_in(Kind::Wiki, &wiki, "Village").unwrap();
    vault
        .set_wiki_cover(&page, "svg", include_bytes!("../../stwdiu_colored.svg"))
        .unwrap();
    let asset = vault.wiki_cover(&page).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1040.), px(720.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx)
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let cover = app.debug_bounds("wiki-entry-cover").unwrap();
    assert!(cover.size.width > px(0.));
    app.simulate_click(cover.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("image-preview").is_some());
    app.simulate_keystrokes("escape");

    right_click(&mut app, cover.center());
    assert!(
        app.debug_bounds("context-menu/action/Change cover")
            .is_some()
    );
    let remove = app
        .debug_bounds("context-menu/action/Remove cover")
        .unwrap();
    app.simulate_click(remove.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("wiki-entry-cover").is_none());
    assert!(asset.is_file());
    assert!(
        Vault::open(directory.path())
            .unwrap()
            .wiki_cover(&page)
            .is_none()
    );
}

#[gpui::test]
fn writing_tools_retract_without_reflow_and_typing_dismisses_navigation(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    vault
        .save(&draft, "The first line.\n\nThe second line.".into())
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let clock = cx.dispatcher.clone();
    let advance = |app: &mut gpui::VisualTestContext, ms| {
        clock.advance_clock(Duration::from_millis(ms));
        app.update(|window, cx| window.simulate_next_frame(cx));
    };
    assert!(app.debug_bounds("project-sidebar").is_some());
    let item = app.debug_bounds("project-item/Texts/Draft.md").unwrap();
    app.simulate_click(item.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("project-sidebar").is_none());
    let bar = app.debug_bounds("writing-tools").unwrap();
    let painted_height = |app: &mut gpui::VisualTestContext| {
        app.update(|window, cx| {
            use contwr::theme::ActiveTheme;
            let bounds = bar.scale(window.scale_factor());
            let backing = window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.bounds == bounds)
                .unwrap();
            assert_eq!(backing.background, cx.theme().colors.bg.into());
            backing.content_mask.bounds.intersect(&bounds).size.height
        })
    };
    let full = painted_height(&mut app);
    let text = app.debug_bounds("visual-markdown-editor").unwrap();
    let page = app.debug_bounds("pane-frame-0").unwrap();
    let inset = app.update(|window, _| page.top().scale(window.scale_factor()));
    assert!(page.top() > px(0.) && page.left() == page.top());
    advance(&mut app, 1900);
    advance(&mut app, 150);
    assert!(app.debug_bounds("writing-tools").is_none());
    assert_eq!(app.debug_bounds("visual-markdown-editor").unwrap(), text);
    app.simulate_mouse_move(
        gpui::point(px(300.), px(5.)),
        None,
        gpui::Modifiers::default(),
    );
    // The controls must be ready before the pointer moves off the edge.
    assert!(app.debug_bounds("writing-tools").is_some());
    let edge = gpui::point(px(300.), px(5.));
    let body = gpui::point(px(300.), px(350.));
    app.simulate_mouse_move(edge, None, gpui::Modifiers::default());
    advance(&mut app, 40);
    let opening = painted_height(&mut app);
    assert!(opening > inset && opening < full);
    advance(&mut app, 110);
    assert_eq!(painted_height(&mut app), full);
    app.simulate_mouse_move(body, None, gpui::Modifiers::default());
    advance(&mut app, 120);
    advance(&mut app, 55);
    let closing = painted_height(&mut app);
    assert!(closing > inset && closing < full);
    assert_eq!(app.debug_bounds("visual-markdown-editor"), Some(text));
    app.simulate_mouse_move(edge, None, gpui::Modifiers::default());
    assert_eq!(painted_height(&mut app), closing);
    advance(&mut app, 150);
    assert_eq!(painted_height(&mut app), full);
    app.simulate_mouse_move(body, None, gpui::Modifiers::default());
    advance(&mut app, 120);
    advance(&mut app, 80);
    let last = painted_height(&mut app);
    assert!(last >= inset && last < closing);
    advance(&mut app, 30);
    assert!(app.debug_bounds("writing-tools").is_none());
    app.simulate_mouse_move(edge, None, gpui::Modifiers::default());
    let links = app.debug_bounds("toggle-links-0").unwrap();
    app.simulate_click(links.center(), gpui::Modifiers::default());
    let panel = app.debug_bounds("document-panel-0").unwrap();
    assert_eq!(panel.right(), page.right());
    assert!(panel.top() >= app.debug_bounds("writing-tools").unwrap().bottom());
    assert!(panel.size.height < page.size.height / 2.);
    assert_eq!(app.debug_bounds("visual-markdown-editor").unwrap(), text);
    cx.simulate_keystrokes(handle.into(), "escape ctrl-shift-b");
    assert!(app.debug_bounds("project-sidebar").is_some());
    let drawer = app.debug_bounds("project-drawer").unwrap();
    assert_eq!(drawer.left(), page.left());
    assert!(drawer.top() > page.top() && drawer.bottom() < page.bottom());
    assert_eq!(app.debug_bounds("visual-markdown-editor").unwrap(), text);
    cx.simulate_input(handle.into(), "New ");
    advance(&mut app, 150);
    assert!(app.debug_bounds("project-sidebar").is_none());
    assert!(app.debug_bounds("writing-tools").is_none());
    cx.simulate_input(handle.into(), "more ");
    advance(&mut app, 35);
    assert!(app.debug_bounds("writing-tools").is_none());
    handle
        .update(cx, |view, _, cx| {
            assert!(
                view.panes[0]
                    .writing_input()
                    .unwrap()
                    .read(cx)
                    .text()
                    .contains("New ")
            );
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "escape");
    advance(&mut app, 150);
    assert!(app.debug_bounds("writing-tools").is_some());
    cx.update(|cx| cx.set_reduce_motion(true));
    app.simulate_keystrokes("escape");
    assert!(app.debug_bounds("writing-tools").is_none());
    app.simulate_keystrokes("escape");
    assert_eq!(painted_height(&mut app), full);
}

#[gpui::test]
fn split_search_opens_in_the_empty_pane_and_preserves_the_original(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let other = vault.create(Kind::Text, "Research").unwrap();
    vault.create(Kind::Outline, "Outline").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(900.), px(680.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            view.toggle_split(window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    assert!(app.debug_bounds("split-picker").is_some());
    assert!(app.debug_bounds("split-file/Texts/Draft.md").is_none());
    assert!(app.debug_bounds("daily-word-goal").is_none());
    cx.simulate_input(handle.into(), "rsrch");
    assert!(app.debug_bounds("split-file/Texts/Research.md").is_some());
    assert!(app.debug_bounds("split-file/Outlines/Outline.md").is_none());
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
            assert_eq!(view.panes[1].document(), Some(other.as_path()));
            assert!(view.form.is_none());
            view.close_pane(1, window, cx);
            view.toggle_split(window, cx);
            view.swap_panes(window, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "escape");
    handle
        .update(cx, |view, _, _| {
            assert!(!view.split);
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
            assert!(view.panes[0].picker.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn first_chapter_is_available_on_a_quiet_page_and_counts_only_the_draft(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let draft = vault.create(Kind::Text, "Short draft").unwrap();
    assert_eq!(vault.entries[&draft].draft_words, 0);
    vault
        .save(&draft, "# Short draft\n\nOne line.".into())
        .unwrap();
    assert_eq!(vault.entries[&draft].draft_words, 2);
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(570.), px(510.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let modifiers = gpui::Modifiers::default();
    assert!(app.debug_bounds("project-sidebar").is_none());
    let toggle = app.debug_bounds("toggle-sidebar").unwrap();
    app.simulate_click(toggle.center(), modifiers);
    let row = app
        .debug_bounds("project-item/Manuscripts/Book.md")
        .unwrap();
    app.simulate_click(row.center(), modifiers);
    assert!(app.debug_bounds("project-sidebar").is_none());
    cx.dispatcher.advance_clock(Duration::from_secs(2));
    app.update(|window, cx| window.simulate_next_frame(cx));
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("writing-tools").is_none());
    let action = app.debug_bounds("first-chapter").unwrap();
    app.simulate_click(action.center(), modifiers);
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(book.as_path()));
            assert_eq!(view.form, Some((0, Form::NewChapter)));
        })
        .unwrap();
}

#[gpui::test]
fn narrow_split_outline_keeps_chapter_links_below_the_title(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let chapter = vault.create(Kind::Text, "Arrival").unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    vault
        .save(&outline, "- Arrival [[Arrival]]\n".into())
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(900.), px(510.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            // Keep the outline itself compact within a supported two-pane window.
            view.appearance.layout.writing_width = 400.;
            view.open_document(0, draft.clone(), window, cx);
            view.toggle_split(window, cx);
            view.open_document(1, outline, window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let link = app.debug_bounds("outline-chapter-0-0").unwrap();
    let actions = app.debug_bounds("outline-actions-0").unwrap();
    let pane = app.debug_bounds("pane-frame-1").unwrap();
    assert!(link.top() >= actions.bottom());
    assert!(link.left() >= pane.left() && link.right() <= pane.right());
    app.simulate_click(link.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
            assert_eq!(view.panes[1].document(), Some(chapter.as_path()));
        })
        .unwrap();
}

#[gpui::test]
fn chapter_actions_share_the_left_navigator_and_preserve_the_draft(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let chapter = vault.create(Kind::Text, "Chapter").unwrap();
    vault.attach(&book, &chapter).unwrap();
    let outline = vault.create(Kind::Outline, "Plan").unwrap();
    vault.save(&outline, "- A turning point\n".into()).unwrap();
    vault.attach(&book, &outline).unwrap();
    let before = vault.entries[&book].text.clone();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(570.), px(510.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let scroll = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            view.panes[0].scroll.clone()
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let chapters = app.debug_bounds("toggle-chapters-0").unwrap();
    let original = scroll.bounds();
    app.simulate_click(chapters.center(), gpui::Modifiers::default());
    let panel = app.debug_bounds("manuscript-panel-0").unwrap();
    assert_eq!(panel.left(), original.left());
    assert!(panel.bottom() <= original.bottom());
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let create = app.debug_bounds("chapter-panel-new-chapter").unwrap();
    app.simulate_click(create.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("new-chapter-form-0").is_some());
    assert!(app.debug_bounds("toolbar-form").is_none());
    assert_eq!(scroll.bounds(), original);
    cx.simulate_keystrokes(handle.into(), "escape");
    assert_eq!(app.debug_bounds("manuscript-panel-0").unwrap(), panel);
    assert!(app.debug_bounds("new-chapter-form-0").is_none());
    let actions = app.debug_bounds("chapter-actions-0-0").unwrap();
    app.simulate_click(actions.center(), gpui::Modifiers::default());
    let assign = app
        .debug_bounds("context-menu/action/Assign outline row")
        .unwrap();
    app.simulate_click(assign.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("toolbar-form").is_none());
    let row = app.debug_bounds("assign-row/Some(0)").unwrap();
    app.simulate_click(row.center(), gpui::Modifiers::default());
    assert_ne!(
        Vault::open(directory.path()).unwrap().entries[&book].text,
        before
    );
    assert_eq!(app.debug_bounds("manuscript-panel-0").unwrap(), panel);
    let find = app.debug_bounds("find-chapter-0").unwrap();
    app.simulate_click(find.center(), gpui::Modifiers::default());
    cx.simulate_input(handle.into(), "unmatched");
    assert!(app.debug_bounds("jump-to-manuscript-chapter-0-0").is_none());
    cx.simulate_keystrokes(handle.into(), "escape");
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
    assert_eq!(scroll.bounds(), original);
    app.simulate_click(chapters.center(), gpui::Modifiers::default());
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("manuscript-panel-0").is_some());
    app.simulate_click(chapters.center(), gpui::Modifiers::default());
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
}

#[gpui::test]
fn chapter_search_and_edge_hover_return_to_the_draft(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let chapters: Vec<_> = (1..=16)
        .map(|number| {
            let path = vault
                .create(Kind::Text, &format!("Passage {number}"))
                .unwrap();
            vault.attach(&book, &path).unwrap();
            path
        })
        .collect();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(900.), px(510.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book, window, cx);
            view.start_editor(0, chapters[0].clone(), None, window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.simulate_input(handle.into(), "Draft");
    cx.simulate_keystrokes(handle.into(), "ctrl-j");
    cx.dispatcher.advance_clock(Duration::from_millis(160));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let panel = app.debug_bounds("manuscript-panel-0").unwrap();
    assert!(app.debug_bounds("toolbar-form").is_none());
    cx.simulate_input(handle.into(), "12");
    let filtered = app.debug_bounds("manuscript-panel-0").unwrap();
    assert_eq!(filtered.top(), panel.top());
    assert!(filtered.size.height < panel.size.height);
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Continued");
    handle
        .update(cx, |view, _, cx| {
            let pane = &view.panes[0];
            assert_eq!(pane.selected_editor.as_ref(), Some(&chapters[11]));
            assert!(
                pane.editors[&chapters[0]]
                    .input
                    .read(cx)
                    .text()
                    .contains("Draft")
            );
            assert!(
                pane.editor()
                    .unwrap()
                    .input
                    .read(cx)
                    .text()
                    .contains("Continued")
            );
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-j");
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let rows = app.debug_bounds("chapter-list-0").unwrap();
    let active = app.debug_bounds("manuscript-panel-chapter-0-11").unwrap();
    assert!(active.top() >= rows.top() && active.bottom() <= rows.bottom());
    cx.simulate_input(handle.into(), "Passage");
    cx.simulate_keystrokes(handle.into(), "down enter");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].selected_editor.as_ref(), Some(&chapters[1]));
        })
        .unwrap();
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let edge = app
        .debug_bounds("manuscript-panel-edge-left-0")
        .unwrap()
        .center();
    app.simulate_mouse_move(edge, None, gpui::Modifiers::default());
    cx.dispatcher.advance_clock(Duration::from_millis(420));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("manuscript-panel-0").is_some());
    cx.simulate_input(handle.into(), "Writing");
    cx.dispatcher.advance_clock(Duration::from_millis(500));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("manuscript-panel-0").is_none());
}

#[gpui::test]
fn cutouts_grow_on_both_axes_and_shrink_to_their_anchor(cx: &mut TestAppContext) {
    use contwr::surfaces::{Cutout, PanelOrigin};
    use gpui::{IntoElement, Styled, div, point};

    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(770.), px(510.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let base = point(px(88.), px(96.));
    let full = size(px(200.), px(80.));
    for (origin, anchor) in [
        (PanelOrigin::Left, point(px(0.), px(40.))),
        (PanelOrigin::Right, point(px(200.), px(40.))),
        (PanelOrigin::Bottom, point(px(100.), px(80.))),
        (PanelOrigin::Top, point(px(100.), px(0.))),
        (PanelOrigin::Center, point(px(100.), px(40.))),
        (
            PanelOrigin::Pointer(base - point(px(1.), px(17.))),
            point(px(-1.), px(-17.)),
        ),
        (
            PanelOrigin::Pointer(base + point(px(201.), px(81.))),
            point(px(201.), px(81.)),
        ),
    ] {
        let mut frame = |amount, closing| {
            app.draw(base, full, |_, _| {
                Cutout::tracked(origin, amount, closing, div().size_full()).into_element()
            })
            .1
        };
        let start = frame(0., false);
        assert_eq!(start.origin, base + anchor);
        let half = frame(0.5, false);
        assert_eq!(half.origin, base + anchor / 2.);
        assert_eq!(half.size, size(px(100.), px(40.)));
        assert_eq!(frame(1., false), gpui::Bounds::new(base, full));
        assert_eq!(frame(0.5, true), half);
    }
}

#[gpui::test]
fn writing_font_picker_filters_and_commits_inside_settings(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.font_choices = ["Georgia", "DejaVu Serif", "DejaVu Sans"]
                .into_iter()
                .map(|name| contwr::controls::Choice::new(name, name))
                .collect();
            view.show_form(0, Form::Settings, window, cx);
        })
        .unwrap();
    cx.dispatcher.advance_clock(Duration::from_millis(150));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let button = app.debug_bounds("writing-font").unwrap();
    app.simulate_click(button.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("settings-font-popover").is_some());
    cx.simulate_input(handle.into(), "dej");
    cx.simulate_keystrokes(handle.into(), "down enter");
    assert!(app.debug_bounds("settings-font-popover").is_none());
    let saved = config::Appearance::load(config.path()).unwrap();
    assert_eq!(saved.typography.writing_font, "DejaVu Sans");
    app.simulate_click(button.center(), gpui::Modifiers::default());
    cx.simulate_keystrokes(handle.into(), "escape");
    assert!(app.debug_bounds("settings-font-popover").is_none());
    assert_eq!(app.debug_bounds("writing-font"), Some(button));
}

#[gpui::test]
fn icon_tooltip_grows_from_the_hover_point_and_leaves_the_toolbar_in_place(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1000.), px(640.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let toggle = app.debug_bounds("toggle-sidebar").unwrap();
    let pointer = toggle.center();
    app.simulate_mouse_move(pointer, None, gpui::Modifiers::default());
    assert!(app.debug_bounds("contwr-tooltip").is_none());
    cx.dispatcher.advance_clock(Duration::from_millis(500));
    app.update(|window, cx| window.simulate_next_frame(cx));
    let tooltip = app.debug_bounds("contwr-tooltip").unwrap();
    // A small move on the same button must not drag the origin along with it.
    app.simulate_mouse_move(
        pointer + gpui::point(px(6.), px(0.)),
        None,
        gpui::Modifiers::default(),
    );
    cx.dispatcher.advance_clock(Duration::from_millis(30));
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.update(|window, _| {
        let pointer = pointer.scale(window.scale_factor());
        let tooltip = tooltip.scale(window.scale_factor());
        assert!(window.painted_quads().iter().any(|quad| {
            let bounds = quad.bounds;
            bounds.left() >= pointer.x
                && bounds.left() <= tooltip.left()
                && bounds.top() > pointer.y
                && bounds.top() < tooltip.top()
                && bounds.size.width < tooltip.size.width
        }));
    });
    cx.dispatcher.advance_clock(Duration::from_millis(120));
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(app.debug_bounds("contwr-tooltip"), Some(tooltip));
    assert_eq!(app.debug_bounds("toggle-sidebar"), Some(toggle));
    app.simulate_mouse_move(
        gpui::point(px(500.), px(400.)),
        None,
        gpui::Modifiers::default(),
    );
    app.update(|window, cx| window.simulate_next_frame(cx));
    assert!(app.debug_bounds("contwr-tooltip").is_none());
}

#[gpui::test]
fn writing_shortcuts_toggle_markdown_and_respect_focus(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let draft = Vault::open(dir.path())
        .unwrap()
        .create(Kind::Text, "Draft")
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(Some(dir.path().into()), config.path().into(), window, cx)
    });
    let field = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft, window, cx);
            let input = view.panes[0].writing_input().unwrap().clone();
            input.update(cx, |field, cx| {
                field.set_text("A café today", window, cx);
                field.select(2..7, cx);
            });
            input
        })
        .unwrap();
    let check = |cx: &mut TestAppContext, expected: &str, selection: Range<usize>| {
        cx.update(|cx| {
            assert_eq!(field.read(cx).text(), expected);
            assert_eq!(field.read(cx).selection(), selection);
        });
    };
    cx.simulate_keystrokes(handle.into(), "ctrl-b");
    check(cx, "A **café** today", 4..9);
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse("ctrl-b").unwrap(),
        is_held: true,
        prefer_character_input: false,
    });
    check(cx, "A **café** today", 4..9);
    cx.simulate_keystrokes(handle.into(), "ctrl-i");
    check(cx, "A ***café*** today", 5..10);
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    check(cx, "A **café** today", 4..9);
    cx.simulate_keystrokes(handle.into(), "ctrl-y");
    check(cx, "A ***café*** today", 5..10);
    cx.simulate_keystrokes(handle.into(), "ctrl-b ctrl-i");
    check(cx, "A café today", 2..7);
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "> highlight");
    cx.simulate_keystrokes(handle.into(), "ctrl-i ctrl-b");
    check(cx, "A café today", 2..7);
    cx.simulate_keystrokes(handle.into(), "enter");
    check(cx, "A ==café== today", 4..9);
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-h end ctrl-i");
    check(cx, "A café today**", 14..14);
    cx.simulate_input(handle.into(), "now");
    cx.simulate_keystrokes(handle.into(), "ctrl-i");
    check(cx, "A café today*now*", 18..18);
}

#[gpui::test]
fn shortcut_settings_record_reassign_remove_and_reset(cx: &mut TestAppContext) {
    use crate::actions::Action;
    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().into(), window, cx)
    });
    let saved = || config::preferences(config.path()).1.unwrap();
    let click = |app: &mut gpui::VisualTestContext, selector: &'static str| {
        let bounds = app
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("Missing {selector}"));
        app.simulate_click(bounds.center(), gpui::Modifiers::default());
    };
    cx.simulate_keystrokes(handle.into(), "ctrl-,");
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(180));
    app.update(|window, cx| window.simulate_next_frame(cx));
    click(&mut app, "settings-shortcuts");
    cx.simulate_input(handle.into(), "palette");
    assert!(app.debug_bounds("add-shortcut/bold").is_none());
    click(&mut app, "add-shortcut/open palette");
    cx.simulate_keystrokes(handle.into(), "ctrl-p enter");
    assert_eq!(saved().get("Ctrl+P"), Some(&Action::Palette));
    assert_eq!(saved().get("Ctrl+Space"), Some(&Action::Palette));
    click(&mut app, "shortcut/Ctrl+P");
    cx.simulate_keystrokes(handle.into(), "ctrl-i escape");
    assert_eq!(saved().get("Ctrl+I"), Some(&Action::Italic));
    click(&mut app, "shortcut/Ctrl+P");
    cx.simulate_keystrokes(handle.into(), "ctrl-i");
    assert_eq!(saved().get("Ctrl+I"), Some(&Action::Italic));
    click(&mut app, "save-shortcut");
    assert_eq!(saved().get("Ctrl+I"), Some(&Action::Palette));
    assert_eq!(saved().get("Ctrl+P"), None);
    click(&mut app, "shortcut/Ctrl+Space");
    click(&mut app, "remove-shortcut");
    assert_eq!(saved().get("Ctrl+Space"), None);
    cx.simulate_keystrokes(handle.into(), "escape ctrl-space");
    handle
        .update(cx, |view, _, _| assert!(view.form.is_none()))
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-i");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::Commands)))
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "escape ctrl-,");
    cx.dispatcher.advance_clock(Duration::from_millis(180));
    app.update(|window, cx| window.simulate_next_frame(cx));
    click(&mut app, "settings-shortcuts");
    click(&mut app, "add-shortcut/open palette");
    cx.simulate_keystrokes(handle.into(), "ctrl-i");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.form, Some((0, Form::Settings)))
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "escape");
    click(&mut app, "reset-shortcuts");
    assert_ne!(saved(), Keybinds::default());
    click(&mut app, "save-shortcut");
    assert_eq!(saved(), Keybinds::default());
}

#[gpui::test]
fn shortcut_settings_row_hover_click_and_search_focus(cx: &mut TestAppContext) {
    use crate::actions::Action;
    use std::{cell::Cell, rc::Rc};

    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().into(), window, cx)
    });
    let saved = || config::preferences(config.path()).1.unwrap();
    let click = |app: &mut gpui::VisualTestContext, selector: &'static str| {
        let bounds = app
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("Missing {selector}"));
        app.simulate_click(bounds.center(), gpui::Modifiers::default());
    };
    let renders = Rc::new(Cell::new(0usize));
    let renders_ref = renders.clone();
    let _sub = handle
        .update(cx, |_, _, cx| {
            let entity = cx.entity();
            cx.observe(&entity, move |_, _, _| {
                renders_ref.set(renders_ref.get() + 1);
            })
        })
        .unwrap();

    cx.simulate_keystrokes(handle.into(), "ctrl-,");
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.dispatcher.advance_clock(Duration::from_millis(180));
    app.update(|window, cx| window.simulate_next_frame(cx));
    click(&mut app, "settings-shortcuts");

    let row_bounds = app.debug_bounds("shortcut-row/open palette").unwrap();
    let pill_bounds = app.debug_bounds("shortcut/Ctrl+Space").unwrap();
    let left_point = gpui::point(row_bounds.left() + px(24.), row_bounds.center().y);
    assert!(!pill_bounds.contains(&left_point));

    renders.set(0);
    app.simulate_mouse_move(left_point, None, gpui::Modifiers::default());
    assert!(
        renders.get() > 0,
        "hovering left side of shortcut row should trigger repaint"
    );

    renders.set(0);
    app.simulate_mouse_move(
        gpui::point(px(10.), px(10.)),
        None,
        gpui::Modifiers::default(),
    );
    assert!(
        renders.get() > 0,
        "leaving shortcut row should trigger repaint"
    );

    let plugins_row = app.debug_bounds("shortcut-row/plugins").unwrap();
    app.simulate_click(
        gpui::point(plugins_row.left() + px(24.), plugins_row.center().y),
        gpui::Modifiers::default(),
    );
    assert!(app.debug_bounds("save-shortcut").is_some());
    assert!(app.debug_bounds("remove-shortcut").is_none());
    handle
        .update(cx, |view, window, _| assert!(view.focus.is_focused(window)))
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-p enter");
    assert_eq!(saved().get("Ctrl+Shift+P"), Some(&Action::Plugins));

    click(&mut app, "shortcut/Ctrl+Space");
    assert!(
        app.debug_bounds("remove-shortcut").is_some(),
        "pill click should preserve replace/remove mode"
    );

    cx.simulate_keystrokes(handle.into(), "escape");
    handle
        .update(cx, |view, window, cx| {
            assert!(view.form_input.read(cx).focus().is_focused(window));
            let ib = view.form_input.read(cx).bounds(cx).unwrap();
            assert!(ib.size.width > px(100.) && ib.size.height > px(10.));
            window.focus(&view.focus, cx);
            assert!(!view.form_input.read(cx).focus().is_focused(window));
        })
        .unwrap();

    let search = app.debug_bounds("shortcut-search").unwrap();
    app.simulate_click(
        gpui::point(search.left() + px(4.), search.center().y),
        gpui::Modifiers::default(),
    );
    handle
        .update(cx, |view, window, cx| {
            assert!(
                view.form_input.read(cx).focus().is_focused(window),
                "clicking Field leading padding should focus input"
            );
        })
        .unwrap();
}

#[gpui::test]
fn live_shortcuts_keep_the_last_valid_map_and_allow_unbinding_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let draft = Vault::open(dir.path())
        .unwrap()
        .create(Kind::Text, "Draft")
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(Some(dir.path().into()), config.path().into(), window, cx)
    });
    let field = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft, window, cx);
            let input = view.panes[0].writing_input().unwrap().clone();
            input.update(cx, |field, cx| {
                field.set_text("Draft", window, cx);
                field.select(0..5, cx);
            });
            input
        })
        .unwrap();
    let reload = |cx: &mut TestAppContext, source: &str| {
        fs::write(config.path().join("config.toml"), source).unwrap();
        cx.dispatcher.advance_clock(Duration::from_millis(250));
        cx.run_until_parked();
    };
    reload(
        cx,
        "[keybinds]\n'Ctrl+M'='bold'\n'Ctrl+U'='undo'\n'F8'='open palette'\n",
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-b ctrl-m ctrl-z");
    cx.update(|cx| assert_eq!(field.read(cx).text(), "**Draft**"));
    reload(
        cx,
        "[keybinds]\n'Ctrl+M'='unknown action'\n[appearance.layout]\nreduce_motion=true\n",
    );
    handle
        .update(cx, |view, _, _| {
            assert!(view.appearance.layout.reduce_motion);
            assert!(
                view.binding_error
                    .as_deref()
                    .unwrap()
                    .contains("unknown action")
            );
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-u f8");
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(field.read(cx).text(), "Draft");
            assert_eq!(view.form, Some((0, Form::Commands)));
        })
        .unwrap();
    reload(cx, "[keybinds]\n'Ctrl+M'='italic'\n");
    cx.simulate_keystrokes(handle.into(), "escape ctrl-m");
    handle
        .update(cx, |view, _, cx| {
            assert!(view.binding_error.is_none());
            assert_eq!(field.read(cx).text(), "*Draft*");
        })
        .unwrap();
}

#[gpui::test]
fn writing_menu_respects_word_selection_focus_and_command_order(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let draft = Vault::open(dir.path())
        .unwrap()
        .create(Kind::Text, "Draft")
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(Some(dir.path().into()), config.path().into(), window, cx)
    });
    let field = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft, window, cx);
            let field = view.panes[0].writing_input().unwrap().clone();
            field.update(cx, |input, cx| {
                input.set_text("The café opens.\n\nTomorrow.", window, cx)
            });
            field
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.update(|window, cx| window.simulate_next_frame(cx));
    let position = handle
        .update(cx, |view, _, _| {
            view.panes[0]
                .editor()
                .unwrap()
                .visual
                .caret(6)
                .unwrap()
                .center()
        })
        .unwrap();
    let modifiers = gpui::Modifiers::default();
    let select = |app: &mut gpui::VisualTestContext, click_count| {
        app.simulate_event(gpui::MouseDownEvent {
            position,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        app.simulate_event(gpui::MouseUpEvent {
            position,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count,
        });
    };
    select(&mut app, 3);
    cx.update(|cx| assert_eq!(field.read(cx).selection(), 0..16));
    select(&mut app, 2);
    cx.update(|cx| assert_eq!(field.read(cx).selection(), 4..9));
    right_click(&mut app, position);
    assert!(app.debug_bounds("writing-menu").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");
    app.update(|window, cx| {
        assert!(field.read(cx).focus().is_focused(window));
        assert_eq!(field.read(cx).selection(), 4..9);
    });
    right_click(&mut app, position);
    cx.simulate_keystrokes(handle.into(), "down enter");
    cx.update(|cx| assert_eq!(field.read(cx).text(), "The *café* opens.\n\nTomorrow."));
    cx.simulate_keystrokes(handle.into(), "ctrl-space enter");
    cx.update(|cx| assert_eq!(field.read(cx).text(), "The ***café*** opens.\n\nTomorrow."));
    cx.simulate_keystrokes(handle.into(), "ctrl-space");
    cx.simulate_input(handle.into(), "ctrl+b");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.update(|cx| assert_eq!(field.read(cx).text(), "The *café* opens.\n\nTomorrow."));
}

#[gpui::test]
fn link_picker_navigates_multiple_results_and_uses_selected_words(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    vault.create(Kind::Text, "Amber").unwrap();
    let note = vault.create(Kind::Text, "Brook").unwrap();
    let person = vault.create(Kind::Wiki, "Claire").unwrap();
    let alias = vault
        .wikilink_with_label(&draft, &person, Some("the river"))
        .unwrap();
    assert_eq!(
        vault
            .link_with_selection(&draft, &person, " the river ")
            .unwrap(),
        format!(" {alias} ")
    );
    assert!(
        vault
            .link_with_selection(&draft, &note, "two\nlines")
            .is_err()
    );
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(Some(dir.path().into()), config.path().into(), window, cx)
    });
    let field = handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft, window, cx);
            let field = view.panes[0].writing_input().unwrap().clone();
            field.update(cx, |input, cx| {
                input.set_text("To the river today.", window, cx);
                input.select(2..13, cx);
            });
            field
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-k down enter");
    cx.update(|cx| assert_eq!(field.read(cx).text(), "To [the river](Brook%2Emd) today."));
    cx.simulate_keystrokes(handle.into(), "ctrl-z ctrl-k down");
    cx.simulate_input(handle.into(), "clr");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.update(|cx| assert_eq!(field.read(cx).text(), format!("To {alias} today.")));
}

#[gpui::test]
fn writing_preferences_survive_tab_changes_and_palette_routes(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(540.), px(640.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().into(), window, cx)
    });
    cx.simulate_keystrokes(handle.into(), "ctrl-,");
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let advance = |app: &mut gpui::VisualTestContext, cx: &mut TestAppContext| {
        cx.dispatcher.advance_clock(Duration::from_millis(180));
        app.update(|window, cx| window.simulate_next_frame(cx));
    };
    advance(&mut app, cx);
    assert!(app.debug_bounds("writing-sample").is_some());
    assert!(app.debug_bounds("settings-swatch-Background").is_none());
    for name in [
        "settings-auto-pairs",
        "settings-writing-hints",
        "settings-appearance",
    ] {
        let control = app.debug_bounds(name).unwrap();
        app.simulate_click(control.center(), gpui::Modifiers::default());
    }
    let layout = Appearance::load(config.path()).unwrap().layout;
    assert!(!layout.auto_pairs && !layout.writing_hints);
    assert!(app.debug_bounds("settings-swatch-Background").is_some());
    cx.simulate_keystrokes(handle.into(), "escape ctrl-space");
    advance(&mut app, cx);
    let shortcut = app.debug_bounds("command-shortcuts").unwrap();
    app.simulate_click(shortcut.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.settings_tab, settings::Tab::Shortcuts);
            assert!(view.form_input.read(cx).focus().is_focused(window));
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "escape ctrl-space");
    cx.simulate_input(handle.into(), "theme");
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.settings_tab, settings::Tab::Appearance)
        })
        .unwrap();
}

#[gpui::test]
fn narrow_windows_keep_the_active_editor_and_restore_the_split(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let notes = vault.create(Kind::Text, "Notes").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            view.open_link(0, notes.clone(), true, window, cx);
            view.split_fraction = 0.6;
        })
        .unwrap();
    let original = app.debug_bounds("split-divider").unwrap();
    app.simulate_resize(size(px(900.), px(810.)));
    assert_eq!(
        app.debug_bounds("pane-frame-1").unwrap().size.width,
        px(432.)
    );
    app.simulate_resize(size(px(787.), px(810.)));
    assert!(app.debug_bounds("split-divider").is_none());
    assert!(app.debug_bounds("pane-frame-0").is_none());
    assert_eq!(
        app.debug_bounds("pane-frame-1").unwrap().size.width,
        px(763.)
    );
    app.simulate_input("Still writing");
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.active, 1);
            assert!(
                view.panes[1]
                    .writing_input()
                    .unwrap()
                    .read(cx)
                    .text()
                    .contains("Still writing")
            );
            view.toggle_split(window, cx);
            assert!(!view.show_split());
        })
        .unwrap();
    app.simulate_keystrokes("escape");
    let switch = app.debug_bounds("switch-pane").unwrap();
    app.simulate_click(switch.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("pane-frame-0").is_some());
    assert!(app.debug_bounds("pane-frame-1").is_none());
    app.simulate_keystrokes("ctrl-space");
    assert!(app.debug_bounds("command-file/Texts/Notes.md").is_some());
    assert!(
        app.debug_bounds("command-file/Texts/Notes.md/open-beside")
            .is_none()
    );
    app.simulate_keystrokes("escape");
    app.simulate_resize(size(px(1240.), px(810.)));
    assert_eq!(app.debug_bounds("split-divider").unwrap(), original);
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.panes[0].document(), Some(draft.as_path()));
            assert_eq!(view.panes[1].document(), Some(notes.as_path()));
            view.close_pane(1, window, cx);
            view.toggle_split(window, cx);
        })
        .unwrap();
    app.simulate_resize(size(px(787.), px(810.)));
    assert!(app.debug_bounds("split-picker").is_none());
    handle
        .update(cx, |view, window, cx| {
            assert!(!view.split);
            view.toggle_split(window, cx);
            assert!(!view.split);
            view.open_link(0, notes.clone(), true, window, cx);
            assert!(!view.split);
            assert_eq!(view.panes[0].document(), Some(notes.as_path()));
        })
        .unwrap();
}

#[gpui::test]
fn new_vault_uses_a_name_and_a_native_parent_folder_picker(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(800.), px(650.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.show_form(0, Form::NewVault, window, cx);
            let documents = dirs::document_dir()
                .or_else(|| dirs::home_dir().map(|home| home.join("Documents")));
            assert_eq!(view.creation_fields.destination, documents);
        })
        .unwrap();
    app.simulate_input("My novel");
    let browse = app.debug_bounds("vault-location").unwrap().center();
    app.simulate_click(browse, gpui::Modifiers::default());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![parent.path().to_owned()])
    });
    cx.run_until_parked();
    app.simulate_click(browse, gpui::Modifiers::default());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    app.simulate_keystrokes("enter");
    let created = parent.path().join("My novel");
    assert!(created.is_dir());
    handle
        .update(cx, |view, _, _| {
            assert_eq!(
                view.vault.as_ref().unwrap().root,
                created.canonicalize().unwrap()
            );
        })
        .unwrap();
    for invalid in [
        "",
        ".",
        "..",
        "/absolute",
        "sub/dir",
        "../outside",
        "My novel",
    ] {
        assert!(new_vault_folder(Some(parent.path()), invalid).is_err());
    }
    assert!(!parent.path().join("sub").exists());
}

#[gpui::test]
fn image_viewer_zooms_at_pointer_pans_resets_and_closes(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, ScrollDelta, ScrollEvent, point};
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let page = vault.create(Kind::Text, "Picture").unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="1000"><rect width="100%" height="100%" fill="blue"/></svg>"#;
    fs::write(directory.path().join("art.svg"), svg).unwrap();
    vault
        .save(&page, "Before.\n\n![Art](../art.svg)\n\nAfter.".into())
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1040.), px(720.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let modifiers = Modifiers::default();
    let image = app.debug_bounds("image-control").unwrap();
    app.simulate_click(image.center(), modifiers);
    cx.run_until_parked();
    let layer = app.debug_bounds("image-preview").unwrap();
    let fitted = app.debug_bounds("preview-image").unwrap();
    assert_eq!(layer.size, size(px(1040.), px(720.)));
    assert_eq!(layer.center(), fitted.center());
    assert!(fitted.size.width > px(900.) && fitted.size.height < layer.size.height);
    let cursor = fitted.center() + point(px(120.), px(50.));
    app.simulate_event(ScrollEvent {
        position: cursor,
        delta: ScrollDelta::Lines(point(0., 2.)),
        ..Default::default()
    });
    let zoomed = app.debug_bounds("preview-image").unwrap();
    assert!(zoomed.size.width > fitted.size.width);
    let image_x =
        |bounds: gpui::Bounds<gpui::Pixels>| (cursor.x - bounds.left()) / bounds.size.width;
    assert!((image_x(fitted) - image_x(zoomed)).abs() < 0.002);
    let delta = point(px(40.), px(30.));
    app.simulate_mouse_down(cursor, MouseButton::Left, modifiers);
    app.simulate_mouse_move(cursor + delta, MouseButton::Left, modifiers);
    app.simulate_mouse_up(cursor + delta, MouseButton::Left, modifiers);
    assert_eq!(
        app.debug_bounds("preview-image").unwrap().origin,
        zoomed.origin + delta
    );
    app.simulate_keystrokes("0");
    assert_eq!(app.debug_bounds("preview-image").unwrap(), fitted);
    app.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Left,
        position: cursor,
        modifiers,
        click_count: 2,
        first_mouse: false,
    });
    app.simulate_mouse_up(cursor, MouseButton::Left, modifiers);
    assert!(app.debug_bounds("preview-image").unwrap().size.width > fitted.size.width);
    app.simulate_keystrokes("0");
    app.simulate_resize(size(px(787.), px(620.)));
    let small = app.debug_bounds("preview-image").unwrap();
    assert!(small.size.width < fitted.size.width && small.right() <= px(787.));
    app.simulate_click(point(px(10.), px(10.)), modifiers);
    assert!(app.debug_bounds("image-preview").is_none());
    handle
        .update(cx, |view, window, cx| {
            assert!(
                view.panes[0]
                    .writing_input()
                    .unwrap()
                    .read(cx)
                    .focus()
                    .is_focused(window)
            );
        })
        .unwrap();
}

#[gpui::test]
fn library_covers_are_portable_replaceable_and_optional(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let original = files.path().join("Art.svg");
    let bytes = include_bytes!("../../stwdiu_colored.svg");
    fs::write(&original, bytes).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let page = vault.create(Kind::Text, "Draft").unwrap();
    let mut session = Session::default();
    session.visit(vault.root.clone(), Some(page));
    session.vaults[0].set_cover_color(Some(0x668ac3));
    session.save(config.path()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(None, config.path().to_owned(), window, cx)
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let book = format!("vault/{}", vault.root.display()).leak();
    let modifiers = gpui::Modifiers::default();
    let action = |app: &mut gpui::VisualTestContext, selector| {
        let position = app.debug_bounds(book).unwrap().center();
        right_click(app, position);
        let choose = app.debug_bounds(selector).unwrap();
        app.simulate_click(choose.center(), modifiers);
    };
    action(&mut app, "context-menu/choose-cover/Choose cover image");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![original.clone()])
    });
    cx.run_until_parked();
    let image = || read_test_session(config.path()).vaults[0].cover_image();
    let stored = image().unwrap();
    assert_eq!(stored.parent().unwrap(), vault.root.join(".twome"));
    assert_eq!(fs::read(&stored).unwrap(), bytes);
    assert!(app.debug_bounds("custom-vault-cover").is_some());
    action(&mut app, "context-menu/choose-cover/Change cover image");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(image().unwrap(), stored);
    action(&mut app, "context-menu/choose-cover/Change cover image");
    let broken = files.path().join("broken.svg");
    fs::write(&broken, "not an SVG").unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![broken]));
    cx.run_until_parked();
    assert_eq!(image().unwrap(), stored);
    action(&mut app, "context-menu/choose-cover/Change cover image");
    let replacement = files.path().join("Other.svg");
    fs::write(&replacement, include_bytes!("../../stwdiu_albedo.svg")).unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![replacement.clone()]));
    cx.run_until_parked();
    assert_ne!(image().unwrap(), stored);
    assert!(original.is_file());
    fs::remove_file(replacement).unwrap();
    let position = app.debug_bounds(book).unwrap().center();
    app.simulate_click(position, modifiers);
    cx.run_until_parked();
    let resume = app.debug_bounds("resume-document").unwrap();
    let art = app.debug_bounds("vault-cover-bitmap").unwrap();
    assert_eq!(art.top(), resume.top());
    assert_eq!(art.bottom_right(), resume.bottom_right());
    handle
        .update(cx, |view, window, cx| view.close_vault(window, cx))
        .unwrap();
    action(&mut app, "context-menu/remove-cover/Remove cover image");
    assert!(image().is_none());
    assert!(app.debug_bounds("custom-vault-cover").is_none());
    assert_eq!(
        read_test_session(config.path()).vaults[0].cover_color(),
        Some(0x668ac3)
    );
}

#[gpui::test]
fn desktop_outline_drag_shows_live_ghost_preview_and_nests(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let plan = vault.create(Kind::Outline, "Plan").unwrap();
    vault
        .save(&plan, "# Plan\n\n- Opening\n- Middle\n- Finale\n".into())
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, plan.clone(), window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();
    assert!(app.debug_bounds("outline-drop-ghost").is_none());

    // Drag Opening's grip onto Middle with the mouse: live indented ghost renders, then drop nests it.
    let modifiers = gpui::Modifiers::default();
    let grip = app.debug_bounds("outline-drag-grip-0").unwrap().center();
    let middle = app.debug_bounds("outline-row-1").unwrap();
    app.simulate_mouse_down(grip, gpui::MouseButton::Left, modifiers);
    app.simulate_mouse_move(
        gpui::point(grip.x, grip.y + px(12.)),
        Some(gpui::MouseButton::Left),
        modifiers,
    );
    app.run_until_parked();
    app.simulate_mouse_move(middle.center(), Some(gpui::MouseButton::Left), modifiers);
    app.run_until_parked();

    let middle = app.debug_bounds("outline-row-1").unwrap();
    let ghost = app.debug_bounds("outline-drop-ghost").unwrap();
    assert!(
        ghost.left() > middle.left(),
        "expected nested ghost indented past parent: ghost={ghost:?} middle={middle:?}"
    );
    assert!(ghost.top() >= middle.bottom());

    // Releasing on the ghost commits the nested move and clears the ghost.
    app.simulate_mouse_up(ghost.center(), gpui::MouseButton::Left, modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("outline-drop-ghost").is_none());
    let text = handle
        .update(cx, |view, _, _| view.vault.as_ref().unwrap().entries[&plan].text.clone())
        .unwrap();
    assert!(
        text.contains("- Middle\n  - Opening\n"),
        "expected Opening nested inside Middle: {text}"
    );
}

#[gpui::test]
fn spellcheck_uses_wiki_terms_suggests_and_persists_custom_words(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let dicts = config.path().join("dictionaries");
    fs::create_dir_all(&dicts).unwrap();
    fs::write(
        dicts.join("en_US.aff"),
        "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz\n",
    )
    .unwrap();
    fs::write(
        dicts.join("en_US.dic"),
        "6\nhello\nmet\nby\nthe\nand\nshore\n",
    )
    .unwrap();

    let mut vault = Vault::open(directory.path()).unwrap();
    let entry = vault.create(Kind::Wiki, "Lake Orin").unwrap();
    vault.set_metadata(&entry, true, "Kaelen").unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    vault
        .save_editor_text(
            &draft,
            "Orin and Kaelen met Oirn by the helo Sangu shore.".into(),
        )
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
        })
        .unwrap();
    let app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            let checker = view
                .active_spellchecker()
                .expect("spellchecker loaded from test dictionary");
            assert!(checker.is_correct("Orin"));
            assert!(checker.is_correct("Kaelen"));
            assert!(checker.is_correct("hello"));
            assert!(!checker.is_correct("Oirn"));
            assert!(!checker.is_correct("Sangu"));

            let text = view.panes[0].editor().unwrap().input.read(cx).text().to_owned();
            let oirn = text.find("Oirn").unwrap();
            let event = gpui::MouseDownEvent {
                position: gpui::point(px(200.), px(200.)),
                button: gpui::MouseButton::Right,
                ..Default::default()
            };
            view.open_writing_menu(0, &draft, oirn + 1, &event, window, cx);
            let Some(context_menu::OpenMenu {
                content:
                    context_menu::Content::Writing {
                        spell: Some(spell), ..
                    },
                ..
            }) = &view.context_menu
            else {
                panic!("expected spelling menu for misspelled wiki name");
            };
            assert_eq!(spell.word, "Oirn");
            assert_eq!(spell.suggestions.first().map(String::as_str), Some("Orin"));

            // Apply the top suggestion via keyboard Enter.
            let enter = gpui::Keystroke::parse("enter").unwrap();
            assert!(view.writing_menu_key(&enter, window, cx));
            let updated = view.panes[0].editor().unwrap().input.read(cx).text().to_owned();
            assert!(updated.contains("met Orin by"));

            // Add an invented word to the vault dictionary and verify it persists and clears.
            view.add_word_to_vault_dictionary("Sangu", cx);
            assert!(view.active_spellchecker().unwrap().is_correct("Sangu"));
            assert!(crate::spellcheck::vault_dictionary_path(directory.path()).is_file());

            // Toggle spellcheck off and back on via the action.
            view.run_action(0, crate::actions::Action::Spellcheck, window, cx);
            assert!(view.active_spellchecker().is_none());
            view.run_action(0, crate::actions::Action::Spellcheck, window, cx);
            assert!(view.appearance.layout.spellcheck);
        })
        .unwrap();
}

#[gpui::test]
fn find_and_replace_works_across_manuscript_chapters(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Sea Book").unwrap();
    let ch1 = vault
        .create_chapter(
            &book,
            Path::new("Texts"),
            "One",
            "The lantern burned beside a second lantern.",
        )
        .unwrap();
    let ch2 = vault
        .create_chapter(
            &book,
            Path::new("Texts"),
            "Two",
            "At dawn the Lantern went cold.",
        )
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
        })
        .unwrap();
    let app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, crate::actions::Action::Replace, window, cx);
            let bar = view.find_bar.as_ref().expect("find bar open");
            assert!(bar.show_replace);
            let query_input = bar.query_input.clone();
            let replace_input = bar.replace_input.clone();
            query_input.update(cx, |input, cx| input.set_text("lantern", window, cx));
            replace_input.update(cx, |input, cx| input.set_text("beacon", window, cx));

            let matches = view.find_matches(0, cx).unwrap();
            assert_eq!(matches.len(), 3);
            assert_eq!(matches[0].path, ch1);
            assert_eq!(matches[2].path, ch2);

            // Step through matches across chapter boundary.
            view.step_find_match(false, window, cx);
            view.step_find_match(false, window, cx);
            assert_eq!(view.panes[0].selected_editor.as_ref(), Some(&ch2));

            // Replace current match in chapter 2, then replace all remaining in chapter 1.
            view.replace_current_match(window, cx);
            assert_eq!(view.find_matches(0, cx).unwrap().len(), 2);
            view.replace_all_matches(window, cx);
            assert!(view.find_matches(0, cx).unwrap().is_empty());

            assert!(view.panes[0].editors[&ch1]
                .input
                .read(cx)
                .text()
                .contains("The beacon burned beside a second beacon."));
            assert!(view.panes[0].editors[&ch2]
                .input
                .read(cx)
                .text()
                .contains("At dawn the beacon went cold."));

            assert!(view.close_find_bar(window, cx));
            assert!(view.find_bar.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn vault_search_finds_prose_and_jumps_to_match(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let note = vault.create(Kind::Text, "Harbour Note").unwrap();
    vault
        .save_editor_text(&note, "First line.\nThe astrolabe rested on oak.".into())
        .unwrap();
    let other = vault.create(Kind::Text, "Other").unwrap();
    vault
        .save_editor_text(&other, "Nothing to see here.".into())
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, crate::actions::Action::SearchVault, window, cx);
            assert_eq!(view.form, Some((0, Form::VaultSearch)));
            view.form_input
                .update(cx, |input, cx| input.set_text("astrolabe", window, cx));
            let results = view.vault_search_results(cx);
            assert_eq!(results.total_matches, 1);
            assert_eq!(results.hits[0].path, note);
            assert_eq!(results.hits[0].line_number, 2);

            view.open_selected_vault_hit(0, false, window, cx);
            assert!(view.form.is_none());
            assert_eq!(view.panes[0].document(), Some(note.as_path()));
            let editor = view.panes[0].editor().expect("editor opened at match");
            let field = editor.input.read(cx);
            assert_eq!(&field.text()[field.selection()], "astrolabe");
        })
        .unwrap();
}

#[gpui::test]
fn per_vault_spellcheck_language_switches_automatically_between_vaults(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let dicts = config.path().join("dictionaries");
    fs::create_dir_all(&dicts).unwrap();
    fs::write(dicts.join("en_US.aff"), "SET UTF-8\n").unwrap();
    fs::write(dicts.join("en_US.dic"), "2\nquiet\nwrite\n").unwrap();
    fs::write(dicts.join("ro_RO.aff"), "SET UTF-8\n").unwrap();
    fs::write(dicts.join("ro_RO.dic"), "2\nstudiu\ncontur\n").unwrap();

    let ro_vault_dir = tempfile::tempdir().unwrap();
    let en_vault_dir = tempfile::tempdir().unwrap();
    Vault::open(ro_vault_dir.path()).unwrap();
    Vault::open(en_vault_dir.path()).unwrap();
    crate::spellcheck::save_vault_language(ro_vault_dir.path(), Some("ro_RO")).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(ro_vault_dir.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            let checker = view.active_spellchecker().expect("Romanian checker loaded");
            assert_eq!(checker.language, "ro_RO");
            assert!(checker.is_correct("studiu"));
            assert!(!checker.is_correct("quiet"));

            // Switch to English vault (uses default Auto -> en_US).
            assert!(view.open_folder(en_vault_dir.path(), window, cx));
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, _, cx| {
            let checker = view.active_spellchecker().expect("English checker loaded");
            assert_eq!(checker.language, "en_US");
            assert!(checker.is_correct("quiet"));
            assert!(!checker.is_correct("studiu"));

            // Setting an uninstalled downloadable language surfaces the one-click download option.
            view.set_vault_spellcheck_language(Some("fr_FR"), cx);
            assert_eq!(
                view.missing_spellcheck_download().map(|entry| entry.code),
                Some("fr_FR")
            );
        })
        .unwrap();
}

#[gpui::test]
fn multilingual_vault_and_global_spellcheck_accepts_secondary_language_words(
    cx: &mut TestAppContext,
) {
    let config = tempfile::tempdir().unwrap();
    let dicts = config.path().join("dictionaries");
    fs::create_dir_all(&dicts).unwrap();
    fs::write(dicts.join("en_US.aff"), "SET UTF-8\n").unwrap();
    fs::write(dicts.join("en_US.dic"), "3\nquiet\nhunter\nwrite\n").unwrap();
    fs::write(dicts.join("ro_RO.aff"), "SET UTF-8\n").unwrap();
    fs::write(dicts.join("ro_RO.dic"), "3\nstrigoi\nbalaur\nșcoală\n").unwrap();
    fs::write(dicts.join("de_DE.aff"), "SET UTF-8\n").unwrap();
    fs::write(dicts.join("de_DE.dic"), "2\nwanderlust\nwald\n").unwrap();

    let folklore_vault = tempfile::tempdir().unwrap();
    let other_vault = tempfile::tempdir().unwrap();
    Vault::open(folklore_vault.path()).unwrap();
    Vault::open(other_vault.path()).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(folklore_vault.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    // Initially only English is active, so Romanian folklore words are flagged.
    handle
        .update(cx, |view, _, cx| {
            let checker = view.active_spellchecker().expect("English checker loaded");
            assert_eq!(checker.language, "en_US");
            assert_eq!(checker.languages, vec!["en_US"]);
            assert!(checker.is_correct("quiet"));
            assert!(!checker.is_correct("strigoi"));

            // Add Romanian as an additional language for this vault only.
            view.add_vault_spellcheck_language("ro_RO", cx);
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            let checker = view
                .active_spellchecker()
                .expect("Multilingual checker loaded");
            // Primary language remains English (used for EPUB metadata and tie-breaking).
            assert_eq!(checker.language, "en_US");
            assert_eq!(checker.languages, vec!["en_US", "ro_RO"]);
            assert!(checker.is_correct("quiet"));
            assert!(checker.is_correct("strigoi"));
            assert!(checker.is_correct("balaur"));
            assert!(checker.is_correct("școală"));
            assert!(checker.is_correct("şcoală"));
            assert!(checker.is_correct("strigoi-hunter"));
            assert!(!checker.is_correct("wrng"));
            assert!(!checker.is_correct("wanderlust"));

            // Vault config persisted only extra_languages without overriding primary.
            let persisted = crate::spellcheck::load_vault_spell_config(folklore_vault.path());
            assert_eq!(persisted.language, None);
            assert_eq!(persisted.extra_languages, vec!["ro_RO"]);

            // Open Settings -> Writing so we can verify the language chip renders cleanly.
            view.open_settings_tab(settings::Tab::Writing, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    let panel = app
        .debug_bounds("settings-body")
        .expect("settings body rendered");
    let chip = app
        .debug_bounds("vault-extra-lang-ro_RO")
        .expect("Romanian vault extra language chip rendered");
    let add_btn = app
        .debug_bounds("vault-spellcheck-add-language")
        .expect("vault add language button rendered");
    assert!(chip.right() <= panel.right());
    assert!(add_btn.right() <= panel.right());

    // Adding an uninstalled extra language surfaces a download button without clobbering en_US or ro_RO.
    handle
        .update(cx, |view, window, cx| {
            view.add_vault_spellcheck_language("fr_FR", cx);
            let missing: Vec<&str> = view
                .missing_spellcheck_downloads()
                .into_iter()
                .map(|entry| entry.code)
                .collect();
            assert_eq!(missing, vec!["fr_FR"]);
            view.remove_vault_spellcheck_language("fr_FR", cx);

            // Switch to the other vault: Romanian drops off automatically.
            assert!(view.open_folder(other_vault.path(), window, cx));
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, _, cx| {
            let checker = view
                .active_spellchecker()
                .expect("English checker loaded for other vault");
            assert_eq!(checker.languages, vec!["en_US"]);
            assert!(checker.is_correct("quiet"));
            assert!(!checker.is_correct("strigoi"));

            // Adding a global extra language applies across vaults.
            view.add_global_spellcheck_language("de_DE", cx);
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            let checker = view
                .active_spellchecker()
                .expect("English + German checker loaded");
            assert_eq!(checker.languages, vec!["en_US", "de_DE"]);
            assert!(checker.is_correct("wanderlust"));
            assert!(!checker.is_correct("strigoi"));

            // Switching back to the folklore vault layers vault extras on top of global extras.
            assert!(view.open_folder(folklore_vault.path(), window, cx));
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, _, cx| {
            let checker = view
                .active_spellchecker()
                .expect("English + German + Romanian checker loaded");
            assert_eq!(checker.languages, vec!["en_US", "de_DE", "ro_RO"]);
            assert!(checker.is_correct("quiet"));
            assert!(checker.is_correct("wanderlust"));
            assert!(checker.is_correct("strigoi"));

            view.remove_global_spellcheck_language("de_DE", cx);
            view.remove_vault_spellcheck_language("ro_RO", cx);
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, _, _| {
            let checker = view
                .active_spellchecker()
                .expect("English checker restored");
            assert_eq!(checker.languages, vec!["en_US"]);
            assert!(!crate::spellcheck::vault_spellcheck_config_path(folklore_vault.path()).exists());
        })
        .unwrap();
}

#[gpui::test]
fn export_command_opens_print_preview_and_exports_ieee_pdf_epub_and_markdown(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();

    // Install a custom export template in <config_dir>/export-templates/.
    let tmpl_dir = config.path().join("export-templates");
    fs::create_dir_all(&tmpl_dir).unwrap();
    fs::write(
        tmpl_dir.join("custom-brief.toml"),
        "name = \"Custom Brief\"\npage_size = \"a4\"\ncolumns = 1\nfootnotes = \"endnotes\"\n",
    )
    .unwrap();

    let mut vault = Vault::open(directory.path()).unwrap();
    let paper = vault.create(Kind::Text, "Signal Study").unwrap();
    vault
        .save_editor_text(
            &paper,
            "# Signal Study\n\n## Introduction\n\nSee [[Atlas|the reference atlas]] and Shannon[^shannon] alongside Knuth[^knuth]. Repeated citation[^shannon] stays numbered identically.\n\n## Conclusion\n\nStudii și contururi în română.\n\n[^shannon]: C. E. Shannon, *A Mathematical Theory of Communication*, 1948.\n[^knuth]: D. E. Knuth, *The Art of Computer Programming*, 1968.\n"
                .into(),
        )
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, paper.clone(), window, cx);
            assert!(view.action_available(0, &crate::actions::Action::Export));
            assert!(crate::actions::Action::Export.matches_topic("pdf"));
            assert!(crate::actions::Action::Export.matches_topic("ieee"));

            view.run_action(0, crate::actions::Action::Export, window, cx);
            assert_eq!(view.panes[0].page, Page::Export(paper.clone()));
            assert!(view.form.is_none());

            let state = view.panes[0].export.as_mut().expect("export state initialized");
            assert!(state.templates.iter().any(|t| t.id == "novel"));
            assert!(state.templates.iter().any(|t| t.id == "ieee"));
            assert!(state.templates.iter().any(|t| t.id == "local.custom-brief"));

            // Switch to IEEE style and verify Print Preview layout + exports.
            state.template_id = "ieee".into();
            state.cached_key = None;
            let layout = state.ensure_layout(None, cx);
            assert!(!layout.pages.is_empty());

            let all_text: String = layout
                .pages
                .iter()
                .flat_map(|p| p.lines.iter())
                .flat_map(|l| l.runs.iter())
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            assert!(all_text.contains("REFERENCES"));
            assert!(all_text.contains("[1]"));
            assert!(all_text.contains("[2]"));
            assert!(all_text.contains("the reference atlas"));
            assert!(!all_text.contains("[[Atlas"));

            let template = state.effective_template();
            let fonts = crate::export::ResolvedFontFamily::default();
            let pdf = crate::export::export_bytes(
                crate::export::ExportFormat::Pdf,
                &state.document,
                &template,
                &fonts,
                "en_US",
            )
            .unwrap();
            assert!(pdf.starts_with(b"%PDF-1.7"));

            let epub = crate::export::export_bytes(
                crate::export::ExportFormat::Epub,
                &state.document,
                &template,
                &fonts,
                "en_US",
            )
            .unwrap();
            assert!(epub.starts_with(b"PK\x03\x04"));
            assert!(epub.windows(20).any(|w| w == b"application/epub+zip"));

            let md = String::from_utf8(
                crate::export::export_bytes(
                    crate::export::ExportFormat::Markdown,
                    &state.document,
                    &template,
                    &fonts,
                    "en_US",
                )
                .unwrap(),
            )
            .unwrap();
            assert!(md.contains("## References"));
            assert!(md.contains("[1] C. E. Shannon"));
            assert!(md.contains("the reference atlas"));
        })
        .unwrap();

    for (width, height) in [(570., 510.), (920., 360.), (1240., 810.)] {
        app.simulate_resize(size(px(width), px(height)));
        let preview = app.debug_bounds("export-print-preview").unwrap();
        let sheet = app.debug_bounds("export-paper").unwrap();
        let counter = app.debug_bounds("export-page-counter").unwrap();
        assert!(sheet.size.width > px(0.) && sheet.size.height > px(0.));
        assert!(sheet.left() >= preview.left() && sheet.right() <= preview.right());
        assert!(sheet.top() >= preview.top() && sheet.bottom() <= preview.bottom());
        assert!(sheet.bottom() <= counter.top() && counter.bottom() <= px(height));
        assert!((sheet.center().y - preview.center().y).abs() <= px(1.));
        assert!((sheet.center().x - preview.center().x).abs() <= px(1.));
    }

    // Verify clicking a template inside the Export page switches it without closing the page.
    app.run_until_parked();
    let tmpl_bounds = app
        .debug_bounds("export-template-ieee")
        .expect("export template button rendered on page");
    app.simulate_click(tmpl_bounds.center(), gpui::Modifiers::none());
    app.run_until_parked();

    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.panes[0].page, Page::Export(paper.clone()));
            assert_eq!(
                view.panes[0].export.as_ref().map(|s| s.template_id.as_str()),
                Some("ieee")
            );
            // Switching to Markdown hides PDF/EPUB print style templates and font picker.
            view.panes[0].export.as_mut().unwrap().format = crate::export::ExportFormat::Markdown;
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("export-template-ieee").is_none());
    assert!(app.debug_bounds("export-font-trigger").is_none());

    // Installing a plugin while the Export page is open refreshes its export templates immediately.
    let plugin_dir = config.path().join("plugins/live-chapbook");
    fs::create_dir_all(plugin_dir.join("exports")).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        "version = 2\nid = \"local.live-chapbook\"\nname = \"Live Chapbook\"\n\n[[export_templates]]\nid = \"chapbook\"\npath = \"exports/chapbook.toml\"\n",
    )
    .unwrap();
    fs::write(
        plugin_dir.join("exports/chapbook.toml"),
        "name = \"Chapbook\"\npage_size = \"digest\"\n",
    )
    .unwrap();

    handle
        .update(cx, |view, window, cx| {
            view.panes[0].export.as_mut().unwrap().format = crate::export::ExportFormat::Pdf;
            view.reload_plugins(cx);
            assert!(
                view.panes[0]
                    .export
                    .as_ref()
                    .unwrap()
                    .templates
                    .iter()
                    .any(|t| t.id == "plugin.local.live-chapbook.chapbook")
            );
            // Navigating Back returns to the original document.
            view.travel(0, false, window, cx);
            assert_eq!(view.panes[0].page, Page::Document(paper.clone()));
            assert!(view.panes[0].export.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn export_manuscript_uses_live_unsaved_chapter_edits(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Northern Crossing").unwrap();
    let ch1 = vault
        .create_chapter(&book, Path::new("Chapters"), "Chapter One", "Original first line.")
        .unwrap();
    let _ch2 = vault
        .create_chapter(&book, Path::new("Chapters"), "Chapter Two", "Harbour lights glowed.")
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            // Make an unsaved edit directly in Chapter One's live editor buffer.
            if let Some(editor) = view.panes[0].editors.get(&ch1) {
                editor.input.update(cx, |input, cx| {
                    input.set_text("Fresh unsaved opening sentence.", window, cx);
                });
            }
            view.run_action(0, crate::actions::Action::Export, window, cx);
            assert_eq!(view.panes[0].page, Page::Export(book.clone()));
            let state = view.panes[0].export.as_ref().expect("export state");
            assert_eq!(state.template_id, "novel");
            assert_eq!(state.document.sections.len(), 2);

            let compiled = crate::export::markdown::render_compiled_markdown(
                &state.document,
                &state.effective_template(),
            );
            assert!(compiled.contains("Fresh unsaved opening sentence."));
            assert!(compiled.contains("Harbour lights glowed."));
        })
        .unwrap();
}

#[gpui::test]
fn typewriter_mode_and_focus_dimming_toggle_and_dim_inactive_blocks(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let note = vault.create(Kind::Text, "Quiet Draft").unwrap();
    vault
        .save_editor_text(
            &note,
            "# Quiet Draft\n\nFirst paragraph in focus.\n\nSecond paragraph below.\n\nThird paragraph at end.\n"
                .into(),
        )
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, note.clone(), window, cx);
            assert!(!view.appearance.layout.focus_mode);
            assert!(!view.appearance.layout.typewriter_mode);

            // Toggle Focus dimming on and place caret in the first paragraph.
            view.run_action(0, crate::actions::Action::FocusMode, window, cx);
            assert!(view.appearance.layout.focus_mode);
            let editor = view.panes[0].editor().expect("editor open");
            let first = editor
                .input
                .read(cx)
                .text()
                .find("First paragraph")
                .unwrap();
            editor
                .input
                .update(cx, |input, cx| input.select(first..first, cx));
        })
        .unwrap();
    app.run_until_parked();

    // Active paragraph (block 0) is not dimmed; surrounding paragraphs (blocks 1 and 2) are dimmed.
    assert!(app.debug_bounds("focus-dimmed-0").is_none());
    assert!(app.debug_bounds("focus-dimmed-1").is_some());
    assert!(app.debug_bounds("focus-dimmed-2").is_some());

    // Toggle Typewriter scrolling on, verify reveal mode switches to Center and persists, then off.
    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, crate::actions::Action::TypewriterMode, window, cx);
            assert!(view.appearance.layout.typewriter_mode);
            assert!(matches!(
                view.caret_reveal_mode(),
                super::markdown_view::CaretReveal::Center
            ));

            // Disable both and verify persistence & padding reset.
            view.run_action(0, crate::actions::Action::TypewriterMode, window, cx);
            assert!(!view.appearance.layout.typewriter_mode);
            assert_eq!(view.panes[0].writing_padding.get(), (px(0.), px(0.)));

            view.run_action(0, crate::actions::Action::FocusMode, window, cx);
            assert!(!view.appearance.layout.focus_mode);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("focus-dimmed-1").is_none());
}

#[gpui::test]
fn smart_typography_converts_quotes_dashes_and_ellipses_while_preserving_code(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let note = vault.create(Kind::Text, "Typography").unwrap();
    vault
        .save_editor_text(&note, "# Typography\n\n".into())
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, note.clone(), window, cx);
            view.run_action(0, crate::actions::Action::SmartTypography, window, cx);
            assert!(view.appearance.layout.smart_typography);
            let editor = view.panes[0].editor().expect("editor open");
            let end = editor.input.read(cx).text().len();
            editor
                .input
                .update(cx, |input, cx| input.select(end..end, cx));
        })
        .unwrap();
    app.run_until_parked();

    // Curly double quotes (auto-paired + skip-over), apostrophe, em-dash, ellipsis.
    app.simulate_input("\"hello\" don't wait--now and...");
    // Inline code preserves ASCII dashes and quotes.
    app.simulate_input(" `raw--\"code\"`");
    // Empty curly quote pair deletes cleanly on Backspace.
    app.simulate_input(" \"");
    app.simulate_keystrokes("backspace");
    // Horizontal rule at line start stays ASCII.
    app.simulate_keystrokes("enter");
    app.simulate_input("---");
    app.run_until_parked();

    handle
        .update(cx, |view, _, cx| {
            let text = view.panes[0].editor().unwrap().input.read(cx).text();
            assert!(
                text.contains("\u{201c}hello\u{201d} don\u{2019}t wait\u{2014}now and\u{2026}"),
                "unexpected prose: {text:?}"
            );
            assert!(text.contains("`raw--\"code\"`"), "code span altered: {text:?}");
            assert!(text.ends_with("\n---"), "horizontal rule altered: {text:?}");
        })
        .unwrap();
}

#[gpui::test]
fn v2_lua_plugin_supports_commands_views_panels_blocks_hooks_and_settings(cx: &mut TestAppContext) {
    fn copy_tree(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let target = dst.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();

    // Install Story Studio as a vault-local plugin inside .twome/plugins/.
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/story-studio");
    copy_tree(&example, &directory.path().join(".twome/plugins/story-studio"));

    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Harbour Fog").unwrap();
    vault
        .save_editor_text(
            &draft,
            "# Harbour Fog\n\nThe lantern glowed beside the lantern post.\n\n```timeline\nDay 1 | Dawn Arrival | Fog rolls over the jetty | Act I\n```\n"
                .into(),
        )
        .unwrap();

    crate::plugins::PluginRegistry::set_vault_trusted(config.path(), directory.path(), true)
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    // Verify plugin loaded from vault scope and registered its custom block, template, commands, views.
    handle
        .update(cx, |view, window, cx| {
            assert!(view.plugins.errors.is_empty(), "{:?}", view.plugins.errors);
            assert!(view.plugins.plugin("community.story-studio").is_some());
            assert!(view.templates.find_local("community.story-studio.scene-card").is_some());

            // Open draft containing custom ```timeline block and verify it renders.
            view.open_document(0, draft.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(
        app.debug_bounds("plugin-block/timeline").is_some(),
        "custom ```timeline block should render inside document"
    );

    // Open the Prose Inspector side panel beside the document.
    handle
        .update(cx, |view, window, cx| {
            view.run_action(
                0,
                crate::actions::Action::PluginView(
                    "community.story-studio:prose-inspector".into(),
                ),
                window,
                cx,
            );
        })
        .unwrap();
    app.run_until_parked();
    assert!(
        app.debug_bounds("plugin-panel/community.story-studio:prose-inspector")
            .is_some(),
        "plugin side panel should open beside the document"
    );

    // Execute a Lua command that creates a report document in the vault.
    handle
        .update(cx, |view, window, cx| {
            view.run_action(
                0,
                crate::actions::Action::PluginCommand(
                    "community.story-studio:create-summary-note".into(),
                ),
                window,
                cx,
            );
            assert!(
                view.vault
                    .as_ref()
                    .unwrap()
                    .entries
                    .keys()
                    .any(|p| p.starts_with("Reports/")),
                "vault report should be created by Lua command"
            );
        })
        .unwrap();
    app.run_until_parked();

    // Open the full-page Story Dashboard view and verify it renders.
    handle
        .update(cx, |view, window, cx| {
            view.run_action(
                0,
                crate::actions::Action::PluginView("community.story-studio:dashboard".into()),
                window,
                cx,
            );
            assert!(matches!(
                view.panes[0].page,
                Page::PluginView { ref plugin_id, ref view_id }
                    if plugin_id == "community.story-studio" && view_id == "dashboard"
            ));
        })
        .unwrap();
    app.run_until_parked();
    assert!(
        app.debug_bounds("plugin-view/community.story-studio:dashboard")
            .is_some(),
        "full-page plugin view should render"
    );

    // Open Settings -> Plugins and verify plugin card & disable toggle work live.
    handle
        .update(cx, |view, window, cx| {
            view.run_action(0, crate::actions::Action::Plugins, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(
        app.debug_bounds("plugin-card/community.story-studio")
            .is_some(),
        "Settings -> Plugins should show installed plugin card"
    );

    // Disabling the plugin removes its template/views/commands cleanly.
    handle
        .update(cx, |view, _, cx| {
            let root = view.vault.as_ref().unwrap().root.clone();
            view.plugins
                .set_enabled(
                    &view.config_dir,
                    Some(&root),
                    "community.story-studio",
                    false,
                )
                .unwrap();
            view.templates = view.plugins.template_registry();
            assert!(view.templates.find_local("community.story-studio.scene-card").is_none());
            assert_eq!(view.plugins.commands().count(), 0);
            cx.notify();
        })
        .unwrap();
}

#[gpui::test]
fn settings_header_tabs_and_actions_stay_inside_panel_without_overlap(cx: &mut TestAppContext) {
    for width in [1240., 760., 744., 740., 700., 680., 640., 620., 600., 580., 540., 480.] {
        let directory = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let plugin_dir = config.path().join("plugins/wide-plugin");
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::write(
            plugin_dir.join("plugin.toml"),
            "version = 2\nid = \"local.wide-plugin\"\nname = \"A Very Long Plugin Name For Layout Verification\"\ndescription = \"Long description text that should wrap cleanly inside the settings panel without pushing the enable toggle past the card edge.\"\n",
        )
        .unwrap();
        let _vault = Vault::open(directory.path()).unwrap();

        cx.update(contwr::init_for_tests);
        let handle = cx.open_window(size(px(width), px(810.)), |window, cx| {
            Workspace::with_config_dir(
                Some(directory.path().to_owned()),
                config.path().to_owned(),
                window,
                cx,
            )
        });
        let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
        app.run_until_parked();

        handle
            .update(cx, |view, window, cx| {
                view.run_action(0, crate::actions::Action::Plugins, window, cx);
            })
            .unwrap();
        app.run_until_parked();
        app.update(|window, cx| window.simulate_next_frame(cx));

        let panel = app
            .debug_bounds("toolbar-form")
            .expect("settings panel bounds");
        let config_btn = app
            .debug_bounds("settings-config-file")
            .expect("config folder button bounds");
        let close_btn = app
            .debug_bounds("close-popup")
            .expect("close popup button bounds");

        assert!(
            config_btn.right() <= panel.right() && close_btn.right() <= panel.right(),
            "width={width}: right action buttons overflow settings panel: config={config_btn:?}, close={close_btn:?}, panel={panel:?}"
        );
        assert!(
            config_btn.right() <= close_btn.left(),
            "width={width}: config and close buttons overlap: config={config_btn:?}, close={close_btn:?}"
        );

        let mut prev_right = panel.left();
        for selector in [
            "settings-writing",
            "settings-appearance",
            "settings-shortcuts",
            "settings-plugins",
            #[cfg(any(target_os = "linux", target_os = "android"))]
            "settings-updates",
        ] {
            let tab = app
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("missing {selector} at width={width}"));
            assert!(
                tab.left() >= prev_right && tab.right() <= config_btn.left(),
                "width={width}: tab {selector} misaligned or overlaps actions: tab={tab:?}, prev_right={prev_right:?}, config={config_btn:?}, panel={panel:?}"
            );
            prev_right = tab.right();
        }

        let card = app
            .debug_bounds("plugin-card/local.wide-plugin")
            .expect("plugin card bounds");
        let toggle = app
            .debug_bounds("plugin-toggle/local.wide-plugin")
            .expect("plugin toggle bounds");
        assert!(
            card.right() <= panel.right() && toggle.right() <= card.right(),
            "width={width}: plugin card or toggle overflows panel: card={card:?}, toggle={toggle:?}, panel={panel:?}"
        );
    }
}

#[gpui::test]
fn responsive_panels_keep_actions_and_results_in_short_windows(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    for index in 0..28 {
        let path = vault.create(Kind::Text, &format!("Draft {index}")).unwrap();
        vault
            .save_editor_text(&path, "Searchable prose.".into())
            .unwrap();
    }
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(960.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    for (form, panel, control) in [
        (Form::Files, "vault-files-panel", "new-file-here"),
        (Form::Settings, "toolbar-form", "reset-shortcuts"),
        (Form::Commands, "command-panel", "command-shortcuts"),
        (
            Form::VaultSearch,
            "vault-search-panel",
            "vault-search-hit-0",
        ),
    ] {
        handle
            .update(cx, |view, window, cx| {
                view.show_form(0, form, window, cx);
                match form {
                    Form::Files => view.file_browser.folder = "Texts".into(),
                    Form::Settings => view.open_settings_tab(settings::Tab::Shortcuts, window, cx),
                    Form::VaultSearch => view.form_input.update(cx, |input, cx| {
                        input.set_text("Searchable", window, cx);
                    }),
                    _ => {}
                }
                if matches!(form, Form::Files | Form::Settings) {
                    view.form_error = Some("This message wraps across several lines. ".repeat(5));
                }
                cx.notify();
            })
            .unwrap();
        for (width, height) in [(570., 510.), (480., 380.), (960., 810.)] {
            app.simulate_resize(size(px(width), px(height)));
            let bounds = app.debug_bounds(panel).unwrap();
            let action = app.debug_bounds(control).unwrap();
            assert!(
                bounds.top() == px(view::TOOLBAR_HEIGHT)
                    && bounds.bottom() <= px(height)
                    && bounds.left() >= px(0.)
                    && bounds.right() <= px(width),
                "{panel} at {width} x {height}: {bounds:?}"
            );
            assert!(
                bounds.contains(&action.center()),
                "{control}: {action:?} in {bounds:?}"
            );
            let scroll = handle
                .update(cx, |view, _, _| match form {
                    Form::Settings => Some(view.shortcuts.scroll.clone()),
                    Form::Commands => Some(view.search_panel.scroll.clone()),
                    Form::VaultSearch => Some(view.vault_search.scroll.clone()),
                    _ => None,
                })
                .unwrap();
            if let Some(scroll) = scroll {
                let list = scroll.bounds();
                assert!(list.size.height > px(0.) && list.bottom() <= bounds.bottom());
                assert!(scroll.max_offset().y > px(0.), "{form:?} should scroll");
            }
            if form == Form::Files {
                let list = app.debug_bounds("vault-files-list").unwrap();
                assert!(
                    list.size.height >= px(34.) && list.bottom() <= action.top(),
                    "{height}: {list:?} above {action:?} in {bounds:?}"
                );
                assert!(app.debug_bounds("files-parent").unwrap().bottom() <= list.top());
            }
        }
    }
}

#[gpui::test]
fn responsive_find_and_replace_stays_inside_a_split_pane(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Draft").unwrap();
    let notes = vault.create(Kind::Text, "Notes").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft, window, cx);
            view.open_link(0, notes, true, window, cx);
            view.run_action(1, crate::actions::Action::Replace, window, cx);
            view.find_bar
                .as_ref()
                .unwrap()
                .query_input
                .update(cx, |input, cx| {
                    input.set_text("absent", window, cx);
                });
        })
        .unwrap();
    for width in [900., 1300., 960.] {
        app.simulate_resize(size(px(width), px(510.)));
        let pane = app.debug_bounds("pane-frame-1").unwrap();
        let bar = app.debug_bounds("find-bar").unwrap();
        assert!(
            bar.left() >= pane.left() && bar.right() <= pane.right(),
            "find bar {bar:?} crossed the edge of {pane:?}"
        );
        let query = app.debug_bounds("find-query-input").unwrap();
        let count = app.debug_bounds("find-count").unwrap();
        assert!(query.size.width >= px(100.));
        assert!(query.right() <= count.left() || query.bottom() <= count.top());
        for id in ["find-query-input", "find-replace-input", "find-count"] {
            let item = app.debug_bounds(id).unwrap();
            assert!(item.left() >= bar.left() && item.right() <= bar.right());
            assert!(item.top() >= bar.top() && item.bottom() <= bar.bottom());
        }
    }
}

#[gpui::test]
fn contwr_plugin_widgets_theme_dropdown_and_export_paper_size_work_end_to_end(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Chapter One").unwrap();
    vault
        .save_editor_text(&draft, "Opening lines of the story.\n".into())
        .unwrap();

    // Seed an external generated theme (like Noctalia) and a plugin exercising
    // Kanban, Whiteboard, MindMap, countdown, persistent state, and a plugin theme.
    crate::config::initialize(config.path()).unwrap();
    fs::write(
        config.path().join("theme.toml"),
        "# Generated by Noctalia\n[appearance.colors]\nbackground = \"#071936\"\n",
    )
    .unwrap();

    let plugin_dir = config.path().join("plugins/contwr-suite");
    fs::create_dir_all(plugin_dir.join("themes")).unwrap();
    fs::write(
        plugin_dir.join("themes/sepia.toml"),
        "[appearance]\nmode = \"dark\"\n[appearance.colors]\nbackground = \"#1e1a16\"\n",
    )
    .unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        r#"
version = 2
id = "local.contwr-suite"
name = "Contwr Suite"
entry = "main.lua"
permissions = ["vault.read"]

[[views]]
id = "board"
name = "Board"
placement = "page"
handler = "render_board"

[[views]]
id = "canvas"
name = "Canvas"
placement = "page"
handler = "render_canvas"

[[views]]
id = "map"
name = "Mind Map"
placement = "page"
handler = "render_map"

[[views]]
id = "sprint"
name = "Sprint"
placement = "panel"
handler = "render_sprint"

[[themes]]
id = "sepia"
name = "Sepia Study"
path = "themes/sepia.toml"
"#,
    )
    .unwrap();
    fs::write(
        plugin_dir.join("main.lua"),
        r#"
function render_board()
    local cols = stwdiu.state.get("cols") or {
        { id = "todo", title = "Todo", cards = { { id = "c1", title = "Scene 1", badge = "Draft", tone = "accent" } } },
        { id = "done", title = "Done", cards = {} },
    }
    return stwdiu.ui.kanban(cols, { id = "suite-board", on_change = "change_board" })
end

function render_canvas()
    local board = stwdiu.state.get("wb") or {
        shapes = { { key = "n1", name = "Idea", kind = "note", text = "Core beat", x = 20, y = 20, w = 160, h = 120 } },
        links = {},
    }
    return stwdiu.ui.whiteboard(board, { id = "suite-wb", on_change = "save_wb" })
end

function render_map()
    local root = stwdiu.state.get("mm") or {
        key = "root",
        text = "Novel",
        children = { { key = "t1", text = "Act I", children = {} } },
    }
    return stwdiu.ui.mindmap(root, { id = "suite-mm", selected = "root", on_add = "add_topic" })
end

function render_sprint()
    return stwdiu.ui.countdown({ seconds = 1500, duration = 1500, label = "Focus" })
end

function on_action(action, payload)
    if action == "change_board" then
        local info = stwdiu.json.decode(payload)
        stwdiu.state.set("cols", {
            { id = "todo", title = "Todo", cards = {} },
            { id = "done", title = "Done", cards = { { id = info.card, title = "Scene 1", badge = "Done", tone = "success" } } },
        })
    elseif action == "save_wb" then
        stwdiu.state.set("wb", stwdiu.json.decode(payload))
    elseif action == "add_topic" then
        stwdiu.state.set("mm", {
            key = "root",
            text = "Novel",
            children = {
                { key = "t1", text = "Act I", children = {} },
                { key = "t2", text = "Act II", children = {} },
            },
        })
    end
end
"#,
    )
    .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    // 1. Theme manager: legacy starts on Noctalia (theme.toml), plugin theme overrides it cleanly,
    //    and re-selecting external restores Noctalia.
    handle
        .update(cx, |view, _, cx| {
            assert!(view.plugins.errors.is_empty(), "{:?}", view.plugins.errors);
            assert_eq!(view.active_theme_display(), "Noctalia");
            assert_eq!(
                view.appearance.palette_color(crate::config::Preference::Background),
                gpui::rgb(0x071936).into()
            );

            let theme = view.plugins.theme("local.contwr-suite:sepia").unwrap();
            let toml = theme.toml_source.clone();
            let sepia = crate::config::apply_plugin_theme(
                &view.config_dir,
                "local.contwr-suite:sepia",
                &toml,
            )
            .unwrap();
            view.update_theme(Ok(sepia), cx);
            assert_eq!(view.active_theme_display(), "Sepia Study");
            assert_eq!(
                view.appearance.palette_color(crate::config::Preference::Background),
                gpui::rgb(0x1e1a16).into()
            );

            let back = crate::config::select_external_theme(&view.config_dir).unwrap();
            view.update_theme(Ok(back), cx);
            assert_eq!(view.active_theme_display(), "Noctalia");
            assert_eq!(
                view.appearance.palette_color(crate::config::Preference::Background),
                gpui::rgb(0x071936).into()
            );
        })
        .unwrap();

    // 2. Export Paper Size override (A4 / A5 on IEEE Paper).
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            view.run_action(0, crate::actions::Action::Export, window, cx);
            let state = view.panes[0].export.as_mut().unwrap();
            state.template_id = "ieee".into();
            state.page_size_override = Some(crate::export::PageSize::A4);
            state.cached_key = None;
            let layout = state.ensure_layout(None, cx);
            assert!((layout.page_width - 595.28).abs() < 0.1);
            assert!((layout.page_height - 841.89).abs() < 0.1);

            state.page_size_override = Some(crate::export::PageSize::A5);
            state.cached_key = None;
            let layout_a5 = state.ensure_layout(None, cx);
            assert!((layout_a5.page_width - 419.53).abs() < 0.1);
            assert!((layout_a5.page_height - 595.28).abs() < 0.1);
        })
        .unwrap();

    // 3. Kanban Board renders natively and persists moved cards to vault plugin-data across reload.
    handle
        .update(cx, |view, window, cx| {
            view.open_plugin_view(0, "local.contwr-suite:board", false, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-kanban/suite-board").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.dispatch_plugin_action(
                0,
                "local.contwr-suite",
                "change_board",
                Some(r#"{"kind":"move_card","card":"c1","column":"done","index":0}"#.into()),
                window,
                cx,
            );
            view.reload_plugins(cx);
            let plugin = view.plugins.plugin("local.contwr-suite").unwrap();
            let cols = plugin.state.borrow();
            let saved = cols.get("cols").expect("kanban state persisted to disk");
            assert_eq!(saved[1]["cards"][0]["id"], "c1");
        })
        .unwrap();

    // 4. Infinite Whiteboard, Mind Map, and countdown render natively without error.
    handle
        .update(cx, |view, window, cx| {
            view.open_plugin_view(0, "local.contwr-suite:canvas", false, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-whiteboard/suite-wb").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.open_plugin_view(0, "local.contwr-suite:map", false, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-mindmap/suite-mm").is_some());

    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            view.open_plugin_view(0, "local.contwr-suite:sprint", false, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-countdown").is_some());
}

#[gpui::test]
fn kanban_template_native_edit_and_drag(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let docks = vault.create(Kind::Text, "North Docks").unwrap();
    vault.create(Kind::Text, "South Gate").unwrap();
    drop(vault);
    crate::plugins::test_fixtures::install_kanban_fixture(config.path());
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()), config.path().to_owned(), window, cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let path = handle.update(cx, |view, window, cx| {
        view.open_plugin_view(0, "official.kanban:board", false, window, cx);
        let (key, _) = view.templates.find_local("official.kanban.board").unwrap();
        assert_eq!(view.form, Some((0, Form::New(key))));
        view.create_document(0, key, "Plot", window, cx);
        assert!(view.panes[0].editor().is_none());
        view.panes[0].document().unwrap().to_owned()
    }).unwrap();
    app.run_until_parked();
    let file = directory.path().join(&path);
    let modifiers = gpui::Modifiers::default();
    let add = app.debug_bounds("kanban-add/1").unwrap().center();
    app.simulate_click(add, modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_some());
    cx.simulate_input(handle.into(), "Opening");
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    let saved = fs::read_to_string(&file).unwrap();
    assert_eq!(saved.matches("<!-- twome: template").count(), 1);
    assert!(saved.contains("## To do\n- [ ] Opening"), "{saved}");

    let card = app.debug_bounds("kanban-card/4").unwrap().center();
    app.simulate_click(card, modifiers);
    app.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "Changed");
    cx.simulate_keystrokes(handle.into(), "escape");
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_none());
    assert_eq!(fs::read_to_string(&file).unwrap(), saved);

    app.simulate_click(card, modifiers);
    app.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "Chapter one");
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    assert!(fs::read_to_string(&file).unwrap().contains("- [ ] Chapter one"));

    let original = app.debug_bounds("kanban-card/4").unwrap();
    // An off-center grab must not center the preview on the cursor.
    let from = gpui::point(original.right() - px(19.), original.top() + px(12.));
    let to = app.debug_bounds("kanban-add/2").unwrap().center();
    app.simulate_mouse_down(from, gpui::MouseButton::Left, modifiers);
    app.simulate_mouse_move(gpui::point(from.x + px(15.), from.y), Some(gpui::MouseButton::Left), modifiers);
    app.run_until_parked();
    app.simulate_mouse_move(to, Some(gpui::MouseButton::Left), modifiers);
    app.run_until_parked();
    let preview = app.debug_bounds("kanban-preview").unwrap();
    assert_eq!(preview.size, original.size);
    let error = preview.origin - (original.origin + (to - from));
    assert!(error.x.abs() <= px(0.5) && error.y.abs() <= px(0.5));
    assert!(app.debug_bounds("kanban-trash").is_some());
    app.simulate_mouse_up(to, gpui::MouseButton::Left, modifiers);
    app.run_until_parked();
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("## Doing\n- [ ] Chapter one"), "{saved}");
    assert_eq!(saved.matches("Chapter one").count(), 1);
    handle.update(cx, |view, window, cx| {
        view.navigate(0, Page::Home, window, cx);
        view.open_plugin_view(0, "official.kanban:board", false, window, cx);
        assert_eq!(view.panes[0].document(), Some(path.as_path()));
    }).unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-card/6").is_some());
    let toggle = app.debug_bounds("kanban-check/6").unwrap().center();
    app.simulate_click(toggle, modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_none());
    assert!(fs::read_to_string(&file).unwrap().contains("- [x] Chapter one"));

    let title = app.debug_bounds("kanban-title/2").unwrap().center();
    app.simulate_click(title, modifiers);
    app.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "In progress");
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    assert!(fs::read_to_string(&file).unwrap().contains("## In progress\n- [x] Chapter one"));

    // Desktop boards don't have a document editor. Complete into the actual
    // title field, then open the second of two links by its displayed text.
    let card = app.debug_bounds("kanban-card/6").unwrap().center();
    app.simulate_click(card, modifiers);
    app.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "ctrl-a");
    cx.simulate_input(handle.into(), "[[South Gate|A]]  [[North");
    app.run_until_parked();
    assert!(app.debug_bounds("link-completion-option-0").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_some());
    assert!(app.debug_bounds("link-completion").is_none());
    cx.simulate_input(handle.into(), " D");
    app.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_some());
    assert!(app.debug_bounds("link-completion").is_none());
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("[[South Gate|A]]") && saved.contains("North Docks]]"), "{saved}");
    let title = app.debug_bounds("plugin-links/card-title").unwrap();
    let linked = gpui::point(title.left() + px(36.), title.center().y);
    app.simulate_mouse_down(linked, gpui::MouseButton::Left, modifiers);
    let offset = linked + gpui::point(px(12.), px(0.));
    app.simulate_mouse_move(offset, Some(gpui::MouseButton::Left), modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-preview").is_some());
    app.simulate_mouse_up(linked, gpui::MouseButton::Left, modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_none());
    assert!(app.debug_bounds("kanban-card/6").is_some());
    app.simulate_click(linked, modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_none());
    handle.update(cx, |view, _, _| {
        assert_eq!(view.panes[0].document(), Some(docks.as_path()));
    }).unwrap();
}

#[gpui::test]
fn kanban_scroll_isolation_and_escape_cancels_inline_edit(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let plugin_dir = config.path().join("plugins/local-board");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        r#"
version = 2
id = "local.board"
name = "Board"
entry = "main.lua"
permissions = ["editor.write"]

[[templates]]
id = "board"
name = "Board"
starter = "board.md"

[[views]]
id = "board"
name = "Board"
placement = "page"
template = "board"
handler = "render_board"
"#,
    )
    .unwrap();
    fs::write(plugin_dir.join("board.md"), "## Ready\n\n## Doing\n\n## Done\n").unwrap();
    fs::write(
        plugin_dir.join("main.lua"),
        r#"
function render_board()
    local cards = {}
    for i = 1, 30 do
        cards[i] = { id = "c" .. i, title = "Chapter " .. i }
    end
    return stwdiu.ui.kanban({
        { id = "1", title = "Ready", cards = cards },
        { id = "2", title = "Doing", cards = {} },
        { id = "3", title = "Done", cards = {} },
    }, { id = stwdiu.document.path, on_change = "change" })
end
function on_action() end
"#,
    )
    .unwrap();
    let board_path = PathBuf::from("Boards/Long.md");
    vault
        .create_file(
            &board_path,
            "<!-- twome: template local.board.board -->\n# Long\n\n## Ready\n".into(),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(760.), px(520.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_link(0, board_path.clone(), false, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    let board_scroll = handle.update(cx, |view, _, _| view.panes[0].scroll.clone()).unwrap();
    assert!(board_scroll.max_offset().x > px(50.));
    let card_pos = app.debug_bounds("kanban-card/c2").unwrap().center();
    app.simulate_event(gpui::ScrollEvent {
        position: card_pos,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -px(120.))),
        ..Default::default()
    });
    app.run_until_parked();
    assert_eq!(board_scroll.offset().x, px(0.));

    app.simulate_event(gpui::ScrollEvent {
        position: card_pos,
        delta: gpui::ScrollDelta::Pixels(gpui::point(-px(100.), px(0.))),
        ..Default::default()
    });
    app.run_until_parked();
    assert!(board_scroll.offset().x < px(0.));

    let modifiers = gpui::Modifiers::default();
    let card_pos = app.debug_bounds("kanban-card/c5").unwrap().center();
    app.simulate_click(card_pos, modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-editor").is_none());
}

#[gpui::test]
fn whiteboard_excalidraw_controls_draw_connect_edit_erase_undo(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let plugin_dir = config.path().join("plugins/local-wb");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        r#"
version = 2
id = "local.wb"
name = "WB"
entry = "main.lua"
permissions = ["editor.write"]

[[templates]]
id = "wb"
name = "Whiteboard"
starter = "wb.md"

[[views]]
id = "wb"
name = "Whiteboard"
placement = "page"
template = "wb"
handler = "render_wb"
"#,
    )
    .unwrap();
    fs::write(
        plugin_dir.join("wb.md"),
        "```stwdiu-canvas\n{\"shapes\":[],\"links\":[]}\n```\n",
    )
    .unwrap();
    fs::write(
        plugin_dir.join("main.lua"),
        r#"
function render_wb()
    local json = stwdiu.document.text:match("```stwdiu%-canvas\r?\n(.-)\r?\n```")
    return stwdiu.ui.whiteboard(stwdiu.json.decode(json), { id = stwdiu.document.path, on_change = "draw" })
end
function on_action(action, payload)
    if action ~= "draw" then return end
    local before, _, after = stwdiu.document.text:match("^(.-```stwdiu%-canvas\r?\n)(.-)(\r?\n```.*)$")
    stwdiu.editor.set_text(before .. payload .. after)
end
"#,
    )
    .unwrap();
    let wb_path = PathBuf::from("Boards/Sketch.md");
    vault
        .create_file(
            &wb_path,
            "<!-- twome: template local.wb.wb -->\n# Sketch\n\n```stwdiu-canvas\n{\"shapes\":[],\"links\":[]}\n```\n"
                .into(),
        )
        .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_link(0, wb_path.clone(), false, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    let file = directory.path().join(&wb_path);
    let read_board = || -> serde_json::Value {
        let raw = fs::read_to_string(&file).unwrap();
        let start = raw.find("```stwdiu-canvas\n").unwrap() + "```stwdiu-canvas\n".len();
        let end = raw[start..].find("\n```").unwrap() + start;
        serde_json::from_str(&raw[start..end]).unwrap()
    };

    let wb = app.debug_bounds("plugin-whiteboard/Boards/Sketch.md").unwrap();
    let pt = |x: f32, y: f32| gpui::point(wb.origin.x + px(x), wb.origin.y + px(y));
    let modifiers = gpui::Modifiers::default();
    let drag = |app: &mut gpui::VisualTestContext, from: gpui::Point<gpui::Pixels>, to: gpui::Point<gpui::Pixels>| {
        app.simulate_mouse_down(from, gpui::MouseButton::Left, modifiers);
        app.run_until_parked();
        app.simulate_mouse_move(to, Some(gpui::MouseButton::Left), modifiers);
        app.run_until_parked();
        app.simulate_mouse_up(to, gpui::MouseButton::Left, modifiers);
        app.run_until_parked();
    };

    // 1. Pick Rect via tool dock and draw a rectangle; auto-returns to Select.
    let rect_btn = app.debug_bounds("wb-tool/rect").unwrap().center();
    app.simulate_click(rect_btn, modifiers);
    app.run_until_parked();
    drag(&mut app, pt(100., 160.), pt(240., 260.));
    let b = read_board();
    assert_eq!(b["shapes"].as_array().unwrap().len(), 1);
    assert_eq!(b["shapes"][0]["kind"], "rect");

    // 2. Press 'd' shortcut for Diamond and draw a diamond to the right.
    cx.simulate_keystrokes(handle.into(), "d");
    app.run_until_parked();
    drag(&mut app, pt(420., 160.), pt(560., 260.));
    let b = read_board();
    assert_eq!(b["shapes"].as_array().unwrap().len(), 2);
    assert_eq!(b["shapes"][1]["kind"], "diamond");

    // 3. Press 'a' for unified Smart Arrow and drag from Rect to Diamond -> bound Link!
    cx.simulate_keystrokes(handle.into(), "a");
    app.run_until_parked();
    drag(&mut app, pt(170., 210.), pt(490., 210.));
    let b = read_board();
    assert_eq!(b["shapes"].as_array().unwrap().len(), 2);
    assert_eq!(b["links"].as_array().unwrap().len(), 1);

    // 4. Select link (already selected!), toggle Elbow mode, then delete it with Delete key.
    assert!(app.debug_bounds("wb-link-elbow").is_some());
    let elbow_btn = app.debug_bounds("wb-link-elbow").unwrap().center();
    app.simulate_click(elbow_btn, modifiers);
    app.run_until_parked();
    assert_eq!(read_board()["links"][0]["elbow"], true);
    cx.simulate_keystrokes(handle.into(), "delete");
    app.run_until_parked();
    assert_eq!(read_board()["links"].as_array().unwrap().len(), 0);
    assert_eq!(read_board()["shapes"].as_array().unwrap().len(), 2);

    // 5. Smart Arrow on empty canvas draws a freeform Arrow shape.
    cx.simulate_keystrokes(handle.into(), "a");
    app.run_until_parked();
    drag(&mut app, pt(100., 360.), pt(260., 360.));
    let b = read_board();
    assert_eq!(b["shapes"].as_array().unwrap().len(), 3);
    assert_eq!(b["shapes"][2]["kind"], "arrow");

    // 6. Sticky Note ('n') opens multiline inline editor immediately; Enter adds a newline, Escape saves.
    cx.simulate_keystrokes(handle.into(), "n");
    app.run_until_parked();
    app.simulate_click(pt(420., 400.), modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("wb-inline-editor").is_some());
    cx.simulate_input(handle.into(), "Line 1");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Line 2");
    cx.simulate_keystrokes(handle.into(), "escape");
    app.run_until_parked();
    assert!(app.debug_bounds("wb-inline-editor").is_none());
    let b = read_board();
    assert_eq!(b["shapes"].as_array().unwrap().len(), 4);
    assert_eq!(b["shapes"][3]["text"], "Line 1\nLine 2");

    // 7. Color swatch changes selected note's hue; Ctrl+D duplicates; Ctrl+Z / Ctrl+Shift+Z undo & redo.
    let hue_btn = app.debug_bounds("wb-hue/3").unwrap().center();
    app.simulate_click(hue_btn, modifiers);
    app.run_until_parked();
    assert_eq!(read_board()["shapes"][3]["hue"], 3);

    cx.simulate_keystrokes(handle.into(), "ctrl-d");
    app.run_until_parked();
    assert_eq!(read_board()["shapes"].as_array().unwrap().len(), 5);

    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    app.run_until_parked();
    assert_eq!(read_board()["shapes"].as_array().unwrap().len(), 4);

    cx.simulate_keystrokes(handle.into(), "ctrl-shift-z");
    app.run_until_parked();
    assert_eq!(read_board()["shapes"].as_array().unwrap().len(), 5);

    // 8. Eraser ('e') scrubs across the freeform arrow and removes it.
    cx.simulate_keystrokes(handle.into(), "e");
    app.run_until_parked();
    drag(&mut app, pt(140., 340.), pt(180., 380.));
    assert_eq!(read_board()["shapes"].as_array().unwrap().len(), 4);

    // 9. Empty Text ('t') auto-discards on Escape without leaving a blank box.
    cx.simulate_keystrokes(handle.into(), "t");
    app.run_until_parked();
    app.simulate_click(pt(140., 460.), modifiers);
    app.run_until_parked();
    assert!(app.debug_bounds("wb-inline-editor").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");
    app.run_until_parked();
    assert_eq!(read_board()["shapes"].as_array().unwrap().len(), 4);

    // 10. Tool Lock ('q') keeps Rectangle tool active across two draws.
    cx.simulate_keystrokes(handle.into(), "q");
    cx.simulate_keystrokes(handle.into(), "r");
    app.run_until_parked();
    drag(&mut app, pt(80., 500.), pt(160., 560.));
    drag(&mut app, pt(200., 500.), pt(280., 560.));
    assert_eq!(read_board()["shapes"].as_array().unwrap().len(), 6);
}

#[gpui::test]
fn official_canvas_and_sprints_work_in_workspace(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let draft = vault.create(Kind::Text, "Prologue").unwrap();
    vault
        .save(&draft, "# Prologue\n\nOne two three four.".into())
        .unwrap();

    crate::plugins::test_fixtures::install_kanban_fixture(config.path());
    crate::plugins::test_fixtures::install_canvas_fixture(config.path());
    crate::plugins::test_fixtures::install_writing_sprints_fixture(config.path());

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);

    // Create a Mind map via Tools shortcut and add a branch.
    let map_path = handle
        .update(cx, |view, window, cx| {
            view.open_plugin_view(0, "official.canvas:mindmap", false, window, cx);
            let (key, _) = view.templates.find_local("official.canvas.mindmap").unwrap();
            assert_eq!(view.form, Some((0, Form::New(key))));
            view.create_document(0, key, "Characters", window, cx);
            view.panes[0].document().unwrap().to_owned()
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-mindmap/Boards/Characters.md").is_some());
    handle
        .update(cx, |view, window, cx| {
            view.dispatch_plugin_action(0, "official.canvas", "add", Some("root".into()), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    let saved_map = fs::read_to_string(directory.path().join(&map_path)).unwrap();
    assert_eq!(saved_map.matches("<!-- twome: template").count(), 1);
    assert!(saved_map.contains("New idea"), "{saved_map}");

    // Open a plain text draft, dock the Sprints panel, and type without dismissing it.
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, draft.clone(), window, cx);
            view.open_plugin_view(0, "official.writing-sprints:timer", false, window, cx);
            view.dispatch_plugin_action(0, "official.writing-sprints", "start_sprint", None, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-countdown").is_some());
    assert!(app.debug_bounds("plugin-panel/official.writing-sprints:timer").is_some());

    // Typing in the draft keeps the docked Sprints panel visible and counts only draft words.
    handle
        .update(cx, |view, window, cx| {
            view.focus_pane(0, window, cx);
        })
        .unwrap();
    cx.simulate_input(handle.into(), "five six seven ");
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-panel/official.writing-sprints:timer").is_some());
    handle
        .update(cx, |view, window, cx| {
            view.dispatch_plugin_action(0, "official.writing-sprints", "finish_sprint", None, window, cx);
            let plugin = view.plugins.plugin("official.writing-sprints").unwrap();
            let sprints = plugin.state.borrow().get("sprints").cloned().unwrap();
            assert_eq!(sprints[0]["words"], 3, "{sprints}");
        })
        .unwrap();
}

#[gpui::test]
fn whiteboard_undo_history_is_isolated_across_documents_with_static_id(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let plugin_dir = config.path().join("plugins/local-wb-static");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        r#"
version = 2
id = "local.wbstatic"
name = "WB Static"
entry = "main.lua"
permissions = ["editor.write"]

[[templates]]
id = "wb"
name = "Whiteboard"
starter = "wb.md"

[[views]]
id = "wb"
name = "Whiteboard"
placement = "page"
template = "wb"
handler = "render_wb"
"#,
    )
    .unwrap();
    fs::write(
        plugin_dir.join("wb.md"),
        "```stwdiu-canvas\n{\"shapes\":[],\"links\":[]}\n```\n",
    )
    .unwrap();
    // Deliberately omits `id` so both documents share the default `"whiteboard"` ID.
    fs::write(
        plugin_dir.join("main.lua"),
        r#"
function render_wb()
    local json = stwdiu.document.text:match("```stwdiu%-canvas\r?\n(.-)\r?\n```")
    return stwdiu.ui.whiteboard(stwdiu.json.decode(json), { on_change = "draw" })
end
function on_action(action, payload)
    if action ~= "draw" then return end
    local before, _, after = stwdiu.document.text:match("^(.-```stwdiu%-canvas\r?\n)(.-)(\r?\n```.*)$")
    stwdiu.editor.set_text(before .. payload .. after)
end
"#,
    )
    .unwrap();
    let doc_a = PathBuf::from("Boards/A.md");
    let doc_b = PathBuf::from("Boards/B.md");
    let body_b = "<!-- twome: template local.wbstatic.wb -->\n# B\n\n```stwdiu-canvas\n{\"shapes\":[{\"key\":\"b1\",\"name\":\"B1\",\"kind\":\"rect\",\"x\":10,\"y\":10,\"w\":80,\"h\":60,\"hue\":0}],\"links\":[]}\n```\n";
    vault
        .create_file(
            &doc_a,
            "<!-- twome: template local.wbstatic.wb -->\n# A\n\n```stwdiu-canvas\n{\"shapes\":[],\"links\":[]}\n```\n"
                .into(),
        )
        .unwrap();
    vault.create_file(&doc_b, body_b.into()).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, doc_a.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();

    // Draw a rectangle on A so A has an undo entry.
    let rect_tool = app.debug_bounds("wb-tool/rect").unwrap().center();
    app.simulate_click(rect_tool, gpui::Modifiers::default());
    let canvas_bounds = app.debug_bounds("plugin-whiteboard/whiteboard").unwrap();
    let start = gpui::point(canvas_bounds.left() + px(140.), canvas_bounds.top() + px(140.));
    let end = gpui::point(canvas_bounds.left() + px(260.), canvas_bounds.top() + px(220.));
    app.simulate_mouse_move(start, None, gpui::Modifiers::default());
    app.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position: start,
        modifiers: gpui::Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    app.simulate_mouse_move(end, gpui::MouseButton::Left, gpui::Modifiers::default());
    app.simulate_event(gpui::MouseUpEvent {
        button: gpui::MouseButton::Left,
        position: end,
        modifiers: gpui::Modifiers::default(),
        click_count: 1,
    });
    app.run_until_parked();
    assert!(fs::read_to_string(directory.path().join(&doc_a)).unwrap().contains("\"rect\""));

    // Switch to B and press Ctrl+Z — B must NOT receive A's empty snapshot!
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, doc_b.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    app.run_until_parked();
    let after_b = fs::read_to_string(directory.path().join(&doc_b)).unwrap();
    assert!(
        after_b.contains("\"b1\""),
        "Undo on doc B corrupted it with doc A's snapshot: {after_b}"
    );
}

#[gpui::test]
fn tier4_view_cache_countdown_fenced_blocks_and_embedded_kanban_scroll(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let doc = vault.create(Kind::Text, "Blocks").unwrap();
    vault
        .save(
            &doc,
            "# Blocks\n\nIntro paragraph.\n\n```mini-board\none\n```\n\n```mini-board\ntwo\n```\n".into(),
        )
        .unwrap();

    let plugin_dir = config.path().join("plugins/cache-demo");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        r#"
version = 2
id = "local.cache"
name = "Cache Demo"
entry = "main.lua"

[[views]]
id = "counter"
name = "Counter"
placement = "page"
handler = "render_counter"

[[views]]
id = "ticker"
name = "Ticker"
placement = "page"
handler = "render_ticker"

[[blocks]]
language = "mini-board"
handler = "render_block"
"#,
    )
    .unwrap();
    fs::write(
        plugin_dir.join("main.lua"),
        r#"
local calls = 0
function render_counter()
    calls = calls + 1
    return stwdiu.ui.text("Calls: " .. tostring(calls))
end
function render_ticker()
    calls = calls + 1
    return stwdiu.ui.countdown({ seconds = 60, duration = 60, label = "Tick", running = true })
end
function render_block(source)
    local t = stwdiu.text.trim(source)
    return stwdiu.ui.kanban({
        { id = "1", title = "Col " .. t, cards = { { id = "c-" .. t, title = "Card " .. t } } }
    }, { id = "kb", height = 180 })
end
"#,
    )
    .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1100.), px(760.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let app = gpui::VisualTestContext::from_window(handle.into(), cx);

    // 1. Static view caches across repeated evaluations, then invalidates on revision bump.
    handle
        .update(cx, |view, _, cx| {
            let first = view
                .evaluate_plugin_view(0, "local.cache", "counter", cx)
                .unwrap();
            let second = view
                .evaluate_plugin_view(0, "local.cache", "counter", cx)
                .unwrap();
            assert_eq!(first, second);
            assert_eq!(
                first,
                crate::plugins::ui::UiNode::Text {
                    text: "Calls: 1".into(),
                    tone: crate::plugins::ui::UiTone::Neutral,
                    bold: false,
                    italic: false,
                    mono: false,
                }
            );
            view.plugins.bump_revision();
            let third = view
                .evaluate_plugin_view(0, "local.cache", "counter", cx)
                .unwrap();
            assert_eq!(
                third,
                crate::plugins::ui::UiNode::Text {
                    text: "Calls: 2".into(),
                    tone: crate::plugins::ui::UiTone::Neutral,
                    bold: false,
                    italic: false,
                    mono: false,
                }
            );
            // Running countdown stores countdown_sec = Some(now).
            let tick = view
                .evaluate_plugin_view(0, "local.cache", "ticker", cx)
                .unwrap();
            assert!(tick.has_running_countdown());
            assert!(
                view.plugin_view_cache
                    .borrow()
                    .values()
                    .any(|entry| entry.result.as_ref().is_ok_and(|n| n.has_running_countdown()))
            );
        })
        .unwrap();

    // 2. Two fenced blocks of the same language render distinct outputs and dedicated scroll handles.
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, doc.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.plugin_block_cache.borrow().len(), 2);
            assert_eq!(view.plugin_kanban_scrolls.borrow().len(), 2);
        })
        .unwrap();
}

#[gpui::test]
fn tier4_whiteboard_single_undo_and_empty_text_zero_undo(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let plugin_dir = config.path().join("plugins/wb-undo");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        r#"
version = 2
id = "local.wbundo"
name = "WB Undo"
entry = "main.lua"
permissions = ["editor.write"]

[[templates]]
id = "wb"
name = "WB"
starter = "wb.md"

[[views]]
id = "wb"
name = "WB"
placement = "page"
template = "wb"
handler = "render_wb"
"#,
    )
    .unwrap();
    fs::write(
        plugin_dir.join("wb.md"),
        "```stwdiu-canvas\n{\"shapes\":[],\"links\":[]}\n```\n",
    )
    .unwrap();
    fs::write(
        plugin_dir.join("main.lua"),
        r#"
function render_wb()
    local json = stwdiu.document.text:match("```stwdiu%-canvas\r?\n(.-)\r?\n```")
    return stwdiu.ui.whiteboard(stwdiu.json.decode(json), { id = "t4-wb", on_change = "draw" })
end
function on_action(action, payload)
    if action ~= "draw" then return end
    local before, _, after = stwdiu.document.text:match("^(.-```stwdiu%-canvas\r?\n)(.-)(\r?\n```.*)$")
    stwdiu.state.set("writes", (stwdiu.state.get("writes", 0) or 0) + 1)
    stwdiu.editor.set_text(before .. payload .. after)
end
"#,
    )
    .unwrap();
    let doc = vault
        .create(
            Kind::Text,
            "Undo Board",
        )
        .unwrap();
    vault
        .save(
            &doc,
            "<!-- twome: template local.wbundo.wb -->\n# Undo Board\n\n```stwdiu-canvas\n{\"shapes\":[],\"links\":[]}\n```\n"
                .into(),
        )
        .unwrap();
    drop(vault);

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1200.), px(780.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, doc.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    let canvas = app.debug_bounds("plugin-whiteboard/t4-wb").unwrap();
    let modifiers = gpui::Modifiers::default();

    // Empty Text create + Escape => 0 writes, 0 shapes.
    let text_tool = app.debug_bounds("wb-tool/text").unwrap().center();
    app.simulate_click(text_tool, modifiers);
    app.run_until_parked();
    app.simulate_click(
        gpui::point(canvas.left() + px(220.), canvas.top() + px(220.)),
        modifiers,
    );
    app.run_until_parked();
    assert!(app.debug_bounds("wb-inline-editor").is_some());
    cx.simulate_keystrokes(handle.into(), "escape");
    app.run_until_parked();
    let writes_after_discard = handle
        .update(cx, |view, _, _| {
            view.plugins
                .plugin("local.wbundo")
                .unwrap()
                .state
                .borrow()
                .get("writes")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
        })
        .unwrap();
    assert_eq!(writes_after_discard, 0);

    // Sticky Note create + type multiline + Escape => 1 write, 1 undo removes note completely.
    let note_tool = app.debug_bounds("wb-tool/note").unwrap().center();
    app.simulate_click(note_tool, modifiers);
    app.run_until_parked();
    app.simulate_click(
        gpui::point(canvas.left() + px(380.), canvas.top() + px(280.)),
        modifiers,
    );
    app.run_until_parked();
    cx.simulate_input(handle.into(), "Line 1");
    cx.simulate_keystrokes(handle.into(), "enter");
    cx.simulate_input(handle.into(), "Line 2");
    cx.simulate_keystrokes(handle.into(), "escape");
    app.run_until_parked();
    let saved = fs::read_to_string(directory.path().join(&doc)).unwrap();
    assert!(saved.contains("Line 1\\nLine 2"), "{saved}");
    let writes_after_note = handle
        .update(cx, |view, _, _| {
            view.plugins
                .plugin("local.wbundo")
                .unwrap()
                .state
                .borrow()
                .get("writes")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
        })
        .unwrap();
    assert_eq!(writes_after_note, 1);

    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    app.run_until_parked();
    let undone = fs::read_to_string(directory.path().join(&doc)).unwrap();
    assert!(undone.contains("\"shapes\":[]"), "{undone}");
}

#[gpui::test]
fn tier4_desktop_kanban_undo_lifecycle_panel_close_and_standalone_links(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::config::initialize(config.path()).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let target_doc = vault.create(Kind::Text, "North Gate").unwrap();
    let board_doc = vault.create(Kind::Text, "Sprint Board").unwrap();
    vault
        .save(
            &board_doc,
            "<!-- twome: template local.t4.board -->\n# Sprint Board\n\n## Todo\n".into(),
        )
        .unwrap();
    drop(vault);

    let plugin_dir = config.path().join("plugins/t4");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.toml"),
        r#"
version = 2
id = "local.t4"
name = "T4 Suite"
entry = "main.lua"
permissions = ["vault.read", "editor.write"]

[[templates]]
id = "board"
name = "Board"
starter = "board.md"

[[views]]
id = "board"
name = "Board"
placement = "page"
template = "board"
handler = "render_board"

[[views]]
id = "hub"
name = "Hub"
placement = "page"
handler = "render_hub"

[[views]]
id = "side"
name = "Side"
placement = "panel"
handler = "render_side"

[[commands]]
id = "sel_only"
name = "Selection Only"
context = "selection"
handler = "sel_cmd"

[[themes]]
id = "rose"
name = "Rose"
path = "rose.toml"
"#,
    )
    .unwrap();
    fs::write(plugin_dir.join("board.md"), "## Todo\n").unwrap();
    fs::write(
        plugin_dir.join("rose.toml"),
        "[appearance]\nmode = \"dark\"\n[appearance.colors]\naccent_primary = \"#e06c75\"\n",
    )
    .unwrap();
    fs::write(
        plugin_dir.join("main.lua"),
        r#"
function render_board()
    local cards = {}
    local idx = 0
    for line in (stwdiu.document.text .. "\n"):gmatch("([^\n]*)\n") do
        idx = idx + 1
        local text = line:match("^%- %[[ xX]%] (.+)$")
        if text then
            table.insert(cards, { id = tostring(idx), title = text })
        end
    end
    return stwdiu.ui.kanban({ { id = "1", title = "Todo", cards = cards } }, { id = "b", on_change = "change" })
end
function render_hub()
    return stwdiu.ui.link("Open Gate", "Texts/North Gate.md")
end
function render_side()
    return stwdiu.ui.text("Panel ready")
end
function sel_cmd()
    stwdiu.editor.replace_selection("REPLACED")
end
function on_action(action, payload)
    if action ~= "change" then return end
    local data = stwdiu.json.decode(payload)
    if data.kind == "add_card" then
        stwdiu.editor.set_text(stwdiu.document.text .. "- [ ] " .. data.title .. "\n")
    end
end
"#,
    )
    .unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1200.), px(780.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let modifiers = gpui::Modifiers::default();

    // 1. Desktop Kanban Ctrl+Z / Ctrl+Shift+Z undo/redo.
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, board_doc.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    let add = app.debug_bounds("kanban-add/1").unwrap().center();
    app.simulate_click(add, modifiers);
    app.run_until_parked();
    cx.simulate_input(handle.into(), "Draft scene");
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    assert!(
        fs::read_to_string(directory.path().join(&board_doc))
            .unwrap()
            .contains("- [ ] Draft scene")
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-z");
    app.run_until_parked();
    assert!(
        !fs::read_to_string(directory.path().join(&board_doc))
            .unwrap()
            .contains("Draft scene")
    );
    cx.simulate_keystrokes(handle.into(), "ctrl-shift-z");
    app.run_until_parked();
    assert!(
        fs::read_to_string(directory.path().join(&board_doc))
            .unwrap()
            .contains("- [ ] Draft scene")
    );

    // 2. SidePanel::Plugin preserves last_right_panel on close, and CommandContext::Selection blocks empty selection.
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, target_doc.clone(), window, cx);
            view.open_plugin_view(0, "local.t4:side", false, window, cx);
            assert!(
                view.panes[0].panel
                    == Some(documents::SidePanel::Plugin("local.t4".into(), "side".into()))
            );
            view.panes[0].set_panel(None);
            assert!(view.panes[0].panel.is_none());
            assert!(
                view.panes[0].last_right_panel
                    == Some(documents::SidePanel::Plugin("local.t4".into(), "side".into()))
            );
            // Selection command shortcut must not intercept when selection is empty.
            view.keybinds = view.keybinds.edit(
                None,
                Some((
                    "ctrl-shift-q".into(),
                    crate::actions::Action::PluginCommand("local.t4:sel_only".into()),
                )),
            );
            let ks = gpui::Keystroke::parse("ctrl-shift-q").unwrap();
            assert!(!view.intercept_shortcut(&ks, window, cx));
        })
        .unwrap();

    // 3. Standalone Page::PluginView resolves link via plugin_links & disabling reverts active theme and closes views.
    handle
        .update(cx, |view, window, cx| {
            view.open_plugin_view(0, "local.t4:hub", false, window, cx);
            let theme_toml = view.plugins.theme("local.t4:rose").unwrap().toml_source.clone();
            let applied = crate::config::apply_plugin_theme(&view.config_dir, "local.t4:rose", &theme_toml).unwrap();
            view.update_theme(Ok(applied), cx);
            assert_eq!(view.appearance.theme.as_deref(), Some("plugin:local.t4:rose"));
            view.open_plugin_view(0, "local.t4:side", false, window, cx);
            view.panes[0].history.push(Page::PluginView {
                plugin_id: "local.t4".into(),
                view_id: "hub".into(),
            });
            view.plugins
                .set_enabled(&view.config_dir, Some(directory.path()), "local.t4", false)
                .unwrap();
            view.reconcile_plugin_ui(cx);
            assert_eq!(view.panes[0].page, Page::Home);
            assert!(view.panes[0].panel.is_none());
            assert!(view.panes[0].last_right_panel.is_none());
            assert!(view.panes[0].history.iter().all(|p| !matches!(p, Page::PluginView { .. })));
            assert_eq!(view.appearance.theme.as_deref(), Some("dark"));
        })
        .unwrap();
    app.run_until_parked();
    // Standalone page link click check with plugin re-enabled.
    handle
        .update(cx, |view, window, cx| {
            view.plugins
                .set_enabled(&view.config_dir, Some(directory.path()), "local.t4", true)
                .unwrap();
            view.reconcile_plugin_ui(cx);
            view.open_plugin_view(0, "local.t4:hub", false, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(
                view.panes[0].page,
                Page::PluginView {
                    plugin_id: "local.t4".into(),
                    view_id: "hub".into(),
                }
            );
            // Verify standalone PluginLinks.label resolves without an open document.
            let from = view.panes[0].document().map(ToOwned::to_owned).unwrap_or_default();
            view.follow_target(0, &from, "Texts/North Gate.md", false, window, cx);
            assert_eq!(view.panes[0].document(), Some(target_doc.as_path()));
        })
        .unwrap();
}

#[gpui::test]
fn manuscript_click_switches_chapter_to_clicked_offset_even_when_previous_chapter_collapses(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let note = vault.create(Kind::Wiki, "Note").unwrap();
    let ch1 = vault.create(Kind::Text, "One").unwrap();
    let ch2 = vault.create(Kind::Text, "Two").unwrap();
    vault.save(&ch1, "# One\n\n**Bold** opening.".into()).unwrap();
    vault
        .save(
            &ch2,
            "# Two\n\nAlpha beta gamma.\n\nDelta [[Note|link]] omega.".into(),
        )
        .unwrap();
    vault.attach(&book, &ch1).unwrap();
    vault.attach(&book, &ch2).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();

    let modifiers = gpui::Modifiers::default();
    let (ch1_bold, ch2_len, alpha_at, beta_at, blank_at, link_at) = handle
        .update(cx, |view, _, cx| {
            let ch1_text = view.panes[0].editors[&ch1].input.read(cx).text();
            let ch2_text = view.panes[0].editors[&ch2].input.read(cx).text();
            (
                ch1_text.find("Bold").unwrap() + 1,
                ch2_text.len(),
                ch2_text.find("Alpha").unwrap(),
                ch2_text.find("beta").unwrap(),
                ch2_text.find("\n\nDelta").unwrap() + 1,
                ch2_text.find("link]]").unwrap() + 2,
            )
        })
        .unwrap();

    let reset_ch2_end_focus_ch1 = |app: &mut gpui::VisualTestContext| {
        handle
            .update(app, |view, window, cx| {
                view.start_editor(0, ch2.clone(), Some(ch2_len), window, cx);
                view.start_editor(0, ch1.clone(), Some(ch1_bold), window, cx);
            })
            .unwrap();
        app.run_until_parked();
    };

    // Click "Alpha" in Chapter 2 with a frame between MouseDown and MouseUp so blur/collapse happens mid-click.
    reset_ch2_end_focus_ch1(&mut app);
    let alpha_point = handle
        .update(cx, |view, _, _| {
            view.panes[0].editors[&ch2]
                .visual
                .caret(alpha_at)
                .unwrap()
                .center()
        })
        .unwrap();
    app.simulate_mouse_down(alpha_point, gpui::MouseButton::Left, modifiers);
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.simulate_mouse_up(alpha_point, gpui::MouseButton::Left, modifiers);
    app.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            let editor = view.manuscript_editor(0).unwrap();
            assert_eq!(editor.path, ch2);
            let cursor = editor.input.read(cx).cursor();
            assert!(
                cursor >= alpha_at && cursor < beta_at,
                "expected cursor on 'Alpha' ({alpha_at}..{beta_at}), got {cursor} (old end was {ch2_len})"
            );
        })
        .unwrap();

    // Click the blank line between paragraphs in Chapter 2.
    reset_ch2_end_focus_ch1(&mut app);
    let blank_point = handle
        .update(cx, |view, _, _| {
            view.panes[0].editors[&ch2]
                .visual
                .caret(blank_at)
                .unwrap()
                .center()
        })
        .unwrap();
    app.simulate_mouse_down(blank_point, gpui::MouseButton::Left, modifiers);
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.simulate_mouse_up(blank_point, gpui::MouseButton::Left, modifiers);
    app.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            let editor = view.manuscript_editor(0).unwrap();
            assert_eq!(editor.path, ch2);
            assert_eq!(editor.input.read(cx).cursor(), blank_at);
        })
        .unwrap();

    // Click the wikilink in inactive Chapter 2 — should still follow on single click.
    reset_ch2_end_focus_ch1(&mut app);
    let link_point = handle
        .update(cx, |view, _, _| {
            view.panes[0].editors[&ch2]
                .visual
                .caret(link_at)
                .unwrap()
                .center()
        })
        .unwrap();
    app.simulate_mouse_down(link_point, gpui::MouseButton::Left, modifiers);
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.simulate_mouse_up(link_point, gpui::MouseButton::Left, modifiers);
    app.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            assert_eq!(view.panes[0].document(), Some(note.as_path()));
        })
        .unwrap();
}

#[gpui::test]
fn manuscript_arrow_and_page_keys_navigate_continuously_across_chapters(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Book").unwrap();
    let ch1 = vault.create(Kind::Text, "One").unwrap();
    let ch2 = vault.create(Kind::Text, "Two").unwrap();
    let ch3 = vault.create(Kind::Text, "Three").unwrap();
    vault
        .save(
            &ch1,
            "# One\n\nFirst line one.\n\nSecond line one.".into(),
        )
        .unwrap();
    vault.save(&ch2, "# Two\n\n".into()).unwrap();
    vault
        .save(
            &ch3,
            "# Three\n\nFirst line three.\n\nSecond line three.".into(),
        )
        .unwrap();
    vault.attach(&book, &ch1).unwrap();
    vault.attach(&book, &ch2).unwrap();
    vault.attach(&book, &ch3).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
        })
        .unwrap();
    app.run_until_parked();

    let (ch1_start, ch1_len, ch2_start, ch3_start, ch3_len) = handle
        .update(cx, |view, _, cx| {
            let t1 = view.panes[0].editors[&ch1].input.read(cx).text();
            let t2 = view.panes[0].editors[&ch2].input.read(cx).text();
            let t3 = view.panes[0].editors[&ch3].input.read(cx).text();
            (
                t1.find("First").unwrap(),
                t1.len(),
                t2.len(),
                t3.find("First").unwrap(),
                t3.len(),
            )
        })
        .unwrap();

    let state = |app: &mut gpui::VisualTestContext| {
        handle
            .update(app, |view, _, cx| {
                let editor = view.manuscript_editor(0).unwrap();
                (editor.path.clone(), editor.input.read(cx).cursor())
            })
            .unwrap()
    };

    // Start at ch1 body start; Left must not enter hidden "# One\n\n".
    handle
        .update(cx, |view, window, cx| {
            view.start_editor(0, ch1.clone(), Some(ch1_start), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    app.simulate_keystrokes("left");
    app.run_until_parked();
    assert_eq!(state(&mut app), (ch1.clone(), ch1_start));

    // Down walks from ch1 -> ch2 -> ch3.
    let mut visited = vec![state(&mut app).0];
    for _ in 0..12 {
        app.simulate_keystrokes("down");
        app.run_until_parked();
        let current = state(&mut app).0;
        if visited.last() != Some(&current) {
            visited.push(current.clone());
        }
        if current == ch3 {
            break;
        }
    }
    assert_eq!(visited, vec![ch1.clone(), ch2.clone(), ch3.clone()]);

    // Up walks back from ch3 -> ch2 -> ch1.
    let mut back = vec![state(&mut app).0];
    for _ in 0..12 {
        app.simulate_keystrokes("up");
        app.run_until_parked();
        let current = state(&mut app).0;
        if back.last() != Some(&current) {
            back.push(current.clone());
        }
        if current == ch1 {
            break;
        }
    }
    assert_eq!(back, vec![ch3.clone(), ch2.clone(), ch1.clone()]);

    // Right across ch1 -> ch2 -> ch3, then Left back ch3 -> ch2 -> ch1 end.
    handle
        .update(cx, |view, window, cx| {
            view.start_editor(0, ch1.clone(), Some(ch1_len), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    app.simulate_keystrokes("right");
    app.run_until_parked();
    assert_eq!(state(&mut app), (ch2.clone(), ch2_start));
    app.simulate_keystrokes("right");
    app.run_until_parked();
    assert_eq!(state(&mut app), (ch3.clone(), ch3_start));
    app.simulate_keystrokes("left");
    app.run_until_parked();
    assert_eq!(state(&mut app), (ch2.clone(), ch2_start));
    app.simulate_keystrokes("left");
    app.run_until_parked();
    assert_eq!(state(&mut app), (ch1.clone(), ch1_len));

    // Ctrl-End / Ctrl-Home jump across manuscript bounds.
    app.simulate_keystrokes("ctrl-end");
    app.run_until_parked();
    assert_eq!(state(&mut app), (ch3.clone(), ch3_len));
    app.simulate_keystrokes("ctrl-home");
    app.run_until_parked();
    assert_eq!(state(&mut app), (ch1.clone(), ch1_start));

    // PageDown crosses forward into ch3; PageUp returns to ch1.
    app.simulate_keystrokes("pagedown");
    app.run_until_parked();
    assert_ne!(state(&mut app).0, ch1);
    for _ in 0..4 {
        if state(&mut app).0 == ch3 {
            break;
        }
        app.simulate_keystrokes("pagedown");
        app.run_until_parked();
    }
    assert_eq!(state(&mut app).0, ch3);
    app.simulate_keystrokes("pageup");
    app.run_until_parked();
    for _ in 0..4 {
        if state(&mut app).0 == ch1 {
            break;
        }
        app.simulate_keystrokes("pageup");
        app.run_until_parked();
    }
    assert_eq!(state(&mut app).0, ch1);
}

#[gpui::test]
fn manuscript_vertical_arrows_never_get_stuck_on_wrapped_lines_or_drop_caps(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let book = vault.create(Kind::Manuscript, "Draft").unwrap();
    let ch = vault.create(Kind::Text, "Opening").unwrap();
    let p1 = "An opening paragraph with enough words to fill many wrapped lines inside the manuscript editor view. "
        .repeat(6);
    let p2 = "A second wrapped paragraph after the scene break that should also navigate cleanly across every single row. "
        .repeat(4);
    vault
        .save(&ch, format!("# Opening\n\n{p1}\n\n***\n\n{p2}"))
        .unwrap();
    vault.attach(&book, &ch).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, book.clone(), window, cx);
            view.start_editor(0, ch.clone(), None, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("drop-cap-opening").is_some());
    assert!(app.debug_bounds("drop-cap-continuation").is_some());

    let (body_start, p2_start, text_len) = handle
        .update(cx, |view, _, cx| {
            let text = view.panes[0].editors[&ch].input.read(cx).text();
            (
                text.find("An opening").unwrap(),
                text.find("A second").unwrap(),
                text.len(),
            )
        })
        .unwrap();

    let caret_info = |app: &mut gpui::VisualTestContext| {
        handle
            .update(app, |view, _, cx| {
                let editor = &view.panes[0].editors[&ch];
                let cursor = editor.input.read(cx).cursor();
                let bounds = editor.visual.caret(cursor).unwrap();
                (cursor, bounds.center().y, bounds.right())
            })
            .unwrap()
    };

    let row0_end = handle
        .update(cx, |view, _, _| {
            let visual = &view.panes[0].editors[&ch].visual;
            let row0_y = visual.caret(body_start).unwrap().center().y;
            visual.offset(gpui::point(px(2000.), row0_y)).unwrap()
        })
        .unwrap();

    let max_bottom = handle
        .update(cx, |view, _, _| {
            view.panes[0].editors[&ch].visual.vertical_bounds().unwrap().1
        })
        .unwrap();

    let mut final_row_offset = body_start;
    for start in [body_start, body_start + 1, row0_end] {
        handle
            .update(cx, |view, window, cx| {
                view.start_editor(0, ch.clone(), Some(start), window, cx);
            })
            .unwrap();
        app.run_until_parked();
        let (mut prev_cursor, mut prev_y, _) = caret_info(&mut app);
        let mut steps = 0;
        loop {
            app.simulate_keystrokes("down");
            app.run_until_parked();
            let (cursor, y, _) = caret_info(&mut app);
            if cursor == prev_cursor {
                break;
            }
            assert!(
                y > prev_y + px(1.),
                "down stalled or moved wrong way from {prev_cursor} (y={prev_y:?}) to {cursor} (y={y:?}) starting at {start}"
            );
            prev_cursor = cursor;
            prev_y = y;
            steps += 1;
            assert!(steps < 50, "too many down steps starting at {start}");
        }
        assert!(
            steps >= 6,
            "expected multiple wrapped rows, only stepped {steps} times from {start}"
        );
        assert!(
            prev_cursor >= p2_start && prev_cursor <= text_len,
            "expected down to reach second paragraph ({p2_start}..={text_len}), stopped at {prev_cursor}"
        );
        assert!(
            prev_y >= max_bottom - px(40.),
            "expected down to reach bottom row near {max_bottom:?}, stopped at {prev_y:?}"
        );
        final_row_offset = prev_cursor;
    }

    let final_row_col0 = handle
        .update(cx, |view, _, _| {
            let visual = &view.panes[0].editors[&ch].visual;
            let y = visual.caret(final_row_offset).unwrap().center().y;
            visual.offset(gpui::point(px(0.), y)).unwrap()
        })
        .unwrap();
    let final_row_end = handle
        .update(cx, |view, _, _| {
            let visual = &view.panes[0].editors[&ch].visual;
            let y = visual.caret(final_row_offset).unwrap().center().y;
            visual.offset(gpui::point(px(2000.), y)).unwrap()
        })
        .unwrap();
    let row0_y = handle
        .update(cx, |view, _, _| {
            view.panes[0].editors[&ch]
                .visual
                .caret(body_start)
                .unwrap()
                .center()
                .y
        })
        .unwrap();

    for start in [final_row_col0, final_row_end] {
        handle
            .update(cx, |view, window, cx| {
                view.start_editor(0, ch.clone(), Some(start), window, cx);
            })
            .unwrap();
        app.run_until_parked();
        let (mut prev_cursor, mut prev_y, _) = caret_info(&mut app);
        let mut steps = 0;
        loop {
            app.simulate_keystrokes("up");
            app.run_until_parked();
            let (cursor, y, _) = caret_info(&mut app);
            if cursor == prev_cursor {
                break;
            }
            assert!(
                y < prev_y - px(1.),
                "up stalled or moved wrong way from {prev_cursor} (y={prev_y:?}) to {cursor} (y={y:?}) starting at {start}"
            );
            prev_cursor = cursor;
            prev_y = y;
            steps += 1;
            assert!(steps < 50, "too many up steps starting at {start}");
        }
        assert!(
            steps >= 6,
            "expected multiple wrapped rows upward, only stepped {steps} times from {start}"
        );
        assert!(
            prev_y <= row0_y + px(1.),
            "expected up to reach row 0 ({row0_y:?}), stopped at {prev_y:?}"
        );
    }
}

#[gpui::test]
fn vault_module_toggles_persist_gate_collections_and_close_disabled_pages(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let board_path = vault
        .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Art")
        .unwrap();
    let kanban_path = vault
        .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Alpha")
        .unwrap();
    let card_path = vault
        .create_kanban_card(
            &kanban_path,
            "backlog",
            crate::kanban::KanbanCard {
                meta: crate::kanban::KanbanCardMeta {
                    title: "Fix dodge".into(),
                    ..Default::default()
                },
                body: "Add coyote frames.\n".into(),
            },
        )
        .unwrap();
    drop(vault);

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1240.), px(810.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            // Auto-enabled because boards exist on disk.
            assert!(view.module_enabled(crate::vault::VaultModule::Moodboards));
            assert!(view.module_enabled(crate::vault::VaultModule::Kanban));

            // Cards never appear in Texts or draft word totals.
            let vault = view.vault.as_ref().unwrap();
            assert_eq!(vault.entries[&card_path].kind, Kind::Card);
            let catalog = view.catalog(vault, true);
            assert!(catalog.collections.iter().any(|c| c.id == home::CollectionId::Moodboards));
            assert!(catalog.collections.iter().any(|c| c.id == home::CollectionId::Kanbans));
            let texts = catalog
                .collections
                .iter()
                .find(|c| c.id == home::CollectionId::Builtin(Kind::Text))
                .unwrap();
            assert!(!texts.paths.contains(&&card_path));

            // Navigate to Moodboard and Kanban, then disable Moodboards.
            view.navigate(0, Page::Moodboard(board_path.clone()), window, cx);
            assert_eq!(view.panes[0].page, Page::Moodboard(board_path.clone()));
            view.panes[0]
                .history
                .push(Page::Moodboard(board_path.clone()));
            view.set_vault_module(crate::vault::VaultModule::Moodboards, false, window, cx);
            assert_eq!(view.panes[0].page, Page::Home);
            assert!(
                view.panes[0]
                    .history
                    .iter()
                    .all(|p| !matches!(p, Page::Moodboard(_)))
            );
            assert!(!view.module_enabled(crate::vault::VaultModule::Moodboards));
            assert!(directory.path().join(".twome/modules.toml").is_file());
            assert!(!directory.path().join(".twome/plugins.toml").exists());

            // Files on disk stay untouched, and catalog hides Moodboards while keeping Kanban.
            let vault = view.vault.as_ref().unwrap();
            assert!(vault.moodboards.contains_key(&board_path));
            let catalog = view.catalog(vault, true);
            assert!(catalog.collections.iter().all(|c| c.id != home::CollectionId::Moodboards));
            assert!(catalog.collections.iter().any(|c| c.id == home::CollectionId::Kanbans));

            // Disabling Kanban closes open Kanban page too.
            view.navigate(0, Page::Kanban(kanban_path.clone()), window, cx);
            assert_eq!(view.panes[0].page, Page::Kanban(kanban_path.clone()));
            view.set_vault_module(crate::vault::VaultModule::Kanban, false, window, cx);
            assert_eq!(view.panes[0].page, Page::Home);

            // Re-enabling persists and restores visibility.
            view.set_vault_module(crate::vault::VaultModule::Moodboards, true, window, cx);
            assert!(view.module_enabled(crate::vault::VaultModule::Moodboards));
        })
        .unwrap();
}

#[gpui::test]
fn native_kanban_board_list_filters_drawer_and_category_import(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let wiki_root = vault.create_wiki("World", "Game lore").unwrap();
    let enemies = vault
        .create_wiki_category(&wiki_root, "Enemies", "Hostile creatures")
        .unwrap();
    let _frost = vault.create_in(Kind::Wiki, &enemies, "Frost").unwrap();
    let kanban_path = vault
        .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Alpha")
        .unwrap();
    let card_path = vault
        .create_kanban_card(
            &kanban_path,
            "backlog",
            crate::kanban::KanbanCard {
                meta: crate::kanban::KanbanCardMeta {
                    title: "Fix dodge".into(),
                    priority: crate::kanban::CardPriority::High,
                    ..Default::default()
                },
                body: "- [ ] Coyote frames\n".into(),
            },
        )
        .unwrap();
    drop(vault);

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1280.), px(820.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Kanban(kanban_path.clone()), window, cx);
            assert_eq!(view.panes[0].page, Page::Kanban(kanban_path.clone()));
            assert!(view.native_kanban[0].search.is_some());
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("native-kanban-toolbar").is_some());
    let board_bounds = app.debug_bounds("native-kanban-board").unwrap();
    let col_bounds = app.debug_bounds("native-kanban-col/backlog").unwrap();
    // Columns must sit at the top of the board, never vertically centered.
    assert!((col_bounds.top() - board_bounds.top()).abs() < px(32.));
    assert!(app.debug_bounds("native-kanban-card/fix-dodge").is_some());

    // Switch to List view and back to Board view.
    handle
        .update(cx, |view, _, cx| {
            view.native_kanban[0].view_mode = kanban_view::KanbanViewMode::List;
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("native-kanban-list").is_some());

    handle
        .update(cx, |view, _, cx| {
            view.native_kanban[0].view_mode = kanban_view::KanbanViewMode::Board;
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();

    // Open Card Detail Drawer, edit notes, and flush changes to disk.
    handle
        .update(cx, |view, window, cx| {
            view.open_kanban_card_drawer(0, kanban_path.clone(), "fix-dodge".into(), window, cx);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-card-drawer").is_some());
    // Cards with content render through Stwdiu's Markdown renderer by default.
    assert!(app.debug_bounds("kanban-drawer-markdown").is_some());

    handle
        .update(cx, |view, window, cx| {
            let drawer = view.native_kanban[0].drawer.as_mut().unwrap();
            drawer.body_input.update(cx, |input, cx| {
                input.set_text("- [ ] Coyote frames\n- [ ] Buffer jump\n", window, cx);
            });
            drawer.dirty = true;
            assert!(view.flush_kanban_drawer(0, cx));
            view.close_kanban_drawer(0, window, cx);
        })
        .unwrap();
    app.run_until_parked();

    // Import wiki category as checklist card and verify after reopen.
    handle
        .update(cx, |view, _, cx| {
            let vault = view.vault.as_mut().unwrap();
            vault
                .create_kanban_card_from_wiki_category(&kanban_path, "backlog", &enemies)
                .unwrap();
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("native-kanban-card/enemies").is_some());

    let reopened = Vault::open(directory.path()).unwrap();
    let card = crate::kanban::KanbanCard::parse(&reopened.entries[&card_path].text, "fix-dodge")
        .unwrap();
    assert!(card.body.contains("Buffer jump"));
    assert_eq!(card.checklist_progress(), (0, 2));
    assert!(reopened.kanban_cards(&kanban_path).contains_key("enemies"));
}

#[gpui::test]
fn kanban_wiki_category_card_auto_syncs_shows_all_and_collapses(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let wiki_root = vault.create_wiki("Game", "Lore").unwrap();
    let enemies = vault
        .create_wiki_category(&wiki_root, "Enemies", "Hostile creatures")
        .unwrap();
    for i in 1..=6 {
        vault
            .create_in(Kind::Wiki, &enemies, &format!("Enemy {i}"))
            .unwrap();
    }
    let kanban_path = vault
        .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Sprint")
        .unwrap();
    let cat_card_path = vault
        .create_kanban_card_from_wiki_category(&kanban_path, "backlog", &enemies)
        .unwrap();
    // Mark one item checked to verify auto-sync preserves completion state.
    vault
        .toggle_kanban_card_checkbox(&kanban_path, &cat_card_path, 0)
        .unwrap();
    drop(vault);

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1280.), px(900.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Kanban(kanban_path.clone()), window, cx);
        })
        .unwrap();
    app.run_until_parked();

    // All 6 entries (more than the old 5-item cap) must be rendered on the card.
    assert!(app.debug_bounds("kanban-card-chk/enemies/0").is_some());
    assert!(app.debug_bounds("kanban-card-chk/enemies/5").is_some());

    // Create a 7th wiki entry in the same category and verify the Kanban card auto-updates.
    handle
        .update(cx, |view, _, cx| {
            let vault = view.vault.as_mut().unwrap();
            vault.create_in(Kind::Wiki, &enemies, "Enemy 7").unwrap();
            let card = view.vault.as_ref().unwrap().kanban_cards(&kanban_path)["enemies"].clone();
            assert_eq!(card.checklist_progress(), (1, 7));
            assert!(card.body.contains("Enemy 7"));
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-card-chk/enemies/6").is_some());

    // Collapse the checklist on the board card and verify items hide, then expand again.
    let toggle_bounds = app
        .debug_bounds("kanban-card-checklist-toggle/enemies")
        .unwrap();
    app.simulate_click(toggle_bounds.center(), gpui::Modifiers::default());
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-card-chk/enemies/0").is_none());

    app.simulate_click(toggle_bounds.center(), gpui::Modifiers::default());
    app.run_until_parked();
    assert!(app.debug_bounds("kanban-card-chk/enemies/6").is_some());
}

#[gpui::test]
fn native_moodboard_canvas_items_columns_connectors_subboards_and_undo(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let board_path = vault
        .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Game")
        .unwrap();
    drop(vault);

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1280.), px(820.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Moodboard(board_path.clone()), window, cx);
            assert_eq!(view.panes[0].page, Page::Moodboard(board_path.clone()));
            assert_eq!(view.moodboard_panes[0].trail, vec![board_path.clone()]);
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("moodboard-rail").is_some());
    assert!(app.debug_bounds("moodboard-canvas").is_some());
    assert!(app.debug_bounds("moodboard-zoom-pill").is_some());
    assert!(app.debug_bounds("moodboard-breadcrumbs").is_none());

    // Actually click the left-rail Note button to prove rail clicks are never swallowed by the canvas,
    // and verify inline editing opens directly inside the newly created card.
    let add_note_bounds = app.debug_bounds("moodboard-add-note").unwrap();
    app.simulate_click(add_note_bounds.center(), gpui::Modifiers::default());
    app.run_until_parked();
    assert!(
        app.debug_bounds("moodboard-inline-editor").is_some(),
        "clicking Note in left rail must create a note and focus its inline editor"
    );
    // Flush & delete that quick note before checking the structured fixtures below.
    handle
        .update(cx, |view, window, cx| {
            let _ = view.flush_moodboard_edit(0, cx);
            let board = view.vault.as_ref().unwrap().moodboards[&board_path].0.clone();
            assert_eq!(board.items.len(), 1);
            let mut cleared = board.clone();
            cleared.items.clear();
            view.vault.as_mut().unwrap().save_moodboard(&board_path, cleared).unwrap();
            window.focus(&view.focus, cx);
            cx.notify();
        })
        .unwrap();
    app.run_until_parked();

    // Add note, checklist, swatch, column, magnetic connector, and freehand stroke.
    let (note_id, sub_path) = handle
        .update(cx, |view, window, cx| {
            let vault = view.vault.as_mut().unwrap();
            let before = vault.moodboards[&board_path].0.clone();
            let mut next = before.clone();
            let col_id = next.add_column("Visuals", 40.0, 40.0);
            let note_id = next.add_item(crate::moodboard::BoardItem {
                kind: crate::moodboard::BoardItemKind::Note,
                title: Some("Pillar".into()),
                text: Some("Sharp silhouette.".into()),
                w: 220.0,
                h: 120.0,
                ..Default::default()
            });
            next.attach_item_to_column(&note_id, &col_id, None);
            let check_id = next.add_item(crate::moodboard::BoardItem {
                kind: crate::moodboard::BoardItemKind::Checklist,
                title: Some("Tasks".into()),
                x: 380.0,
                y: 80.0,
                w: 220.0,
                h: 130.0,
                ..Default::default()
            });
            next.add_checklist_entry(&check_id, "Gather armor refs".into());
            next.toggle_checklist_entry(&check_id, 0);
            let swatch_id = next.add_item(crate::moodboard::BoardItem {
                kind: crate::moodboard::BoardItemKind::Swatch,
                title: Some("Blood".into()),
                color: Some("#d46a7e".into()),
                x: 380.0,
                y: 260.0,
                w: 140.0,
                h: 140.0,
                ..Default::default()
            });
            next.links.push(crate::moodboard::BoardConnector {
                id: next.next_id("lnk"),
                from: crate::moodboard::ConnectorEndpoint::Attached {
                    item: note_id.clone(),
                    anchor: crate::moodboard::ConnectorAnchor::Right,
                },
                to: crate::moodboard::ConnectorEndpoint::Attached {
                    item: check_id.clone(),
                    anchor: crate::moodboard::ConnectorAnchor::Left,
                },
                label: Some("feeds".into()),
                color: None,
            });
            next.strokes.push(crate::moodboard::FreehandStroke {
                id: next.next_id("str"),
                color: "#d46a7e".into(),
                width: 3.0,
                points: vec![(10.0, 300.0), (120.0, 320.0)],
            });
            view.moodboard_panes[0]
                .history
                .borrow_mut()
                .push(before, &next);
            vault.save_moodboard(&board_path, next).unwrap();

            // Verify undo/redo restores cleanly.
            view.moodboard_undo(0, window, cx);
            view.moodboard_redo(0, window, cx);
            let (sub_path, _) = view
                .vault
                .as_mut()
                .unwrap()
                .create_sub_moodboard(&board_path, "Biomes", 40.0, 360.0)
                .unwrap();
            let _ = swatch_id;
            (note_id, sub_path)
        })
        .unwrap();
    app.run_until_parked();
    let note_selector: &'static str =
        Box::leak(format!("moodboard-item/{note_id}").into_boxed_str());
    assert!(app.debug_bounds(note_selector).is_some());

    // Promote inline note to Markdown document, then drill into sub-board and check breadcrumbs.
    let doc_path = handle
        .update(cx, |view, window, cx| {
            let doc = view
                .vault
                .as_mut()
                .unwrap()
                .promote_moodboard_note_to_doc(&board_path, &note_id)
                .unwrap();
            view.open_sub_moodboard(0, &board_path, sub_path.clone(), window, cx);
            assert_eq!(view.panes[0].page, Page::Moodboard(sub_path.clone()));
            assert_eq!(
                view.moodboard_panes[0].trail,
                vec![board_path.clone(), sub_path.clone()]
            );
            doc
        })
        .unwrap();
    app.run_until_parked();
    assert!(app.debug_bounds("moodboard-breadcrumbs").is_some());

    let reopened = Vault::open(directory.path()).unwrap();
    assert!(reopened.entries.contains_key(&doc_path));
    assert!(reopened.moodboards.contains_key(&sub_path));
    let root = &reopened.moodboards[&board_path].0;
    assert_eq!(root.columns.len(), 1);
    assert_eq!(root.links.len(), 1);
    assert_eq!(root.strokes.len(), 1);
}

#[gpui::test]
fn native_moodboard_drag_resize_columns_and_zoomed_doc_cards(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let doc_path = PathBuf::from("At a Glance.md");
    std::fs::write(
        directory.path().join(&doc_path),
        "# At a Glance\n\n- Region: Frost\n- Climate: Cold\n\nSome prose body.\n",
    )
    .unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let board_path = vault
        .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Mood")
        .unwrap();
    let (col_id, child_id, doc_item_id) = {
        let mut board = vault.moodboards[&board_path].0.clone();
        let col_id = board.add_column("Characters", 100.0, 60.0);
        let child_id = board.add_item(crate::moodboard::BoardItem {
            kind: crate::moodboard::BoardItemKind::Note,
            title: Some("Hero".into()),
            text: Some("Lead character".into()),
            w: 272.0,
            h: 110.0,
            ..Default::default()
        });
        board.attach_item_to_column(&child_id, &col_id, None);
        let rel = crate::vault::portable_path(&crate::vault::relative_path(&board_path, &doc_path))
            .into_owned();
        let doc_item_id = board.add_item(crate::moodboard::BoardItem {
            kind: crate::moodboard::BoardItemKind::Doc,
            title: Some("At a Glance".into()),
            path: Some(rel),
            x: 620.0,
            y: 80.0,
            w: 260.0,
            h: 220.0,
            ..Default::default()
        });
        vault.save_moodboard(&board_path, board).unwrap();
        (col_id, child_id, doc_item_id)
    };
    drop(vault);

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1280.), px(820.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Moodboard(board_path.clone()), window, cx);
        })
        .unwrap();
    app.run_until_parked();

    let modifiers = gpui::Modifiers::default();
    let drag = |app: &mut gpui::VisualTestContext, from: gpui::Point<gpui::Pixels>, to: gpui::Point<gpui::Pixels>| {
        app.simulate_mouse_move(from, None, modifiers);
        app.simulate_event(gpui::MouseDownEvent {
            position: from,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count: 1,
            first_mouse: false,
        });
        app.run_until_parked();
        app.simulate_mouse_move(to, gpui::MouseButton::Left, modifiers);
        app.run_until_parked();
        app.simulate_event(gpui::MouseUpEvent {
            position: to,
            modifiers,
            button: gpui::MouseButton::Left,
            click_count: 1,
        });
        app.run_until_parked();
    };

    // 1. Drag column by its header and verify both column and child card move together.
    let col_sel: &'static str = Box::leak(format!("moodboard-col/{col_id}").into_boxed_str());
    let col_bounds = app.debug_bounds(col_sel).unwrap();
    let header_pt = gpui::point(col_bounds.center().x, col_bounds.top() + px(16.));
    drag(&mut app, header_pt, gpui::point(header_pt.x + px(90.), header_pt.y + px(40.)));
    let (col_x, col_y, child_x) = handle
        .update(cx, |view, _, _| {
            let b = &view.vault.as_ref().unwrap().moodboards[&board_path].0;
            let c = b.columns.iter().find(|c| c.id == col_id).unwrap();
            let it = b.items.iter().find(|i| i.id == child_id).unwrap();
            (c.x, c.y, it.x)
        })
        .unwrap();
    assert!(col_x > 160.0 && col_y > 85.0, "column should move on header drag: ({col_x}, {col_y})");
    assert!((child_x - (col_x + crate::moodboard::COLUMN_PAD)).abs() < 1.0);

    // 2. Resize column from its right-edge handle and verify width & child card reflow.
    let resize_sel: &'static str =
        Box::leak(format!("moodboard-col-resize/{col_id}").into_boxed_str());
    let resize_bounds = app.debug_bounds(resize_sel).unwrap();
    let resize_start = resize_bounds.center();
    drag(&mut app, resize_start, gpui::point(resize_start.x + px(80.), resize_start.y));
    let (new_col_w, new_child_w) = handle
        .update(cx, |view, _, _| {
            let b = &view.vault.as_ref().unwrap().moodboards[&board_path].0;
            let c = b.columns.iter().find(|c| c.id == col_id).unwrap();
            let it = b.items.iter().find(|i| i.id == child_id).unwrap();
            (c.width, it.w)
        })
        .unwrap();
    assert!(new_col_w > 350.0, "column width should grow on resize: {new_col_w}");
    assert!((new_child_w - (new_col_w - crate::moodboard::COLUMN_PAD * 2.0)).abs() < 1.0);

    // 3. Zoom out multiple times, then drag the Doc card by its Markdown body (center).
    let zoom_out = app.debug_bounds("moodboard-zoom-out").unwrap().center();
    for _ in 0..3 {
        app.simulate_click(zoom_out, modifiers);
        app.run_until_parked();
    }
    let doc_sel: &'static str = Box::leak(format!("moodboard-item/{doc_item_id}").into_boxed_str());
    let doc_bounds = app.debug_bounds(doc_sel).unwrap();
    let before_doc_pos = handle
        .update(cx, |view, _, _| {
            let b = &view.vault.as_ref().unwrap().moodboards[&board_path].0;
            let it = b.items.iter().find(|i| i.id == doc_item_id).unwrap();
            (it.x, it.y)
        })
        .unwrap();
    let doc_body_center = doc_bounds.center();
    drag(
        &mut app,
        doc_body_center,
        gpui::point(doc_body_center.x + px(70.), doc_body_center.y + px(50.)),
    );
    let after_doc_pos = handle
        .update(cx, |view, _, _| {
            let b = &view.vault.as_ref().unwrap().moodboards[&board_path].0;
            let it = b.items.iter().find(|i| i.id == doc_item_id).unwrap();
            (it.x, it.y)
        })
        .unwrap();
    assert!(
        after_doc_pos.0 > before_doc_pos.0 + 50.0 && after_doc_pos.1 > before_doc_pos.1 + 35.0,
        "zoomed Doc card must drag cleanly by its Markdown body: before={before_doc_pos:?}, after={after_doc_pos:?}"
    );

    // 4. Switch tools explicitly: Arrow -> Draw -> draw a stroke -> Pointer -> select, move, delete stroke.
    let connect_btn = app.debug_bounds("moodboard-tool-connect").unwrap().center();
    let draw_btn = app.debug_bounds("moodboard-tool-draw").unwrap().center();
    let pointer_btn = app.debug_bounds("moodboard-tool-pointer").unwrap().center();

    app.simulate_click(connect_btn, modifiers);
    app.run_until_parked();
    app.simulate_click(pointer_btn, modifiers);
    app.run_until_parked();

    // Draw a freehand stroke in open canvas space.
    app.simulate_click(draw_btn, modifiers);
    app.run_until_parked();
    let canvas_bounds = app.debug_bounds("moodboard-canvas").unwrap();
    let p1 = gpui::point(canvas_bounds.left() + px(220.), canvas_bounds.top() + px(540.));
    let p2 = gpui::point(canvas_bounds.left() + px(340.), canvas_bounds.top() + px(540.));
    drag(&mut app, p1, p2);
    let initial_stroke_pt = handle
        .update(cx, |view, _, _| {
            let b = &view.vault.as_ref().unwrap().moodboards[&board_path].0;
            assert_eq!(b.strokes.len(), 1, "drawing must create a stroke");
            b.strokes[0].points[0]
        })
        .unwrap();

    // Return to Pointer mode, click to select the stroke, drag to move it, then delete it.
    app.simulate_click(pointer_btn, modifiers);
    app.run_until_parked();
    let stroke_mid = gpui::point(canvas_bounds.left() + px(280.), canvas_bounds.top() + px(540.));
    app.simulate_click(stroke_mid, modifiers);
    app.run_until_parked();
    assert!(
        app.debug_bounds("moodboard-selected-stroke").is_some(),
        "clicking a drawn stroke in Pointer mode must select it"
    );
    assert!(app.debug_bounds("moodboard-stroke-delete").is_some());

    let sel_box_center = app.debug_bounds("moodboard-selected-stroke").unwrap().center();
    drag(
        &mut app,
        sel_box_center,
        gpui::point(sel_box_center.x + px(60.), sel_box_center.y - px(40.)),
    );
    let moved_stroke_pt = handle
        .update(cx, |view, _, _| {
            view.vault.as_ref().unwrap().moodboards[&board_path].0.strokes[0].points[0]
        })
        .unwrap();
    assert!(
        moved_stroke_pt.0 > initial_stroke_pt.0 + 40.0
            && moved_stroke_pt.1 < initial_stroke_pt.1 - 25.0,
        "dragging selected stroke must move its points: before={initial_stroke_pt:?}, after={moved_stroke_pt:?}"
    );

    let del_btn = app.debug_bounds("moodboard-stroke-delete").unwrap().center();
    app.simulate_click(del_btn, modifiers);
    app.run_until_parked();
    let remaining_strokes = handle
        .update(cx, |view, _, _| {
            view.vault.as_ref().unwrap().moodboards[&board_path].0.strokes.len()
        })
        .unwrap();
    assert_eq!(remaining_strokes, 0, "clicking stroke delete must remove the stroke");
}

#[test]
fn kanban_checkbox_preserves_card_kind_and_excludes_draft_words() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let board = vault.create_kanban(Path::new("Kanban"), "Alpha").unwrap();
    let path = vault
        .create_kanban_card(
            &board,
            "backlog",
            crate::kanban::KanbanCard::parse("- [ ] Ship it", "ship").unwrap(),
        )
        .unwrap();
    assert_eq!(vault.entries[&path].kind, Kind::Card);
    vault.toggle_kanban_card_checkbox(&board, &path, 0).unwrap();
    let entry = &vault.entries[&path];
    assert_eq!(entry.draft_words, 0);
    assert_eq!(entry.kind, Kind::Card);
}

#[gpui::test]
fn kanban_sheet_saves_text_after_cover_changes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let board = vault.create_kanban(Path::new("Kanban"), "Alpha").unwrap();
    let path = vault
        .create_kanban_card(
            &board,
            "backlog",
            crate::kanban::KanbanCard::parse("", "ship").unwrap(),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(size(px(1280.), px(820.)), |window, cx| {
        Workspace::with_config_dir(
            Some(dir.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            view.navigate(0, Page::Kanban(board.clone()), window, cx);
            view.open_kanban_card_drawer(0, board.clone(), "ship".into(), window, cx);
            view.vault
                .as_mut()
                .unwrap()
                .set_kanban_card_cover(
                    &board,
                    &path,
                    Some("card-cover"),
                    "svg",
                    include_bytes!("../../stwdiu_colored.svg"),
                )
                .unwrap();
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            let d = view.native_kanban[0].drawer.as_mut().unwrap();
            d.body_input
                .update(cx, |i, cx| i.set_text("important draft", window, cx));
            d.dirty = true;
            view.close_kanban_drawer(0, window, cx);
            assert!(view.native_kanban[0].drawer.is_none());
        })
        .unwrap();
    assert!(
        Vault::open(dir.path()).unwrap().entries[&path]
            .text
            .contains("important draft")
    );
}

#[test]
fn wiki_checklist_sync_preserves_annotations() {
    let path = Path::new("Kanban/Test/cards/enemies.md");
    let category = Path::new("Wikis/Game/Enemies");
    let entries = vec![(category.join("Slime.md"), String::from("Slime"))];
    let mut card = crate::kanban::build_category_checklist_card(
        path,
        "enemies",
        "Enemies",
        Some(category),
        &entries,
        "backlog",
    );
    card.body = format!("{} tune damage to 15\n", card.body.trim_end());
    card.sync_wiki_category_entries(path, category, &entries);
    assert!(
        card.body.contains("tune damage to 15"),
        "after sync: {:?}",
        card.body
    );
}
