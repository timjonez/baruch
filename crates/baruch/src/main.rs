//! Cross-platform KJV Bible reader and study library built with Rune.

mod config;
mod docs;
mod history;
mod icons;
mod layout;
mod nav;
mod occurrences;
mod rich_text;
mod shortcuts;
mod state;
mod theme;
mod tsk_parse;
mod updater;
mod user_db;
mod views;
mod workspace;

use nav::{Ref, VerseRange};
use rune::{App, AppSpec, Key, KeyEvent, TextEdit, Tx};
use state::{AppState, Overlay};
use workspace::TabKind;

fn on_key_capture(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Shift+Enter in Go To opens the parsed reference beside
    if ev.key == Key::Enter && ev.mods.shift {
        if let Overlay::GotoDialog { input } = &s.overlay {
            let q = input.text.trim().to_string();
            if let Some(r) = nav::parse_ref(&q, &s.books, s.active_ref()) {
                s.open_beside(TabKind::Passage { at: r });
                return true;
            }
        }
    }

    // Escape dismisses any open overlay first, or closes a split Search pane
    if ev.key == Key::Escape {
        if !matches!(s.overlay, Overlay::None) {
            s.close_overlay();
            return true;
        }
        if matches!(
            s.current_tab().guest.as_deref().map(|g| &g.kind),
            Some(TabKind::Search)
        ) {
            s.close_guest();
            return true;
        }
    }

    // Primary-modifier (Ctrl on Linux/Windows, Cmd on macOS) shortcuts
    if ev.is_command('l') {
        let mut input = TextEdit::new("");
        input.focused = true;
        s.overlay = Overlay::GotoDialog { input };
        return true;
    }
    if ev.is_command('f') {
        s.open_search_with_query("", true);
        return true;
    }
    if ev.is_command('t') {
        s.new_tab(TabKind::Blank);
        return true;
    }
    if ev.is_command('w') {
        let idx = s.active_tab;
        s.close_tab(idx);
        return true;
    }
    if ev.is_command('d') {
        let at = s.active_ref();
        s.toggle_bookmark(at);
        return true;
    }
    if ev.is_command('n') && ev.mods.shift {
        let at = s.active_ref();
        s.open_note_for(at);
        return true;
    }
    if ev.is_command('=') || ev.is_command('+') {
        s.change_font_size(true);
        return true;
    }
    if ev.is_command('-') {
        s.change_font_size(false);
        return true;
    }
    if ev.is_command('?') || (ev.is_command('/') && ev.mods.shift) {
        s.overlay = if matches!(s.overlay, Overlay::ShortcutsDialog) {
            Overlay::None
        } else {
            Overlay::ShortcutsDialog
        };
        return true;
    }

    // Copy current verse with citation when no text selection and no input is focused
    if ev.is_command('c') && !tx.text_focused() && tx.text_selection().is_none() {
        let at = s.active_ref();
        if let Some(txt) = s.copy_verse_citation(at) {
            tx.copy(txt);
            s.set_toast(format!("Copied {}", nav::format_ref(&s.books, at)));
            return true;
        }
    }

    // Alt+Left / Alt+Right for chapters; Alt+Shift+Left / Right for history
    if ev.mods.alt && !ev.mods.ctrl && !ev.mods.cmd {
        match ev.key {
            Key::Left => {
                if ev.mods.shift {
                    s.history_back();
                } else {
                    s.step_chapter(false);
                }
                return true;
            }
            Key::Right => {
                if ev.mods.shift {
                    s.history_forward();
                } else {
                    s.step_chapter(true);
                }
                return true;
            }
            _ => {}
        }
    }

    false
}

fn scene_light(s: &mut AppState) {
    s.persist = false;
    s.theme_override = Some(false);
    s.navigate_to(
        Ref {
            book: 43, // John
            chapter: 3,
            verse: 16,
        },
        false,
    );
}

fn scene_dark(s: &mut AppState) {
    s.persist = false;
    s.theme_override = Some(true);
    s.navigate_to(
        Ref {
            book: 43, // John
            chapter: 3,
            verse: 16,
        },
        false,
    );
}

fn scene_split_mhc(s: &mut AppState) {
    s.persist = false;
    scene_light(s);
    let at = s.active_ref();
    s.open_beside(TabKind::Mhc { at, follow: true });
}

fn scene_search(s: &mut AppState) {
    s.persist = false;
    scene_light(s);
    s.open_search_with_query("light", true);
}

fn scene_word_study(s: &mut AppState) {
    s.persist = false;
    scene_light(s);
    let at = s.active_ref();
    s.open_beside(TabKind::WordStudy {
        range: VerseRange::chapter(at.book, at.chapter),
        follow: true,
    });
    let first_key = s
        .current_tab()
        .guest
        .as_deref()
        .and_then(|g| g.word_study.stats.rows.first())
        .map(|r| r.key.clone());
    if let Some(k) = first_key {
        s.select_word_study_row(&k, true);
    }
}

fn scene_word_lookup(s: &mut AppState) {
    s.persist = false;
    scene_light(s);
    s.open_word_lookup(14, Some([440.0, 195.0, 52.0, 22.0]));
}

fn scene_shortcuts(s: &mut AppState) {
    s.persist = false;
    scene_dark(s);
    s.overlay = Overlay::ShortcutsDialog;
}

fn scene_about(s: &mut AppState) {
    scene_light(s);
    s.overlay = Overlay::AboutDialog { section: 0 };
}

fn scene_about_dark(s: &mut AppState) {
    scene_dark(s);
    let search_idx = docs::SECTIONS
        .iter()
        .position(|sec| sec.id == "search")
        .unwrap_or(0);
    s.overlay = Overlay::AboutDialog { section: search_idx };
}

fn scene_app_menu(s: &mut AppState) {
    scene_light(s);
    s.overlay = Overlay::AppMenu;
}

fn scene_new_tab(s: &mut AppState) {
    s.persist = false;
    s.new_tab(TabKind::Blank);
}

const APP_ID: &str = "io.github.timjonez.baruch";

fn main() {
    let app_id = std::env::var("BARUCH_APP_ID")
        .or_else(|_| std::env::var("BIBLE_APP_ID"))
        .unwrap_or_else(|_| APP_ID.to_string());
    rune::set_app_id(app_id);
    rune::prewarm_gpu();
    let app = App::new(AppSpec::<AppState> {
        scenes: &[
            ("light", scene_light),
            ("dark", scene_dark),
            ("split-mhc", scene_split_mhc),
            ("search", scene_search),
            ("word-study", scene_word_study),
            ("word-lookup", scene_word_lookup),
            ("shortcuts", scene_shortcuts),
            ("about", scene_about),
            ("about-dark", scene_about_dark),
            ("app-menu", scene_app_menu),
            ("new-tab", scene_new_tab),
        ],
        ..AppSpec::new("Baruch", (1220.0, 820.0), AppState::init, views::view)
    })
    .on_key_capture(on_key_capture);

    let handle = app.handle();
    app.on_ready(move |_| {
        updater::cleanup_old_binary();

        let store_handle = handle.clone();
        handle.update(move |s, _| {
            s.app_handle = Some(store_handle);
        });

        let theme_handle = handle.clone();
        std::thread::spawn(move || {
            let path = theme::omarchy_colors_file();
            let mut last = std::fs::read(&path).ok();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let cur = std::fs::read(&path).ok();
                if cur != last {
                    last = cur;
                    theme_handle.update(|s, _| {
                        s.theme_override = None;
                    });
                }
            }
        });

        if !updater::auto_update_disabled() {
            let update_handle = handle.clone();
            let installed_db_sha = config::installed_db_sha256();
            std::thread::spawn(move || {
                if let Ok(updater::CheckOutcome::UpdateAvailable(info)) =
                    updater::check_for_update(installed_db_sha.as_deref())
                {
                    update_handle.update(move |s, _| {
                        if matches!(s.update_status, updater::UpdateStatus::Idle) {
                            s.update_status = updater::UpdateStatus::Available(info);
                        }
                    });
                }
            });
        }
    })
    .run();
}

#[cfg(test)]
mod headless_tests {
    use super::*;
    use rune::{Env, Mods, Runtime};

    #[test]
    fn scenes_never_persist_config() {
        let spec_scenes: &[(&str, fn(&mut AppState))] = &[
            ("light", scene_light),
            ("dark", scene_dark),
            ("split-mhc", scene_split_mhc),
            ("search", scene_search),
            ("word-study", scene_word_study),
            ("word-lookup", scene_word_lookup),
            ("shortcuts", scene_shortcuts),
            ("new-tab", scene_new_tab),
        ];
        for (name, scene) in spec_scenes {
            let mut s = AppState::init();
            scene(&mut s);
            assert!(!s.persist, "scene {name} would write state.toml");
        }
    }

    fn make_runtime() -> Runtime<AppState> {
        let mut state = AppState::init();
        state.navigate_to(
            Ref {
                book: 43, // John
                chapter: 3,
                verse: 16,
            },
            false,
        );
        let env = Env::new(false, 1.0);
        let mut rt = Runtime::new(state, views::view, (1220.0, 820.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn renders_chapter_and_steps_to_next_chapter() {
        let mut rt = make_runtime();
        assert!(rt.state.db_error.is_none(), "db_error: {:?}", rt.state.db_error);
        assert!(rt.presented("toolbar").is_some());
        assert!(rt.presented("tab-strip").is_some());
        assert!(rt.presented("workspace-single").is_some());

        let (x, y) = rt.find("next-chapter").expect("next-chapter button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.active_ref().book, 43);
        assert_eq!(rt.state.active_ref().chapter, 4);
    }

    #[test]
    fn opens_split_mhc_and_moves_to_tab() {
        let mut rt = make_runtime();
        let (x, y) = rt.find("app-menu-btn").expect("App menu button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        let (x, y) = rt.find("study-mhc").expect("Matthew Henry menu item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        let left = rt.presented("split-left").expect("split-left").0;
        let right = rt.presented("split-right").expect("split-right").0;
        assert!(left[2] > 200.0, "left pane width {}", left[2]);
        assert!(right[2] > 200.0, "right pane width {}", right[2]);
        assert!(rt.presented("guest-header").is_some());

        let (x, y) = rt.find("guest-move-tab").expect("Move to tab button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.tabs.len(), 2);
        assert!(rt.state.current_tab().kind.is_mhc());
    }

    #[test]
    fn opens_word_lookup_and_tsk_popovers() {
        let mut rt = make_runtime();
        if rt.state.db.is_none() {
            return;
        }
        rt.state.open_word_lookup(0, None);
        let mut rt2 = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt2.frame(0.0);
        assert!(rt2.presented("word-lookup-popover").is_some());

        rt2.state.close_overlay();
        rt2.state.open_tsk_popover(0, None);
        let mut rt3 = Runtime::new(rt2.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt3.frame(0.0);
        assert!(rt3.presented("tsk-popover").is_some());
    }

    #[test]
    fn search_and_word_study_populate_and_layout() {
        let mut rt = make_runtime();
        if rt.state.db.is_none() {
            return;
        }
        rt.state.open_search_with_query("only begotten", true);
        let guest = rt.state.current_tab().guest.as_ref().expect("search guest");
        assert!(!guest.search.hits.is_empty(), "expected KJV hits");

        rt.state.open_search_with_query("H430", true);
        let guest = rt.state.current_tab().guest.as_ref().expect("strongs guest");
        assert!(guest.search.strongs_total > 0, "expected H430 occurrences");

        let at = rt.state.active_ref();
        rt.state.open_beside(TabKind::WordStudy {
            range: VerseRange::chapter(at.book, at.chapter),
            follow: true,
        });
        let mut rt2 = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt2.frame(0.0);
        let guest = rt2.state.current_tab().guest.as_ref().expect("ws guest");
        assert!(guest.word_study.stats.words > 0);
        assert!(!guest.word_study.stats.rows.is_empty());
        assert!(rt2.presented("split-right").is_some());
    }

    #[test]
    fn keyboard_shortcuts_and_overlays_work() {
        let mut rt = make_runtime();
        let initial_font = rt.state.config.font_size;

        let mut tx = rune::Tx::default();
        let cmd = Mods {
            ctrl: true,
            ..Mods::default()
        };

        // Ctrl++ increases font size
        assert!(on_key_capture(
            &mut rt.state,
            &KeyEvent {
                key: Key::Command('+'),
                mods: cmd,
            },
            &mut tx
        ));
        assert!(rt.state.config.font_size > initial_font);

        // Ctrl+? opens Shortcuts dialog
        assert!(on_key_capture(
            &mut rt.state,
            &KeyEvent {
                key: Key::Command('?'),
                mods: cmd,
            },
            &mut tx
        ));
        let mut rt2 = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt2.frame(0.0);
        let dlg = rt2.presented("shortcuts-dialog").expect("shortcuts-dialog").0;
        assert!(dlg[3] > 400.0, "shortcuts-dialog height {}", dlg[3]);

        // Escape dismisses it
        assert!(on_key_capture(
            &mut rt2.state,
            &KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            },
            &mut tx
        ));
        assert!(matches!(rt2.state.overlay, Overlay::None));

        // Shift+Enter in Go To opens the reference beside
        rt2.state.overlay = Overlay::GotoDialog {
            input: TextEdit::new("Rom 8:28"),
        };
        assert!(on_key_capture(
            &mut rt2.state,
            &KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    shift: true,
                    ..Mods::default()
                },
            },
            &mut tx
        ));
        assert!(matches!(rt2.state.overlay, Overlay::None));
        assert!(matches!(
            rt2.state.current_tab().guest.as_deref().map(|g| &g.kind),
            Some(TabKind::Passage { at }) if at.book == 45 && at.chapter == 8 && at.verse == 28
        ));

        // Escape closes a split Search pane
        rt2.state.open_search_with_query("grace", true);
        assert!(rt2.state.current_tab().guest.is_some());
        assert!(on_key_capture(
            &mut rt2.state,
            &KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            },
            &mut tx
        ));
        assert!(rt2.state.current_tab().guest.is_none());

        // Ctrl+T opens a Blank tab with launcher
        assert!(on_key_capture(
            &mut rt2.state,
            &KeyEvent {
                key: Key::Command('t'),
                mods: cmd,
            },
            &mut tx
        ));
        let mut rt3 = Runtime::new(rt2.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt3.frame(0.0);
        assert_eq!(rt3.state.tabs.len(), 2);
        assert!(rt3.presented("blank-launcher").is_some());
    }

    #[test]
    fn update_banner_and_menu_item_flow() {
        let mut rt = make_runtime();
        assert!(rt.presented("update-banner").is_none());

        // Open App Menu and click "Check for Updates"
        let (x, y) = rt.find("app-menu-btn").expect("App menu button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        let (x, y) = rt.find("menu-check-updates").expect("Check for Updates menu item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert!(matches!(rt.state.overlay, Overlay::None));
        assert_eq!(rt.state.update_status, updater::UpdateStatus::Checking);
        assert!(rt.presented("update-banner").is_some());

        // Simulate an available update and dismiss it
        rt.state.update_status = updater::UpdateStatus::Available(updater::ReleaseInfo {
            version: "0.2.0".into(),
            tag_name: "v0.2.0".into(),
            html_url: "https://github.com/timjonez/bible-app/releases/tag/v0.2.0".into(),
            binary_asset_name: "baruch-linux-x86_64.gz".into(),
            binary_download_url: "https://example.com/baruch-linux-x86_64.gz".into(),
            binary_sha256: None,
            db_download_url: None,
            db_sha256: None,
        });
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("update-install-btn").is_some());

        let (x, y) = rt.find("update-dismiss-btn").expect("Dismiss update banner button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.update_status, updater::UpdateStatus::Idle);
        assert!(rt.find("update-banner").is_none());
    }

    #[test]
    fn opens_about_docs_from_menu_and_navigates_sections() {
        let mut rt = make_runtime();

        // Open main menu and click "About & Guide"
        let (x, y) = rt.find("app-menu-btn").expect("app-menu-btn");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        let (x, y) = rt.find("menu-about").expect("menu-about");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        let dlg = rt.presented("about-dialog").expect("about-dialog").0;
        assert!(dlg[2] >= 480.0, "about-dialog width {}", dlg[2]);
        assert!(dlg[3] >= 320.0, "about-dialog height {}", dlg[3]);
        assert!(matches!(rt.state.overlay, Overlay::AboutDialog { section: 0 }));

        // Navigate via sidebar to the Search section
        let search_idx = docs::SECTIONS
            .iter()
            .position(|sec| sec.id == "search")
            .expect("search doc section");
        let (x, y) = rt.find("about-nav-search").expect("about-nav-search");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert!(matches!(
            rt.state.overlay,
            Overlay::AboutDialog { section } if section == search_idx
        ));

        // Jump to Keyboard Shortcuts from the dialog header
        let (x, y) = rt
            .find("about-open-shortcuts")
            .expect("about-open-shortcuts");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("shortcuts-dialog").is_some());

        // Reopen About & Guide and dismiss with Escape
        rt.state.overlay = Overlay::AboutDialog { section: 0 };
        let mut tx = rune::Tx::default();
        assert!(on_key_capture(
            &mut rt.state,
            &KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            },
            &mut tx
        ));
        assert!(matches!(rt.state.overlay, Overlay::None));
    }
}
