//! Passage Structure driven through the real view: menus, clicks and keys.

use crate::nav::Ref;
use crate::state::{AppState, Overlay, Tab};
use crate::structure::Relation;
use crate::user_db;
use crate::views;
use crate::workspace::TabKind;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

/// Each test uses its own chapter, since tests share one user database.
fn runtime_at(at: Ref, size: (f32, f32)) -> Runtime<AppState> {
    let mut state = AppState::init();
    state.persist = false;
    if let Some(udb) = &state.user_db {
        user_db::delete_structure(udb, at.book, at.chapter).unwrap();
    }
    state.navigate_to(at, false);
    let mut rt = Runtime::new(state, views::view, size, Env::new(false, 1.0));
    rt.frame(0.0);
    rt
}

fn guest(s: &AppState) -> &Tab {
    s.current_tab()
        .guest
        .as_deref()
        .expect("structure beside the passage")
}

fn open_from_verse_menu(rt: &mut Runtime<AppState>, verse: u8) {
    rt.update(move |s, _| s.open_verse_menu(verse, [300.0, 300.0], Vec::new()));
    rt.frame(1.0 / 60.0);
    assert!(matches!(rt.state.overlay, Overlay::VerseMenu { .. }));
    rt.click("vm-structure");
    rt.frame(1.0 / 60.0);
}

fn key(rt: &mut Runtime<AppState>, key: Key, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
}

fn saved(rt: &Runtime<AppState>, at: Ref) -> Option<crate::structure::Doc> {
    let udb = rt.state.user_db.as_ref().unwrap();
    let count = guest(&rt.state).structure.words.len();
    user_db::get_structure(udb, at.book, at.chapter, count).unwrap()
}

#[test]
fn verse_menu_opens_structure_beside_the_passage_at_that_verse() {
    let at = Ref {
        book: 45,
        chapter: 5,
        verse: 1,
    };
    let mut rt = runtime_at(at, (1220.0, 820.0));
    open_from_verse_menu(&mut rt, 8);

    let pane = guest(&rt.state);
    assert_eq!(
        pane.kind,
        TabKind::Structure {
            at: Ref { verse: 8, ..at }
        }
    );
    let st = &pane.structure;
    assert_eq!(st.loaded, Some((45, 5)));
    assert_eq!(st.words[st.cursor].verse, 8);
    assert_eq!(st.words[st.cursor].text, "But");
    assert!(!st.saved);
    assert!(rt.presented(&format!("st-pane-{}", pane.id)).is_some());
    assert!(rt.presented("st-bar-guest").is_some());
}

#[test]
fn clicking_a_word_twice_breaks_the_line_and_saves_it() {
    let at = Ref {
        book: 45,
        chapter: 6,
        verse: 1,
    };
    let mut rt = runtime_at(at, (1220.0, 820.0));
    open_from_verse_menu(&mut rt, 1);
    let id = guest(&rt.state).id;
    let lines = guest(&rt.state).structure.doc.lines.len();

    let word = format!("st-w-{id}-3");
    rt.click(&word);
    assert_eq!(guest(&rt.state).structure.cursor, 3);
    assert_eq!(
        guest(&rt.state).structure.doc.lines.len(),
        lines,
        "first click only moves"
    );
    rt.click(&word);

    let st = &guest(&rt.state).structure;
    assert_eq!(st.doc.lines.len(), lines + 1);
    assert!(st.doc.lines.iter().any(|l| l.start == 3));
    assert!(st.saved);
    assert_eq!(saved(&rt, at).as_ref(), Some(&st.doc));
}

#[test]
fn keys_indent_label_join_and_undo_the_selected_line() {
    let at = Ref {
        book: 45,
        chapter: 7,
        verse: 1,
    };
    let mut rt = runtime_at(at, (1220.0, 820.0));
    open_from_verse_menu(&mut rt, 1);
    let id = guest(&rt.state).id;

    // A click inside the pane gives it the keyboard.
    rt.click(&format!("st-w-{id}-0"));
    key(&mut rt, Key::Down, false);
    let line = guest(&rt.state).structure.selected_line();
    assert_eq!(line, 1);
    let indent = guest(&rt.state).structure.doc.lines[1].indent;

    key(&mut rt, Key::Tab, false);
    assert_eq!(guest(&rt.state).structure.doc.lines[1].indent, indent + 1);
    key(&mut rt, Key::Tab, true);
    assert_eq!(guest(&rt.state).structure.doc.lines[1].indent, indent);

    key(&mut rt, Key::Text("6".into()), false);
    assert_eq!(
        guest(&rt.state).structure.doc.lines[1].label,
        Some(Relation::Time)
    );
    assert_eq!(saved(&rt, at).unwrap().lines[1].label, Some(Relation::Time));

    let lines = guest(&rt.state).structure.doc.lines.len();
    key(&mut rt, Key::Backspace, false);
    assert_eq!(guest(&rt.state).structure.doc.lines.len(), lines - 1);

    // Undo the join, then the label: back to the untouched draft, so nothing stays saved.
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(guest(&rt.state).structure.doc.lines.len(), lines);
    for _ in 0..3 {
        rt.key(KeyEvent {
            key: Key::Command('z'),
            mods: Mods {
                cmd: true,
                ctrl: true,
                ..Mods::default()
            },
        });
        rt.frame(1.0 / 60.0);
    }
    assert!(!guest(&rt.state).structure.saved);
    assert!(saved(&rt, at).is_none());
}

#[test]
fn a_saved_layout_returns_when_the_chapter_is_opened_again() {
    let at = Ref {
        book: 45,
        chapter: 8,
        verse: 1,
    };
    let mut rt = runtime_at(at, (1220.0, 820.0));
    open_from_verse_menu(&mut rt, 1);
    rt.update(|s, _| {
        s.structure_indent(true, 1);
        s.structure_label(true, Some(Relation::Reason));
    });
    let edited = guest(&rt.state).structure.doc.clone();
    rt.update(|s, _| s.close_guest());
    rt.frame(1.0 / 60.0);

    open_from_verse_menu(&mut rt, 1);
    let st = &guest(&rt.state).structure;
    assert!(st.saved);
    assert_eq!(st.doc, edited);
}

#[test]
fn redraft_asks_before_replacing_saved_edits() {
    let at = Ref {
        book: 45,
        chapter: 9,
        verse: 1,
    };
    let mut rt = runtime_at(at, (1220.0, 820.0));
    open_from_verse_menu(&mut rt, 1);
    rt.update(|s, _| {
        s.structure_indent(true, 2);
    });
    let edited = guest(&rt.state).structure.doc.clone();

    rt.click("st-redraft-1");
    assert!(guest(&rt.state).structure.confirm_redraft);
    assert_eq!(
        guest(&rt.state).structure.doc,
        edited,
        "first press only asks"
    );

    rt.click("st-redraft-1");
    let st = &guest(&rt.state).structure;
    assert!(!st.confirm_redraft);
    assert!(!st.saved);
    assert_ne!(st.doc, edited);
    assert!(saved(&rt, at).is_none());
}

#[test]
fn chapter_arrows_move_the_pane_and_load_that_chapters_words() {
    let at = Ref {
        book: 45,
        chapter: 10,
        verse: 1,
    };
    let mut rt = runtime_at(at, (1220.0, 820.0));
    open_from_verse_menu(&mut rt, 1);
    rt.click("st-step-next-1");
    let pane = guest(&rt.state);
    assert_eq!(pane.kind.at().map(|r| r.chapter), Some(11));
    assert_eq!(pane.structure.loaded, Some((45, 11)));
    assert_eq!(pane.title(&rt.state.books), "Structure · Romans 11");
    // The passage beside it stays where it was.
    assert_eq!(
        rt.state.current_tab().kind.at().map(|r| r.chapter),
        Some(10)
    );
}

#[test]
fn poetry_books_open_as_poetry_and_mode_switch_redrafts() {
    let at = Ref {
        book: 19,
        chapter: 23,
        verse: 1,
    };
    let mut rt = runtime_at(at, (1220.0, 820.0));
    open_from_verse_menu(&mut rt, 1);
    assert_eq!(
        guest(&rt.state).structure.doc.mode,
        crate::structure::Mode::Poetry
    );
    rt.click("st-mode-prose-1");
    assert_eq!(
        guest(&rt.state).structure.doc.mode,
        crate::structure::Mode::Prose
    );
    rt.update(|s, _| {
        s.structure_undo(true);
    });
    assert_eq!(
        guest(&rt.state).structure.doc.mode,
        crate::structure::Mode::Poetry
    );
}

#[test]
fn a_narrow_window_opens_structure_as_its_own_tab() {
    let at = Ref {
        book: 45,
        chapter: 12,
        verse: 1,
    };
    let mut rt = runtime_at(at, (380.0, 760.0));
    open_from_verse_menu(&mut rt, 1);
    let tab = rt.state.current_tab();
    assert!(matches!(tab.kind, TabKind::Structure { .. }));
    assert!(tab.guest.is_none());
    assert!(rt.presented(&format!("st-pane-{}", tab.id)).is_some());
    // The toolbar wraps inside the window instead of overflowing it.
    let tools = rt.presented("st-tools-0").expect("toolbar").0;
    assert!(tools[0] + tools[2] <= 380.5, "toolbar overflows: {tools:?}");
}
