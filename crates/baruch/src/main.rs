//! Cross-platform KJV Bible reader and study library built with Rune.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod analytics;
mod config;
mod docs;
mod fonts;
mod highlight;
mod history;
mod icons;
mod layout;
mod nav;
mod occurrences;
mod rich_text;
mod see_refs;
mod shortcuts;
mod state;
mod structure;
mod structure_state;
mod theme;
mod tsk_parse;
mod updater;
mod user_db;
mod views;
mod workspace;

use nav::{Ref, VerseRange};
use rune::{App, AppSpec, Key, KeyEvent, Tx};
use state::{AppState, Overlay};
use workspace::TabKind;

/// Run debounced searches and fade the arrival highlight after a verse jump.
fn poll_app(s: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let (ran, next) = s.run_due_searches(clock);
    if let Some(wait) = next {
        tx.wake_after(std::time::Duration::from_secs_f64(wait));
    }
    s.update_verse_highlights(clock, tx) || ran
}

fn on_key_capture(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Shift+Enter in Go To opens the parsed reference beside
    if ev.key == Key::Enter && ev.mods.shift {
        if let Overlay::GotoDialog { input } = &s.overlay {
            let q = input.text.trim().to_string();
            if let Some(r) = nav::parse_ref(&q, s.references(), s.active_ref()) {
                s.open_beside(TabKind::Passage { at: r });
                return true;
            }
        }
    }

    // Escape dismisses any open overlay first, or closes a split Search pane
    if ev.key == Key::Escape {
        // A resource menu closes alone, leaving the popover under it open.
        if s.resource_menu.take().is_some() {
            return true;
        }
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
        s.open_goto();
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
            analytics::track_with("help_opened", vec![("dialog", "shortcuts".into())]);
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

fn scene_continuous(s: &mut AppState) {
    s.persist = false;
    s.theme_override = Some(false);
    s.config.continuous = true;
    s.navigate_to(
        Ref {
            book: 19, // Psalms
            chapter: 117,
            verse: 1,
        },
        false,
    );
    s.extend_reel(false, true);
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

fn scene_search_tab(s: &mut AppState) {
    s.persist = false;
    s.theme_override = Some(true);
    s.new_tab(TabKind::Search);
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

fn scene_word_study_tab(s: &mut AppState) {
    s.persist = false;
    s.theme_override = Some(true);
    let at = Ref {
        book: 58, // Hebrews
        chapter: 12,
        verse: 1,
    };
    s.navigate_to(at, false);
    s.new_tab(TabKind::WordStudy {
        range: VerseRange::chapter(at.book, at.chapter),
        follow: false,
    });
}

fn scene_structure(s: &mut AppState) {
    s.persist = false;
    s.theme_override = Some(false);
    let at = Ref {
        book: 45, // Romans
        chapter: 5,
        verse: 1,
    };
    s.navigate_to(at, false);
    s.open_structure(at);
}

fn scene_structure_poetry(s: &mut AppState) {
    s.persist = false;
    s.theme_override = Some(true);
    let at = Ref {
        book: 19, // Psalms
        chapter: 23,
        verse: 1,
    };
    s.navigate_to(at, false);
    s.open_structure(at);
}

fn scene_word_lookup(s: &mut AppState) {
    s.persist = false;
    scene_light(s);
    let loved = s.reading_pane().chapter.as_ref().and_then(|ch| {
        ch.layout
            .words
            .iter()
            .position(|w| layout::word_surface(&ch.layout.text, w.span) == "loved")
    });
    s.open_word_lookup(loved.unwrap_or(0), Some([440.0, 195.0, 52.0, 22.0]));
}

fn scene_library_see(s: &mut AppState) {
    scene_dark(s);
    s.open_beside(TabKind::Library {
        module: "Torrey".into(),
        headword: Some("Access to God".into()),
    });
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

fn scene_analytics_consent(s: &mut AppState) {
    scene_light(s);
    s.overlay = Overlay::AnalyticsConsent;
}

fn scene_app_menu(s: &mut AppState) {
    scene_light(s);
    s.overlay = Overlay::AppMenu;
}

fn scene_new_tab(s: &mut AppState) {
    s.persist = false;
    s.new_tab(TabKind::Blank);
}

fn scene_new_tab_light(s: &mut AppState) {
    s.theme_override = Some(false);
    s.new_tab(TabKind::Blank);
}

const APP_ID: &str = "io.github.timjonez.baruch";

/// Desktops with floating windows, where the tab bar should replace the compositor's title
/// bar. Tiling compositors (Hyprland, Sway, niri) draw no title bar, so they keep that.
/// `RUNE_LINUX_FRAME=0` or `1` overrides this either way.
#[cfg(target_os = "linux")]
fn own_window_frame() -> bool {
    const STACKING: &[&str] = &[
        "gnome", "cosmic", "pop", "ubuntu", "unity", "kde", "cinnamon", "xfce", "mate", "budgie",
    ];
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| {
        desktops
            .split(':')
            .any(|d| STACKING.contains(&d.trim().to_ascii_lowercase().as_str()))
    })
}

fn main() {
    let app_id = std::env::var("BARUCH_APP_ID")
        .or_else(|_| std::env::var("BIBLE_APP_ID"))
        .unwrap_or_else(|_| APP_ID.to_string());
    rune::set_app_id(app_id);
    rune::prewarm_gpu();
    fonts::register();
    let app = App::new(AppSpec::<AppState> {
        scenes: &[
            ("light", scene_light),
            ("dark", scene_dark),
            ("continuous", scene_continuous),
            ("split-mhc", scene_split_mhc),
            ("search", scene_search),
            ("search-tab", scene_search_tab),
            ("word-study", scene_word_study),
            ("word-study-tab", scene_word_study_tab),
            ("word-lookup", scene_word_lookup),
            ("library-see", scene_library_see),
            ("structure", scene_structure),
            ("structure-poetry", scene_structure_poetry),
            ("shortcuts", scene_shortcuts),
            ("about", scene_about),
            ("about-dark", scene_about_dark),
            ("app-menu", scene_app_menu),
            ("analytics-consent", scene_analytics_consent),
            ("new-tab", scene_new_tab),
            ("new-tab-light", scene_new_tab_light),
        ],
        poll: Some(poll_app),
        ..AppSpec::new("Baruch", (1220.0, 820.0), AppState::init, views::view)
    })
    .on_key_capture(on_key_capture);
    let titlebar = rune::Titlebar::new(views::HEADER_HEIGHT);
    #[cfg(target_os = "linux")]
    let titlebar = titlebar.own_frame(own_window_frame());
    let app = app.titlebar(titlebar);

    let handle = app.handle();
    app.on_ready(move |_| {
        updater::cleanup_old_binary();

        let store_handle = handle.clone();
        handle.update(move |s, _| {
            s.app_handle = Some(store_handle);
            s.start_analytics();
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
mod structure_ui_tests;

#[cfg(test)]
mod headless_tests {
    use super::*;
    use rune::TextEdit;
    use rune::{Env, Mods, Runtime};

    #[test]
    fn scenes_never_persist_config() {
        let spec_scenes: &[(&str, fn(&mut AppState))] = &[
            ("light", scene_light),
            ("dark", scene_dark),
            ("continuous", scene_continuous),
            ("split-mhc", scene_split_mhc),
            ("search", scene_search),
            ("search-tab", scene_search_tab),
            ("word-study", scene_word_study),
            ("word-study-tab", scene_word_study_tab),
            ("word-lookup", scene_word_lookup),
            ("library-see", scene_library_see),
            ("structure", scene_structure),
            ("structure-poetry", scene_structure_poetry),
            ("shortcuts", scene_shortcuts),
            ("analytics-consent", scene_analytics_consent),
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
        assert!(rt.state.current_tab().verse_highlight.is_none());
    }

    #[test]
    fn a_reference_scrolls_its_verse_into_view() {
        let mut rt = make_runtime();
        rt.state.persist = false;
        let id = rt.state.current_tab().id;
        let settle = |rt: &mut Runtime<AppState>| {
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        };
        // Where the current verse's number sits below the top of the passage viewport.
        let verse_y = |rt: &Runtime<AppState>, scroll_key: &str| -> f32 {
            let tab = rt.state.current_tab();
            let ch = tab.chapter.as_ref().unwrap();
            let text_key = format!("passage-text-{id}-{}-{}-{}", ch.book, ch.chapter, ch.paragraphs);
            let verse = tab.kind.at().unwrap().verse;
            let (_, y) = rt
                .find(&rich_text::verse_anchor_key(&text_key, verse))
                .expect("verse anchor");
            assert!(
                rt.find(&rich_text::verse_highlight_key(&text_key, verse))
                    .is_some()
            );
            y - rt.presented(scroll_key).expect("passage scroll").0[1]
        };
        let near_line = |rt: &Runtime<AppState>, y: f32, scroll_key: &str| {
            let h = rt.presented(scroll_key).unwrap().0[3];
            let line = state::reading_line(h);
            assert!((y - line).abs() < 40.0, "verse at {y}, reading line {line}");
        };
        settle(&mut rt);
        let key = format!("passage-scroll-{id}");

        // Opening John 3:16 lands verse 16, not the top of the chapter.
        let y = verse_y(&rt, &key);
        near_line(&rt, y, &key);
        assert!(rt.state.current_tab().verse_jump.is_none());

        // Another chapter opens on its verse, and a reference back up the same chapter
        // scrolls back to it.
        for verse in [105, 40] {
            rt.update(move |s, _| s.navigate_to(Ref { book: 19, chapter: 119, verse }, true));
            settle(&mut rt);
            let y = verse_y(&rt, &key);
            near_line(&rt, y, &key);
        }

        // Verse 1 opens the chapter at its heading.
        rt.update(|s, _| s.navigate_to(Ref { book: 43, chapter: 5, verse: 1 }, true));
        settle(&mut rt);
        let heading = rt.presented("chapter-heading-John-5").expect("heading").0;
        let view = rt.presented(&key).unwrap().0;
        assert!(heading[1] >= view[1], "heading scrolled off: {} < {}", heading[1], view[1]);

        // In continuous reading the reel opens on the verse and stays on its chapter.
        rt.update(|s, _| s.toggle_continuous());
        rt.update(|s, _| s.navigate_to(Ref { book: 19, chapter: 119, verse: 150 }, true));
        settle(&mut rt);
        let key = format!("passage-scroll-{id}-{}", rt.state.current_tab().reel_gen);
        let y = verse_y(&rt, &key);
        near_line(&rt, y, &key);
        let at = rt.state.active_ref();
        assert_eq!((at.chapter, at.verse), (119, 150));
    }

    #[test]
    fn clicking_a_search_verse_highlights_it_beside_the_results_then_fades() {
        fn guest(s: &AppState) -> &state::Tab {
            s.current_tab().guest.as_deref().expect("side passage")
        }

        let mut rt = make_runtime();
        rt.state.persist = false;
        rt.poll = Some(poll_app);
        rt.update(|s, _| s.open_search_with_query("created", false));
        rt.frame(1.0 / 60.0);
        let id = rt.state.current_tab().id;
        rt.click(&format!("search-hit-{id}-0"));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }

        let at = Ref {
            book: 1,
            chapter: 1,
            verse: 1,
        };
        let pane = guest(&rt.state);
        assert_eq!(pane.verse_highlight.as_ref().unwrap().at, at);
        assert!(rt.state.current_tab().verse_highlight.is_none());
        let text_key = format!("passage-text-{}-1-1-{}", pane.id, rt.state.config.paragraphs);
        let wash = rich_text::verse_highlight_key(&text_key, 1);
        let anchor = rich_text::verse_anchor_key(&text_key, 1);
        assert!(rt.find(&wash).is_some());
        let matches = pane.highlight_ranges.clone();
        assert!(!matches.is_empty());

        rt.frame(1.0);
        assert_eq!(
            guest(&rt.state).verse_highlight.as_ref().unwrap().strength,
            1.0
        );
        let landed = rt.find(&anchor).expect("verse 1 anchor after the jump");
        rt.frame(0.8);
        let strength = guest(&rt.state).verse_highlight.as_ref().unwrap().strength;
        assert!(strength > 0.0 && strength < 1.0);
        rt.frame(0.4);
        assert!(guest(&rt.state).verse_highlight.is_none());
        assert!(rt.find(&wash).is_none());
        assert_eq!(rt.find(&anchor), Some(landed));
        assert_eq!(guest(&rt.state).highlight_ranges, matches);
    }

    #[test]
    fn continuous_scrolling_reads_on_both_ways() {
        let mut rt = make_runtime();
        rt.state.persist = false;
        // Read on from the top of John 3 rather than from verse 16.
        rt.state.current_tab_mut().verse_jump = None;
        rt.update(|s, _| s.toggle_continuous());
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        let tab = rt.state.current_tab();
        let id = tab.id;
        let scroll_key = format!("passage-scroll-{id}-{}", tab.reel_gen);
        let section = |rt: &Runtime<AppState>, ch: u8| {
            rt.presented(&format!("reel-{id}-43-{ch}")).map(|p| p.0)
        };
        let chapters = |rt: &Runtime<AppState>| -> Vec<u8> {
            rt.state.current_tab().reel.iter().map(|c| c.chapter).collect()
        };
        assert_eq!(chapters(&rt), [2, 3, 4], "neighbours not queued");

        // John 2 went in above without moving John 3 off the top of the pane.
        let view = rt.presented(&scroll_key).expect("reel scroll").0;
        let john3 = section(&rt, 3).expect("John 3 section");
        assert!((john3[1] - view[1]).abs() < 60.0, "John 3 at {} under {}", john3[1], view[1]);
        assert_eq!(rt.state.active_ref().chapter, 3);

        // Chapters are marked only by a small faint number: John 4's text starts
        // just below it.
        let john4 = section(&rt, 4).expect("John 4 section");
        let marker = rt.presented("chapter-marker-43-4").expect("John 4 marker").0;
        assert!(marker[3] < 32.0, "marker height {}", marker[3]);
        let text = rt.presented(&format!("passage-text-{id}-43-4-{}", rt.state.config.paragraphs));
        let text = text.expect("John 4 text").0;
        assert!(text[1] - john4[1] < 64.0, "gap above John 4 text {}", text[1] - john4[1]);

        // Scroll John 4 up to the top of the pane: it becomes the passage.
        let offset = view[1] + 28.0 - section(&rt, 2).expect("John 2 section")[1];
        let y = offset + john4[1] - view[1] + 20.0;
        let key = scroll_key.clone();
        rt.update(move |_, tx| tx.scroll_to_y(&key, y));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let at = rt.state.active_ref();
        assert_eq!((at.book, at.chapter), (43, 4));
        assert_eq!(rt.state.current_tab().chapter.as_ref().unwrap().chapter, 4);
        assert!(!rt.state.current_tab().history.can_back(), "scrolling pushed history");
        assert!(chapters(&rt).contains(&5), "John 5 not queued");

        // Scrolling back up to the top reads John 2 and queues John 1 above it.
        let key = scroll_key.clone();
        rt.update(move |_, tx| tx.scroll_to_y(&key, 0.0));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active_ref().chapter, 2);
        assert_eq!(chapters(&rt)[0], 1, "John 1 not queued above");
        // It stops at the start of the book rather than running back into Luke.
        assert!(!rt.state.extend_reel(false, false));
        assert!(rt.state.current_tab().reel.iter().all(|c| c.book == 43));

        // A jump starts the reel over at the chosen chapter; Genesis 1 has nothing above.
        rt.state.navigate_to(Ref { book: 1, chapter: 1, verse: 1 }, true);
        let reel: Vec<_> =
            rt.state.current_tab().reel.iter().map(|c| (c.book, c.chapter)).collect();
        assert_eq!(reel, [(1, 1)]);
        assert!(!rt.state.extend_reel(false, false));

        // And at the end of the book rather than running on into Acts.
        rt.state.navigate_to(Ref { book: 43, chapter: 21, verse: 1 }, true);
        assert!(!rt.state.extend_reel(false, true));

        // Off again, the passage is a single chapter.
        rt.state.toggle_continuous();
        assert!(rt.state.current_tab().reel.is_empty());
    }

    #[test]
    fn continuous_reading_keeps_its_place_across_tab_switches() {
        let mut rt = make_runtime();
        rt.state.persist = false;
        rt.state.current_tab_mut().verse_jump = None;
        rt.update(|s, _| s.toggle_continuous());
        let settle = |rt: &mut Runtime<AppState>| {
            for _ in 0..6 {
                rt.frame(1.0 / 60.0);
            }
        };
        settle(&mut rt);
        let tab = rt.state.current_tab();
        let id = tab.id;
        let scroll_key = format!("passage-scroll-{id}-{}", tab.reel_gen);
        let section = |rt: &Runtime<AppState>, ch: u8| {
            rt.presented(&format!("reel-{id}-43-{ch}")).expect("reel section").0
        };
        // Where John 4 sits under the top of the passage viewport.
        let john4_dy = |rt: &Runtime<AppState>| {
            section(rt, 4)[1] - rt.presented(&scroll_key).expect("reel scroll").0[1]
        };

        // Read a little way into John 4.
        let view = rt.presented(&scroll_key).unwrap().0;
        let offset = view[1] + 28.0 - section(&rt, 2)[1];
        let y = offset + section(&rt, 4)[1] - view[1] + 150.0;
        let key = scroll_key.clone();
        rt.update(move |_, tx| tx.scroll_to_y(&key, y));
        settle(&mut rt);
        assert_eq!(rt.state.active_ref().chapter, 4);
        let reel: Vec<u8> = rt.state.current_tab().reel.iter().map(|c| c.chapter).collect();
        let before = john4_dy(&rt);
        assert!(before < -100.0, "John 4 top at {before}");

        let back = |rt: &mut Runtime<AppState>, what: &str| {
            let at = rt.state.active_ref();
            assert_eq!((at.book, at.chapter), (43, 4), "{what}: passage moved");
            let tab = rt.state.current_tab();
            let now: Vec<u8> = tab.reel.iter().map(|c| c.chapter).collect();
            assert_eq!(now, reel, "{what}: reel grew at the top");
            assert_eq!(format!("passage-scroll-{id}-{}", tab.reel_gen), scroll_key);
            let dy = john4_dy(rt);
            assert!((dy - before).abs() < 2.0, "{what}: John 4 top at {dy}, was {before}");
        };

        // Away to another tab and back.
        rt.update(|s, _| s.new_tab(TabKind::Blank));
        settle(&mut rt);
        rt.update(|s, _| s.switch_tab(0));
        settle(&mut rt);
        back(&mut rt, "tab switch");

        // Closing the other tab returns here too.
        rt.update(|s, _| s.switch_tab(1));
        settle(&mut rt);
        rt.update(|s, _| s.close_tab(1));
        settle(&mut rt);
        back(&mut rt, "tab close");

        // A jump still starts the reel over at its chapter, with no place to return to.
        rt.update(|s, _| s.navigate_to(Ref { book: 43, chapter: 10, verse: 1 }, true));
        settle(&mut rt);
        assert_eq!(rt.state.active_ref().chapter, 10);
        let spot = rt.state.current_tab().reel_spot.expect("place on John 10");
        assert_eq!(spot.chapter, 10);
    }

    #[test]
    fn chapter_steps_stay_put_in_continuous_reading() {
        let mut rt = make_runtime();
        rt.state.persist = false;
        rt.update(|s, _| s.toggle_continuous());
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        let id = rt.state.current_tab().id;
        let alt = |key| KeyEvent {
            key,
            mods: rune::Mods { alt: true, ..Default::default() },
        };
        // The step's chapter opens at the top of the pane even once the reel loads the
        // chapter before it above.
        let check = |rt: &mut Runtime<AppState>, want: u8| {
            for _ in 0..6 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(rt.state.active_ref().chapter, want);
            let tab = rt.state.current_tab();
            assert!(tab.reel.iter().any(|c| c.chapter == want - 1), "chapter above not queued");
            let view = rt
                .presented(&format!("passage-scroll-{id}-{}", tab.reel_gen))
                .expect("reel scroll")
                .0;
            let section = rt.presented(&format!("reel-{id}-43-{want}")).expect("section").0;
            assert!((section[1] - view[1]).abs() < 60.0, "John {want} at {} under {}", section[1], view[1]);
        };
        for (key, want) in [(Key::Right, 4), (Key::Right, 5), (Key::Left, 4)] {
            let ev = alt(key);
            rt.update(move |s, tx| assert!(on_key_capture(s, &ev, tx)));
            check(&mut rt, want);
        }
        rt.click("next-chapter");
        check(&mut rt, 5);
    }

    #[test]
    fn exact_phrase_commentary_hits_show_and_highlight_the_phrase() {
        let mut rt = make_runtime();
        rt.state.open_in_current_or_new_tab(TabKind::Search);
        {
            let st = &mut rt.state.current_tab_mut().search;
            st.query = TextEdit::new("the church");
            st.scope = baruch_db::SearchScope::Commentary;
            st.mode = baruch_db::MatchMode::ExactWord;
            st.match_case = true;
        }
        rt.state.run_search(false);
        let st = &rt.state.current_tab().search;
        assert!(!st.hits.is_empty());
        for hit in &st.hits {
            let found: Vec<_> = st.highlight.find(&hit.snippet).into_iter().map(|r| &hit.snippet[r]).collect();
            assert!(
                !found.is_empty() && found.iter().all(|m| *m == "the church"),
                "{} {:?}: {found:?} in {}",
                hit.module,
                hit.verse,
                hit.snippet
            );
        }
    }

    #[test]
    fn side_search_highlights_match_the_mode_in_the_passage() {
        let mut rt = make_runtime();
        rt.state.navigate_to(Ref { book: 1, chapter: 4, verse: 1 }, false);
        rt.state.open_search_with_query("eve", true);
        let passage_words = |s: &AppState| -> Vec<String> {
            let tab = s.current_tab();
            let text: Vec<char> = tab.chapter.as_ref().unwrap().layout.text.chars().collect();
            tab.highlight_ranges
                .iter()
                .map(|&(a, b)| text[a as usize..b as usize].iter().collect())
                .collect()
        };

        // Exact word: only "Eve" (4:1), never every / whosoever / sevenfold.
        rt.state.current_tab_mut().guest.as_deref_mut().unwrap().search.mode =
            baruch_db::MatchMode::ExactWord;
        rt.state.run_search(true);
        assert_eq!(passage_words(&rt.state), ["Eve"]);

        // Still right after stepping to another chapter and back.
        rt.state.step_chapter(true);
        rt.state.step_chapter(false);
        assert_eq!(passage_words(&rt.state), ["Eve"]);

        // Contains highlights inside words, matching what Contains finds.
        rt.state.current_tab_mut().guest.as_deref_mut().unwrap().search.mode =
            baruch_db::MatchMode::Phrase;
        rt.state.run_search(true);
        let words = passage_words(&rt.state);
        assert!(words.len() > 1 && words.iter().all(|w| w.eq_ignore_ascii_case("eve")), "{words:?}");
    }

    #[test]
    fn search_tab_highlights_the_term_in_the_passage_opened_beside() {
        let mut rt = make_runtime();
        rt.state.open_in_current_or_new_tab(TabKind::Search);
        {
            let st = &mut rt.state.current_tab_mut().search;
            st.query = TextEdit::new("the church");
            st.mode = baruch_db::MatchMode::ExactWord;
        }
        rt.state.run_search(false);
        let guest_words = |s: &AppState| -> Vec<String> {
            let g = s.current_tab().guest.as_deref().unwrap();
            let text: Vec<char> = g.chapter.as_ref().unwrap().layout.text.chars().collect();
            g.highlight_ranges
                .iter()
                .map(|&(a, b)| text[a as usize..b as usize].iter().collect())
                .collect()
        };

        // Opening Matthew 18:17 from the results marks the phrase (twice) there.
        rt.state.open_beside(TabKind::Passage { at: Ref { book: 40, chapter: 18, verse: 17 } });
        assert_eq!(guest_words(&rt.state), ["the church", "the church"]);

        // It follows the side passage to another chapter (Acts 2:47).
        rt.state.navigate_pane(true, Ref { book: 44, chapter: 2, verse: 47 }, true);
        assert_eq!(guest_words(&rt.state), ["the church"]);

        // A new search re-marks it; clearing the query clears it.
        rt.state.current_tab_mut().search.query = TextEdit::new("");
        rt.state.run_search(false);
        assert!(guest_words(&rt.state).is_empty());
    }

    #[test]
    fn typed_search_waits_for_a_pause() {
        let mut rt = make_runtime();
        rt.state.open_in_current_or_new_tab(TabKind::Search);
        let wait = state::SEARCH_DEBOUNCE.as_secs_f64();

        // Each keystroke pushes the deadline back; nothing runs mid-typing.
        rt.state.current_tab_mut().search.query = TextEdit::new("chu");
        rt.state.schedule_search(false, 10.0);
        rt.state.current_tab_mut().search.query = TextEdit::new("church");
        rt.state.schedule_search(false, 10.1);
        let (ran, next) = rt.state.run_due_searches(10.1 + wait - 0.05);
        assert!(!ran);
        assert!(next.is_some_and(|n| (n - 0.05).abs() < 1e-6), "next wake {next:?}");
        assert_eq!(rt.state.current_tab().search.total, 0);

        // Once the pause elapses the latest query runs, once.
        let (ran, next) = rt.state.run_due_searches(10.1 + wait);
        assert!(ran);
        assert!(next.is_none());
        assert!(rt.state.current_tab().search.total > 0);
        assert!(!rt.state.current_tab().search.highlight.is_empty());
        assert!(!rt.state.run_due_searches(99.0).0);

        // Clearing the box clears results immediately.
        rt.state.current_tab_mut().search.query = TextEdit::new("  ");
        rt.state.schedule_search(false, 20.0);
        assert_eq!(rt.state.current_tab().search.total, 0);
        assert!(rt.state.current_tab().search.due.is_none());
    }

    fn marks_list_state(kind: TabKind) -> AppState {
        let mut state = AppState::init();
        state.persist = false;
        state.user_db = Some(std::rc::Rc::new(user_db::open_memory().unwrap()));
        state.reload_marks_lists();
        state.navigate_to(
            Ref {
                book: 43,
                chapter: 3,
                verse: 16,
            },
            false,
        );
        state.new_tab(kind);
        state
    }

    /// Choose a verse with the Book, Chapter, and Verse dropdowns of the current tab.
    fn pick_mark_reference(rt: &mut Runtime<AppState>, book_name: &str, at: Ref) {
        let Ref { book, chapter, verse } = at;
        pick_mark_book(rt, book_name);
        rt.click("chapter-picker-btn");
        rt.click(&format!("pick-ch-{book}-{chapter}"));
        rt.click("verse-picker-btn");
        click_in_list(rt, "verse-picker-list", &format!("pick-v-{book}-{chapter}-{verse}"));
        assert!(matches!(rt.state.overlay, Overlay::None), "picker left open");
        assert_eq!(rt.state.current_tab().mark_ref, Some(at));
    }

    /// Scroll a picker list until `row` is in view, then click it.
    fn click_in_list(rt: &mut Runtime<AppState>, list: &str, row: &str) {
        let top = rt.presented(list).expect("picker list").0[1];
        let y = rt.presented(row).expect("picker row").0[1] - top - 40.0;
        let list = list.to_owned();
        rt.update(move |_, tx| tx.scroll_to_y(&list, y.max(0.0)));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        rt.click(row);
    }

    /// Filter the Book dropdown and press Enter, as a user would for a long list.
    fn pick_mark_book(rt: &mut Runtime<AppState>, name: &str) {
        rt.click("book-picker-btn");
        rt.ime(rune::Ime::Commit(name.into()));
        rt.frame(0.0);
        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(0.0);
    }

    #[test]
    fn bookmarks_add_the_verse_chosen_in_the_dropdowns() {
        let state = marks_list_state(TabKind::Bookmarks);
        let submit = format!("marks-submit-{}", state.current_tab().id);
        let mut rt = Runtime::new(state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        // Starts on the last verse read.
        assert_eq!(rt.state.picker_ref(false), Ref { book: 43, chapter: 3, verse: 16 });
        for (key, label) in [
            ("book-picker-btn", "John"),
            ("chapter-picker-btn", "3"),
            ("verse-picker-btn", ":16"),
        ] {
            let el = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key));
            let shown = el.and_then(|e| e.label.or(e.text)).unwrap_or_default();
            assert!(shown.contains(label), "{key} shows {shown:?}");
        }

        // A new book starts at its first chapter and verse.
        pick_mark_book(&mut rt, "Romans");
        assert_eq!(rt.state.current_tab().mark_ref, Some(Ref { book: 45, chapter: 1, verse: 1 }));

        let chosen = Ref { book: 45, chapter: 8, verse: 28 };
        pick_mark_reference(&mut rt, "Romans", chosen);
        // Picking stages the verse; it never moves the reading tab.
        assert!(matches!(rt.state.tabs[0].kind, TabKind::Passage { at } if at.book == 43));
        assert!(rt.state.bookmarks_cache.is_empty());

        rt.click(&submit);
        assert_eq!(rt.state.bookmarks_cache.len(), 1);
        assert_eq!(rt.state.bookmarks_cache[0].at(), chosen);

        // The saved verse can't be added twice.
        rt.click(&submit);
        assert_eq!(rt.state.bookmarks_cache.len(), 1);
    }

    #[test]
    fn notes_save_on_the_chosen_verse_from_a_narrow_window() {
        let mut state = marks_list_state(TabKind::Notes);
        state.config.font_size = layout::MAX_FONT;
        let id = state.current_tab().id;
        let mut rt = Runtime::new(state, views::view, (340.0, 720.0), Env::new(false, 1.0));
        rt.frame(0.0);

        let chosen = Ref { book: 22, chapter: 8, verse: 14 };
        pick_mark_reference(&mut rt, "Song", chosen);
        for key in [
            "book-picker-btn".to_string(),
            "chapter-picker-btn".to_string(),
            "verse-picker-btn".to_string(),
            format!("marks-submit-{id}"),
        ] {
            let [x, _, w, _] = rt.presented(&key).unwrap().0;
            assert!(x >= 0.0 && x + w <= 340.0, "{key} spills out of the window");
        }
        rt.click(&format!("marks-submit-{id}"));
        assert!(matches!(rt.state.current_tab().kind, TabKind::Note { at } if at == chosen));

        rt.ime(rune::Ime::Commit("New study note".into()));
        rt.frame(0.0);
        assert_eq!(rt.state.notes_cache.len(), 1);
        assert_eq!(rt.state.notes_cache[0].at(), chosen);
        assert_eq!(rt.state.notes_cache[0].text, "New study note");
    }

    #[test]
    fn notes_list_clamps_long_notes_to_a_preview() {
        // Row heights for a short and a very long note, at the configured UI scale.
        let row_heights = |note_text: String| -> (f32, f32) {
            let mut rt = make_runtime();
            rt.state.new_tab(TabKind::Notes);
            let note = |text: String| user_db::Note {
                book: 43,
                chapter: 3,
                verse: 16,
                text,
                updated_at: 0,
            };
            rt.state.notes_cache = vec![note("Short.".into()), note(note_text)];
            let scale = rt.state.ui_scale();
            let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
            rt.frame(0.0);
            assert!(rt.presented("notes-view").is_some(), "notes view not shown");
            let short = rt.presented("note-list-row-0").expect("short row").0[3];
            let long = rt.presented("note-list-row-1").expect("long row").0[3];
            (long - short, scale)
        };
        let long = "A thought about this verse that keeps going. ".repeat(40);
        let (extra, scale) = row_heights(format!("\n\n{long}\n\nMore after a break."));
        // At most one more 20px line than a one-line note, not the dozen-plus the
        // full note wraps to.
        let line = (20.0 * scale).round();
        assert!(extra <= line + 1.0, "long note adds {extra}px over a one-line note");
    }

    #[test]
    fn new_tab_pickers_fill_the_tab_with_a_passage() {
        let mut rt = make_runtime();
        rt.state.new_tab(TabKind::Blank);
        rt.frame(1.0 / 60.0);

        // Picking a book stages chapter 1; Open fills this same tab
        rt.click("book-picker-btn");
        rt.frame(1.0 / 60.0);
        rt.click("pick-book-2"); // Exodus
        rt.frame(1.0 / 60.0);
        assert!(rt.state.current_tab().kind.is_blank());
        rt.click("launch-open");
        rt.frame(1.0 / 60.0);
        assert!(matches!(
            rt.state.current_tab().kind,
            TabKind::Passage { at } if at.book == 2 && at.chapter == 1
        ));

        // A chapter is staged in the shown book, then opened in place
        rt.state.new_tab(TabKind::Blank);
        let tabs = rt.state.tabs.len();
        rt.frame(1.0 / 60.0);
        rt.click("chapter-picker-btn");
        rt.frame(1.0 / 60.0);
        rt.click("pick-ch-2-5");
        rt.frame(1.0 / 60.0);
        assert!(rt.state.current_tab().kind.is_blank());
        rt.click("launch-open");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tabs.len(), tabs);
        assert!(matches!(
            rt.state.current_tab().kind,
            TabKind::Passage { at } if at.book == 2 && at.chapter == 5
        ));
    }

    #[test]
    fn app_menu_study_items_open_new_tabs_without_splitting() {
        let mut rt = make_runtime();
        let module = rt.state.dict_modules.first().map(|m| m.id.clone()).expect("a library module");
        for (item, library) in [
            ("study-mhc", false),
            ("study-tsk", false),
            ("study-word-study", false),
            ("study-bookmarks", false),
            ("study-notes", false),
            ("study-library", true),
        ] {
            // Start from a reading tab each time.
            rt.state.switch_tab(0);
            rt.frame(1.0 / 60.0);
            let tabs = rt.state.tabs.len();
            rt.click("app-menu-btn");
            rt.frame(1.0 / 60.0);
            rt.click(item);
            rt.frame(1.0 / 60.0);
            if library {
                rt.click(&format!("sub-lib-mod-{module}"));
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(rt.state.tabs.len(), tabs + 1, "{item} opens a new tab");
            assert_eq!(rt.state.active_tab, rt.state.tabs.len() - 1, "{item} focuses it");
            assert!(rt.state.tabs[0].guest.is_none(), "{item} leaves the first tab unsplit");
            assert!(rt.state.current_tab().guest.is_none(), "{item} tab is unsplit");
            assert!(matches!(rt.state.overlay, Overlay::None), "{item} closes the menu");
            assert!(!rt.state.app_menu_library_open);
        }
        let kinds: Vec<_> = rt.state.tabs[1..].iter().map(|t| t.kind.clone()).collect();
        assert!(matches!(kinds[0], TabKind::Mhc { .. }));
        assert!(matches!(kinds[1], TabKind::Tsk { .. }));
        assert!(matches!(kinds[2], TabKind::WordStudy { .. }));
        assert!(matches!(kinds[3], TabKind::Bookmarks));
        assert!(matches!(kinds[4], TabKind::Notes));
        assert!(matches!(&kinds[5], TabKind::Library { module: m, .. } if *m == module));
    }

    #[test]
    fn opens_split_mhc_and_moves_to_tab() {
        let mut rt = make_runtime();
        let at = rt.state.active_ref();
        rt.state.open_beside(TabKind::Mhc { at, follow: true });
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);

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
    fn split_mhc_keeps_scroll_position_across_tab_switches() {
        let mut rt = make_runtime();
        rt.state.persist = false;
        let at = rt.state.active_ref();
        rt.state.open_beside(TabKind::Mhc { at, follow: true });
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        let settle = |rt: &mut Runtime<AppState>| {
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        };
        settle(&mut rt);

        let guest_id = rt.state.current_tab().guest.as_ref().expect("MHC guest").id;
        let scroll_key = format!("mhc-scroll-{guest_id}-{}-{}", at.book, at.chapter);
        let first_sec_key = format!("mhc-sec-{guest_id}-0");
        let sec_dy = |rt: &Runtime<AppState>, key: &str| {
            rt.presented(&first_sec_key).expect("first MHC section").0[1]
                - rt.presented(key).expect("MHC scroll viewport").0[1]
        };

        let top_dy = sec_dy(&rt, &scroll_key);
        let key = scroll_key.clone();
        rt.update(move |_, tx| tx.scroll_to_y(&key, 320.0));
        settle(&mut rt);
        let scrolled_dy = sec_dy(&rt, &scroll_key);
        assert!(
            top_dy - scrolled_dy > 250.0,
            "expected MHC to scroll down: top={top_dy}, scrolled={scrolled_dy}"
        );

        // Switch away to another tab and back.
        rt.update(|s, _| s.new_tab(TabKind::Blank));
        settle(&mut rt);
        rt.update(|s, _| s.switch_tab(0));
        settle(&mut rt);
        let after_switch = sec_dy(&rt, &scroll_key);
        assert!(
            (after_switch - scrolled_dy).abs() < 2.0,
            "tab switch reset MHC scroll: got {after_switch}, expected {scrolled_dy}"
        );

        // Closing the other tab returns to the same scroll position too.
        rt.update(|s, _| s.switch_tab(1));
        settle(&mut rt);
        rt.update(|s, _| s.close_tab(1));
        settle(&mut rt);
        let after_close = sec_dy(&rt, &scroll_key);
        assert!(
            (after_close - scrolled_dy).abs() < 2.0,
            "tab close reset MHC scroll: got {after_close}, expected {scrolled_dy}"
        );

        // Toggling Follow remounts the scroll container under its nav bar and keeps place.
        rt.update(|s, _| s.toggle_follow(true));
        settle(&mut rt);
        let after_unfollow = sec_dy(&rt, &scroll_key);
        assert!(
            (after_unfollow - scrolled_dy).abs() < 2.0,
            "toggling follow reset MHC scroll: got {after_unfollow}, expected {scrolled_dy}"
        );

        // Navigating MHC to a different chapter starts at the top of the new chapter.
        let next = Ref {
            book: at.book,
            chapter: at.chapter + 1,
            verse: 1,
        };
        rt.update(move |s, _| s.navigate_pane(true, next, false));
        settle(&mut rt);
        let next_scroll_key = format!("mhc-scroll-{guest_id}-{}-{}", next.book, next.chapter);
        let next_dy = sec_dy(&rt, &next_scroll_key);
        assert!(
            (next_dy - top_dy).abs() < 2.0,
            "changing MHC chapter should start at top: got {next_dy}, expected ~{top_dy}"
        );
    }

    #[test]
    fn other_panes_keep_scroll_position_across_tab_switches() {
        let mut rt = make_runtime();
        rt.state.persist = false;
        rt.state.current_tab_mut().verse_jump = None;
        let settle = |rt: &mut Runtime<AppState>| {
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        };
        settle(&mut rt);

        // 1. Single-chapter passage keeps scroll across tab switches, and resets on chapter step.
        let tab_id = rt.state.current_tab().id;
        let passage_key = format!("passage-scroll-{tab_id}");
        let col_key = format!("passage-col-{tab_id}");
        let dy = |rt: &Runtime<AppState>, child: &str, view: &str| {
            rt.presented(child).expect(child).0[1] - rt.presented(view).expect(view).0[1]
        };
        let top_p = dy(&rt, &col_key, &passage_key);
        let k = passage_key.clone();
        rt.update(move |_, tx| tx.scroll_to_y(&k, 260.0));
        settle(&mut rt);
        let scrolled_p = dy(&rt, &col_key, &passage_key);
        assert!(top_p - scrolled_p > 200.0, "passage scrolled: {top_p} -> {scrolled_p}");

        rt.update(|s, _| s.new_tab(TabKind::Blank));
        settle(&mut rt);
        rt.update(|s, _| s.switch_tab(0));
        settle(&mut rt);
        let after_p = dy(&rt, &col_key, &passage_key);
        assert!(
            (after_p - scrolled_p).abs() < 2.0,
            "single-chapter passage reset on tab switch: {after_p} vs {scrolled_p}"
        );

        // 2. Search results (opened in a split pane) keep scroll across tab switches.
        rt.update(|s, _| s.open_search_with_query("light", true));
        settle(&mut rt);
        let search_id = rt.state.current_tab().guest.as_ref().expect("search guest").id;
        let search_key = format!("search-results-{search_id}");
        let k = search_key.clone();
        rt.update(move |_, tx| tx.scroll_to_y(&k, 240.0));
        settle(&mut rt);
        let saved_search = rt
            .state
            .current_tab()
            .guest
            .as_ref()
            .unwrap()
            .scroll_offsets
            .borrow()
            .get("search-results")
            .map(|(_, y)| *y)
            .unwrap_or(0.0);
        assert!(saved_search > 200.0, "search scrolled to {saved_search}");

        rt.update(|s, _| s.switch_tab(1));
        settle(&mut rt);
        rt.update(|s, _| s.switch_tab(0));
        settle(&mut rt);
        let after_search = rt
            .state
            .current_tab()
            .guest
            .as_ref()
            .unwrap()
            .scroll_offsets
            .borrow()
            .get("search-results")
            .map(|(_, y)| *y)
            .unwrap_or(0.0);
        assert!(
            (after_search - saved_search).abs() < 2.0,
            "search results reset on tab switch: {after_search} vs {saved_search}"
        );

        // 3. Passage Structure in a split pane keeps scroll across tab switches.
        let at = rt.state.active_ref();
        rt.update(move |s, _| s.open_beside(TabKind::Structure { at }));
        settle(&mut rt);
        let st_id = rt.state.current_tab().guest.as_ref().expect("structure guest").id;
        let st_key = format!("st-scroll-{st_id}-{}-{}", at.book, at.chapter);
        let k = st_key.clone();
        rt.update(move |_, tx| tx.scroll_to_y(&k, 220.0));
        settle(&mut rt);
        let saved_st = rt
            .state
            .current_tab()
            .guest
            .as_ref()
            .unwrap()
            .scroll_offsets
            .borrow()
            .get("structure")
            .map(|(_, y)| *y)
            .unwrap_or(0.0);
        assert!(saved_st > 150.0, "structure scrolled to {saved_st}");

        rt.update(|s, _| s.switch_tab(1));
        settle(&mut rt);
        rt.update(|s, _| s.switch_tab(0));
        settle(&mut rt);
        let after_st = rt
            .state
            .current_tab()
            .guest
            .as_ref()
            .unwrap()
            .scroll_offsets
            .borrow()
            .get("structure")
            .map(|(_, y)| *y)
            .unwrap_or(0.0);
        assert!(
            (after_st - saved_st).abs() < 2.0,
            "structure split reset on tab switch: {after_st} vs {saved_st}"
        );
    }

    #[test]
    fn narrow_window_opens_beside_views_as_tabs() {
        let rt = make_runtime();
        let mut rt = Runtime::new(rt.state, views::view, (600.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.state.is_narrow());

        let at = rt.state.active_ref();
        rt.state.open_beside(TabKind::Mhc { at, follow: true });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tabs.len(), 2);
        assert!(rt.state.current_tab().kind.is_mhc());
        assert!(rt.state.tabs.iter().all(|t| t.guest.is_none()));
        assert!(rt.presented("workspace-split").is_none());

        rt.state.switch_tab(0);
        rt.state.open_search_with_query("light", true);
        assert_eq!(rt.state.tabs.len(), 3);
        assert!(rt.state.current_tab().kind.is_search());
        assert_eq!(rt.state.current_tab().search.query.text, "light");

        rt.state.switch_tab(0);
        rt.state.open_note_for(at);
        assert_eq!(rt.state.tabs.len(), 4);
        assert!(rt.state.current_tab().kind.is_note());
        assert!(rt.state.current_tab().note_editor.focused);
        assert!(rt.state.tabs.iter().all(|t| t.guest.is_none()));
    }

    #[test]
    fn standalone_commentary_tab_navigates_with_pickers() {
        let mut rt = make_runtime();
        let at = Ref { book: 1, chapter: 1, verse: 1 };
        rt.state.new_tab(TabKind::Mhc { at, follow: false });
        rt.frame(1.0 / 60.0);

        rt.click("book-picker-btn");
        rt.frame(1.0 / 60.0);
        rt.click("pick-book-2"); // Exodus
        rt.frame(1.0 / 60.0);
        rt.click("chapter-picker-btn");
        rt.frame(1.0 / 60.0);
        rt.click("pick-ch-2-5");
        rt.frame(1.0 / 60.0);
        rt.click("study-next");
        rt.frame(1.0 / 60.0);
        assert!(matches!(
            rt.state.current_tab().kind,
            TabKind::Mhc { at, follow: false } if at.book == 2 && at.chapter == 6
        ));

        // An unpinned side pane gets the same bar, level with the passage's.
        rt.state.switch_tab(0);
        rt.state.open_beside(TabKind::Tsk { at, follow: false });
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("guest-header").is_none());
        let main = rt.presented("book-picker-btn").expect("main book picker").0;
        let side = rt.presented("book-picker-btn-guest").expect("side book picker").0;
        assert_eq!(main[1], side[1]);
        rt.click("book-picker-btn-guest");
        rt.frame(1.0 / 60.0);
        rt.click("pick-book-3"); // Leviticus
        rt.frame(1.0 / 60.0);
        assert!(matches!(
            rt.state.current_tab().guest.as_deref().map(|g| &g.kind),
            Some(TabKind::Tsk { at, follow: false }) if at.book == 3 && at.chapter == 1
        ));
    }

    #[test]
    fn right_click_on_a_selection_highlights_only_the_selected_words() {
        let mut rt = make_runtime();
        let tab_id = rt.state.current_tab().id;
        let (book, chapter, paragraphs) = {
            let ch = rt.state.current_tab().chapter.as_ref().expect("chapter loaded");
            (ch.book, ch.chapter, ch.paragraphs)
        };
        let key = format!("passage-text-{tab_id}-{book}-{chapter}-{paragraphs}");
        let r = rt.presented(&key).expect("passage text").0;

        // Drag across part of the first line, then right-click inside it.
        let y = r[1] + 12.0;
        rt.pointer_down(r[0] + 40.0, y);
        rt.pointer_move(r[0] + 120.0, y);
        rt.pointer_move(r[0] + 200.0, y);
        rt.pointer_up(r[0] + 200.0, y);
        rt.frame(1.0 / 60.0);
        rt.secondary_down(r[0] + 120.0, y);
        rt.secondary_up(r[0] + 120.0, y);
        rt.frame(1.0 / 60.0);

        let Overlay::VerseMenu { highlight_spans, .. } = &rt.state.overlay else {
            panic!("verse menu not open: {:?}", std::mem::discriminant(&rt.state.overlay));
        };
        assert!(!highlight_spans.is_empty(), "selection was not picked up");
        let ch = rt.state.current_tab().chapter.as_ref().unwrap();
        for &(verse, start, end) in highlight_spans {
            let body = ch.layout.verse_body.iter().find(|(v, _)| *v == verse).unwrap().1;
            let v_end = ch.layout.verse_end.iter().find(|(v, _)| *v == verse).unwrap().1;
            assert!(start < end, "empty span {start}..{end}");
            assert!(end - start < v_end - body, "span {start}..{end} covers all of verse {verse}");
        }

        // Nothing is highlighted yet, so there's nothing to Clear.
        let Overlay::VerseMenu { highlight_spans, selection_highlighted, .. } = &rt.state.overlay
        else {
            unreachable!()
        };
        assert!(!selection_highlighted, "fresh selection reported as highlighted");
        let spans = highlight_spans.clone();

        // Once those words are highlighted, the same selection can be cleared.
        rt.state.set_highlight_spans(book, chapter, &spans, Some("gold"));
        let verse = spans[0].0;
        rt.state.open_verse_menu(verse, [0.0, 0.0], spans.clone());
        let Overlay::VerseMenu { selection_highlighted, .. } = &rt.state.overlay else {
            panic!("verse menu not reopened");
        };
        assert!(selection_highlighted, "highlighted selection not reported");
        rt.state.set_highlight_spans(book, chapter, &spans, None);
    }

    #[test]
    fn side_passage_bar_lines_up_with_the_main_pane() {
        let mut rt = make_runtime();
        rt.state.open_beside(TabKind::Passage { at: Ref { book: 4, chapter: 31, verse: 1 } });
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);

        // No separate title row: the side pane's pickers share the main pane's row.
        assert!(rt.presented("guest-header").is_none());
        let main = rt.presented("book-picker-btn").expect("main book picker").0;
        let side = rt.presented("book-picker-btn-guest").expect("side book picker").0;
        assert_eq!(main[1], side[1], "main y {} vs side y {}", main[1], side[1]);

        // Its pane actions live in that bar and still work.
        let close = rt.presented("guest-close").expect("close in bar").0;
        assert!((close[1] - main[1]).abs() < main[3], "close button off the bar row");
        let (x, y) = rt.find("guest-move-tab").expect("Move to tab in bar");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tabs.len(), 2);
        assert!(matches!(
            rt.state.current_tab().kind,
            TabKind::Passage { at } if at.book == 4 && at.chapter == 31
        ));

        // A Library side pane also carries its actions in its own bar.
        let mut state = rt.state;
        let module = state.dict_modules.first().map(|m| m.id.clone()).unwrap_or_default();
        state.open_beside(TabKind::Library { module, headword: None });
        let mut rt = Runtime::new(state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("guest-header").is_none());
        assert!(rt.presented("guest-close").is_some());
        assert!(rt.presented("guest-move-tab").is_some());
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
    fn treasury_links_real_citations_in_john_1() {
        let mut state = AppState::init();
        state.persist = false;
        let at = Ref {
            book: 43,
            chapter: 1,
            verse: 1,
        };
        state.navigate_to(at, false);
        state.open_beside(TabKind::Tsk { at, follow: true });
        let mut rt = Runtime::new(state, views::view, (1600.0, 1000.0), Env::new(false, 1.0));
        rt.frame(0.0);

        assert!(rt.find("cite:43:39:1").is_none());
        assert!(rt.find("cite:43:9:5").is_some());
        assert!(rt.find("cite:43:11:25").is_some());
        rt.click("cite:43:20:28");
        assert_eq!(
            rt.state.active_ref(),
            Ref {
                book: 43,
                chapter: 20,
                verse: 28,
            },
        );
    }

    #[test]
    fn library_see_reference_opens_the_cited_entry() {
        let mut state = AppState::init();
        state.persist = false;
        let Some(db) = state.db.clone() else { return };
        let prayer = baruch_db::find_entry_index(&db, "Torrey", "Prayer")
            .unwrap()
            .expect("Torrey has a Prayer entry");
        state.open_beside(TabKind::Library {
            module: "Torrey".into(),
            headword: Some("Access to God".into()),
        });
        let mut rt = Runtime::new(state, views::view, (1600.0, 1000.0), Env::new(false, 1.0));
        rt.frame(0.0);

        let guest = rt.state.current_tab().guest.as_deref().expect("library pane");
        let body = guest.library.entry_body.as_deref().unwrap();
        assert!(body.contains("• See PRAYER\n"), "target line not collapsed: {body:?}");

        rt.click(&format!("entry:{prayer}"));
        let guest = rt.state.current_tab().guest.as_deref().unwrap();
        assert_eq!(guest.library.entry_headword.as_deref(), Some("Prayer"));
        assert_eq!(guest.library.entry_index, Some(prayer));
    }

    #[test]
    fn goto_and_search_do_not_offer_nonexistent_references() {
        let mut state = AppState::init();
        state.persist = false;
        let at = state.active_ref();
        let mut input = TextEdit::new("John 39");
        input.focused = true;
        state.overlay = Overlay::GotoDialog { input };
        let mut rt = Runtime::new(state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        assert_eq!(rt.state.active_ref(), at);
        assert!(matches!(rt.state.overlay, Overlay::GotoDialog { .. }));
        assert!(!on_key_capture(
            &mut rt.state,
            &KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    shift: true,
                    ..Mods::default()
                },
            },
            &mut Tx::default(),
        ));
        assert!(rt.state.current_tab().guest.is_none());

        rt.state.open_search_with_query("John 21:26", false);
        assert_eq!(rt.state.current_tab().search.goto_ref, None);
        rt.state.open_search_with_query("John 21:25", false);
        assert_eq!(
            rt.state.current_tab().search.goto_ref,
            Some(Ref {
                book: 43,
                chapter: 21,
                verse: 25,
            }),
        );
    }

    #[test]
    fn strongs_counts_are_counted_once_per_code() {
        let mut rt = make_runtime();
        let Some(db) = rt.state.db.clone() else {
            return;
        };
        let direct = baruch_db::strongs_occurrence_count(&db, "H430").unwrap();
        assert!(direct > 0);
        assert_eq!(rt.state.strongs_count("H430"), direct);
        assert_eq!(rt.state.strongs_counts.get("H430"), Some(&direct));
        // Case and padding reuse the same entry instead of scanning again.
        rt.state.strongs_counts.insert("H430".into(), direct + 1);
        assert_eq!(rt.state.strongs_count(" h430 "), direct + 1);
        assert_eq!(rt.state.strongs_counts.len(), 1);
    }

    #[test]
    fn word_lookup_shows_strongs_only_on_the_tagged_word() {
        let mut rt = make_runtime();
        if rt.state.db.is_none() {
            return;
        }
        rt.state.navigate_to(Ref { book: 6, chapter: 1, verse: 16 }, false);
        let mut lookup = |word: &str| {
            let ch = rt.state.reading_pane().chapter.as_ref().unwrap();
            let verse_16 = ch.layout.verse_body.iter().find(|(v, _)| *v == 16).unwrap().1;
            let idx = ch
                .layout
                .words
                .iter()
                .position(|w| w.span.start >= verse_16 && layout::word_surface(&ch.layout.text, w.span) == word)
                .unwrap();
            rt.state.close_overlay();
            rt.state.open_word_lookup(idx, None);
            match &rt.state.overlay {
                state::Overlay::WordLookup(wl) => {
                    assert_eq!(wl.word, word);
                    wl.sources.iter().map(|src| src.id.clone()).collect::<Vec<_>>()
                }
                _ => panic!("no word lookup for {word}"),
            }
        };
        assert_eq!(lookup("commandest").first().map(String::as_str), Some("strongs"));
        assert!(!lookup("All").iter().any(|id| id == "strongs"));
    }

    #[test]
    fn word_and_verse_popovers_work_in_a_passage_beside_search() {
        let mut rt = make_runtime();
        rt.state.open_in_current_or_new_tab(TabKind::Search);
        let at = Ref { book: 40, chapter: 18, verse: 17 };
        rt.state.open_beside(TabKind::Passage { at });
        assert!(rt.state.current_tab().chapter.is_none(), "Search tab has no chapter");

        // A click in the side passage reads that pane's chapter.
        rt.state.reading_guest = true;
        let guest_ch = rt.state.current_tab().guest.as_ref().unwrap().chapter.as_ref().unwrap();
        let first_word = layout::word_surface(&guest_ch.layout.text, guest_ch.layout.words[0].span);
        rt.state.open_word_lookup(0, None);
        match &rt.state.overlay {
            state::Overlay::WordLookup(wl) => assert_eq!(wl.word, first_word),
            _ => panic!("no word lookup opened"),
        }
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("word-lookup-popover").is_some());

        rt.state.close_overlay();
        rt.state.open_verse_menu(17, [200.0, 200.0], Vec::new());
        match &rt.state.overlay {
            state::Overlay::VerseMenu { at: menu_at, .. } => assert_eq!(*menu_at, at),
            _ => panic!("no verse menu opened"),
        }
    }

    #[test]
    fn resource_menu_stacks_on_the_word_lookup() {
        let mut rt = make_runtime();
        rt.state.open_word_lookup(0, None);
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("word-lookup-popover").is_some());

        // Right-click a source: the menu opens and the lookup stays.
        let (x, y) = rt.find("wl-src-0").expect("word lookup source");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(2.0 / 60.0);
        assert!(rt.state.resource_menu.is_some(), "resource menu should open");
        assert!(matches!(rt.state.overlay, Overlay::WordLookup(_)));
        assert!(rt.presented("resource-menu").is_some());
        assert!(rt.presented("word-lookup-popover").is_some());

        // Escape closes only the menu.
        let esc = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        assert!(on_key_capture(&mut rt.state, &esc, &mut rune::Tx::default()));
        assert!(rt.state.resource_menu.is_none());
        assert!(matches!(rt.state.overlay, Overlay::WordLookup(_)));
        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("resource-menu").is_none());
        assert!(rt.presented("word-lookup-popover").is_some());

        // So does clicking outside it.
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(4.0 / 60.0);
        assert!(rt.state.resource_menu.is_some());
        rt.pointer_down(5.0, 5.0);
        rt.pointer_up(5.0, 5.0);
        rt.frame(5.0 / 60.0);
        assert!(rt.state.resource_menu.is_none());
        assert!(matches!(rt.state.overlay, Overlay::WordLookup(_)));

        // Its items are left-aligned rows; "Open beside" opens the resource and
        // closes both popups.
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(6.0 / 60.0);
        let (menu, _) = rt.presented("resource-menu").expect("resource menu");
        let (item, _) = rt.presented("rm-beside").expect("Open beside row");
        assert!(item[0] - menu[0] < 12.0, "row starts at the menu's left edge");
        assert!(item[2] > menu[2] * 0.8, "row spans the menu");
        let (bx, by) = rt.find("rm-beside").unwrap();
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.frame(7.0 / 60.0);
        assert!(rt.state.resource_menu.is_none());
        assert!(matches!(rt.state.overlay, Overlay::None));
        assert!(matches!(
            rt.state.current_tab().guest.as_deref().map(|g| &g.kind),
            Some(TabKind::Library { .. })
        ));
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

        // Strong's results break down by book and page past the first 200.
        rt.state.open_search_with_query("G3962", true);
        let st = &rt.state.current_tab().guest.as_ref().unwrap().search;
        assert!(st.by_book.len() > 1, "expected per-book chips for G3962");
        assert_eq!(st.total, st.strongs_total as i64);
        assert!(st.strongs_total > state::STRONGS_PAGE, "G3962 exceeds one page");
        assert_eq!(st.strongs_hits.len(), state::STRONGS_PAGE);
        rt.state.load_more_search(true);
        let st = &rt.state.current_tab().guest.as_ref().unwrap().search;
        assert_eq!(st.strongs_hits.len(), st.strongs_total, "Show more loads the rest");
        let keys: Vec<_> = st.strongs_hits.iter().map(|o| (o.book, o.chapter, o.verse)).collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]), "pages are ordered without repeats");
        let john = st.by_book.iter().find(|b| b.book == 43).expect("John chip").count;
        let all = st.total;
        rt.state.current_tab_mut().guest.as_deref_mut().unwrap().search.book_chip = Some(43);
        rt.state.run_search(true);
        let st = &rt.state.current_tab().guest.as_ref().unwrap().search;
        assert_eq!(st.strongs_total as i64, john);
        assert_eq!(st.total, all, "the All chip still counts every book");
        assert!(st.strongs_hits.iter().all(|o| o.book == 43));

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
        for key in [
            "book-picker-btn",
            "chapter-picker-btn",
            "launch-search",
            "launch-mhc",
            "launch-word-study",
            "launch-bookmarks",
            "launch-notes",
            "launch-open",
        ] {
            assert!(rt3.presented(key).is_some(), "launcher card {key} missing");
        }

        // Picking a book/chapter on a blank tab stages it; Open fills the tab.
        rt3.state.pick_ref(false, Ref { book: 19, chapter: 23, verse: 1 });
        assert!(rt3.state.current_tab().kind.is_blank());
        assert!(matches!(rt3.state.overlay, Overlay::None));
        assert_eq!(rt3.state.active_ref().book, 19);
        assert_eq!(rt3.state.active_ref().chapter, 23);
        rt3.state.open_launch_ref();
        assert!(matches!(
            rt3.state.current_tab().kind,
            TabKind::Passage { at } if at.book == 19 && at.chapter == 23
        ));
        assert!(rt3.state.current_tab().launch_ref.is_none());

        // Off a blank tab, picking still navigates immediately.
        rt3.state.pick_ref(false, Ref { book: 43, chapter: 3, verse: 1 });
        assert!(matches!(
            rt3.state.current_tab().kind,
            TabKind::Passage { at } if at.book == 43 && at.chapter == 3
        ));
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
            html_url: "https://github.com/timjonez/baruch/releases/tag/v0.2.0".into(),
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

    #[test]
    fn analytics_consent_dialog_records_the_answer() {
        let mut rt = make_runtime();
        rt.state.persist = false;
        assert_eq!(rt.state.config.analytics, None);

        rt.state.overlay = Overlay::AnalyticsConsent;
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("analytics-consent-dialog").is_some());
        let (x, y) = rt.find("analytics-accept").expect("Share Stats button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.config.analytics, Some(true));
        assert!(matches!(rt.state.overlay, Overlay::None));

        rt.state.config.analytics = None;
        rt.state.overlay = Overlay::AnalyticsConsent;
        rt.invalidate();
        rt.frame(3.0 / 60.0);
        let (x, y) = rt.find("analytics-decline").expect("No Thanks button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(4.0 / 60.0);
        assert_eq!(rt.state.config.analytics, Some(false));

        // Escape without answering counts as no.
        rt.state.config.analytics = None;
        rt.state.overlay = Overlay::AnalyticsConsent;
        assert!(on_key_capture(
            &mut rt.state,
            &KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            },
            &mut rune::Tx::default()
        ));
        assert_eq!(rt.state.config.analytics, Some(false));
        assert!(matches!(rt.state.overlay, Overlay::None));
    }

    #[test]
    fn tab_drag_handles_variable_widths_slop_and_clamping() {
        use state::{TAB_BAR_GAP, TAB_DRAG_SLOP, TabDrag};

        // Wide tab (200pt) beside narrow tab (60pt): wide tab must still swap past narrow tab.
        let rects = vec![[10.0, 200.0], [214.0, 60.0]];
        let mut drag = TabDrag::new(0, rects.clone());
        assert!(!drag.update(TAB_DRAG_SLOP - 0.5));
        assert!(!drag.active);
        assert_eq!(drag.shift(0), 0.0);
        assert_eq!(drag.shift(1), 0.0);

        // Moving 40pt right passes the midpoint of slot 1 (at +32pt) and clamps at +64pt.
        assert!(drag.update(40.0));
        assert!(drag.active);
        assert_eq!(drag.to, 1);
        assert_eq!(drag.shift(0), 40.0);
        assert_eq!(drag.shift(1), -(200.0 + TAB_BAR_GAP));

        // Excess drag right clamps to the strip's right edge.
        assert!(drag.update(500.0));
        assert_eq!(drag.dx, 60.0 + TAB_BAR_GAP);
        assert_eq!(drag.to, 1);

        // Excess drag left clamps to the strip's left edge.
        assert!(drag.update(-500.0));
        assert_eq!(drag.dx, 0.0);
        assert_eq!(drag.to, 0);
        assert_eq!(drag.shift(1), 0.0);

        // Reverse: narrow tab (60pt) dragged left from slot 1 past wide tab (200pt).
        let mut drag_left = TabDrag::new(1, rects);
        assert!(drag_left.update(-150.0));
        assert_eq!(drag_left.to, 0);
        assert_eq!(drag_left.shift(0), 60.0 + TAB_BAR_GAP);
    }

    #[test]
    fn dragging_tabs_reorders_them_and_preserves_click_and_close() {
        let mut rt = make_runtime();
        rt.state.new_tab(TabKind::Search);
        rt.state.new_tab(TabKind::Bookmarks);
        assert_eq!(rt.state.tabs.len(), 3);
        let id0 = rt.state.tabs[0].id;
        let id1 = rt.state.tabs[1].id;
        let id2 = rt.state.tabs[2].id;
        rt.state.switch_tab(0);

        let mut rt = Runtime::new(rt.state, views::view, (1220.0, 820.0), Env::new(false, 1.0));
        rt.frame(0.0);

        // Simple click on tab 1 switches without reordering.
        let (x1, y1) = rt.find(&format!("tab-{id1}")).expect("tab 1");
        rt.pointer_down(x1, y1);
        rt.pointer_up(x1, y1);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_tab, 1);
        assert_eq!(
            rt.state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![id0, id1, id2]
        );

        // Drag tab 0 past tab 2 to the end of the strip.
        let (x0, y0) = rt.find(&format!("tab-{id0}")).expect("tab 0");
        let (r2, _) = rt.presented(&format!("tab-{id2}")).expect("tab 2 rect");
        rt.pointer_down(x0, y0);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.active_tab, 0, "mousedown selects dragged tab");

        let drop_x = r2[0] + r2[2] + 40.0;
        rt.pointer_move(drop_x, y0);
        rt.frame(3.0 / 60.0);
        assert!(
            rt.state.tab_drag.as_ref().is_some_and(|td| td.active && td.to == 2),
            "drag should target last slot: {:?}",
            rt.state.tab_drag
        );

        rt.pointer_up(drop_x, y0);
        rt.frame(4.0 / 60.0);
        assert!(rt.state.tab_drag.is_none());
        assert_eq!(
            rt.state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![id1, id2, id0]
        );
        assert_eq!(rt.state.active_tab, 2, "dragged tab stays active in its new slot");

        // Drag the last tab (id0) back to the first slot.
        rt.frame(1.0); // settle layout animations
        let (x_last, y_last) = rt.find(&format!("tab-{id0}")).expect("moved tab");
        let (r_first, _) = rt.presented(&format!("tab-{id1}")).expect("first tab rect");
        rt.pointer_down(x_last, y_last);
        rt.pointer_move(r_first[0] - 20.0, y_last);
        rt.frame(1.0 + 1.0 / 60.0);
        rt.pointer_up(r_first[0] - 20.0, y_last);
        rt.frame(1.0 + 2.0 / 60.0);
        assert_eq!(
            rt.state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![id0, id1, id2]
        );
        assert_eq!(rt.state.active_tab, 0);

        // Cancelled drag leaves order unchanged.
        rt.frame(2.0);
        let (x0, y0) = rt.find(&format!("tab-{id0}")).expect("tab 0");
        rt.pointer_down(x0, y0);
        rt.pointer_move(x0 + 150.0, y0);
        rt.frame(2.0 + 1.0 / 60.0);
        assert!(rt.state.finish_tab_drag(true));
        assert_eq!(
            rt.state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![id0, id1, id2]
        );

        // Clicking the close button still closes the tab cleanly.
        let (cx, cy) = rt.find(&format!("tab-close-{id1}")).expect("tab 1 close");
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(3.0);
        assert_eq!(
            rt.state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![id0, id2]
        );
    }
}
