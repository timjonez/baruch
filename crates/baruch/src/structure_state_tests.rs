use super::*;
use baruch_db::Verse;

const ROMANS_5: &[(u8, &str)] = &[
    (1, "Therefore being justified by faith, we have peace with God through our Lord Jesus Christ:"),
    (2, "By whom also we have access by faith into this grace wherein we stand, and rejoice in hope of the glory of God."),
    (8, "But God commendeth his love toward us, in that, while we were yet sinners, Christ died for us."),
];

/// A pane already loaded with three verses of Romans 5, as `load` would leave it.
fn pane() -> StructureState {
    let verses: Vec<Verse> = ROMANS_5
        .iter()
        .map(|(v, t)| Verse {
            book: 45,
            chapter: 5,
            verse: *v,
            text: (*t).into(),
            para_break: false,
        })
        .collect();
    let words = structure::chapter_words(&verses);
    let mut st = StructureState {
        doc: structure::suggest(&words, Mode::Prose),
        connectives: connective_table(&words),
        words,
        loaded: Some((45, 5)),
        ..StructureState::default()
    };
    st.cursor = 0;
    st
}

#[test]
fn arrows_move_between_line_starts_and_stop_at_the_ends() {
    let mut st = pane();
    assert!(!st.move_line(-1));
    assert!(st.move_line(1));
    assert_eq!(st.selected_line(), 1);
    assert_eq!(st.cursor, st.doc.lines[1].start);
    for _ in 0..20 {
        st.move_line(1);
    }
    assert_eq!(st.selected_line(), st.doc.lines.len() - 1);
}

#[test]
fn word_moves_cross_line_ends_and_stay_in_the_chapter() {
    let mut st = pane();
    let end_of_first = st.doc.line_words(0, st.words.len()).end;
    st.cursor = end_of_first - 1;
    assert!(st.move_word(1));
    assert_eq!(st.selected_line(), 1);
    st.cursor = st.words.len() - 1;
    assert!(!st.move_word(1));
    st.cursor = 0;
    assert!(!st.move_word(-1));
}

#[test]
fn breaking_at_the_cursor_selects_the_new_line_and_can_be_undone() {
    let mut st = pane();
    let before = st.doc.clone();
    st.cursor = 4;
    assert!(st.break_at_cursor());
    assert_eq!(st.selected_line(), 1);
    assert_eq!(st.doc.lines[1].start, 4);
    assert!(st.differs_from_draft());

    assert!(st.undo());
    assert_eq!(st.doc, before);
    assert!(!st.differs_from_draft());
    assert!(st.redo());
    assert_eq!(st.doc.lines[1].start, 4);
}

#[test]
fn breaking_at_a_line_start_changes_nothing_and_records_no_undo() {
    let mut st = pane();
    st.cursor = st.doc.lines[1].start;
    assert!(!st.break_at_cursor());
    assert!(!st.undo());
}

#[test]
fn joining_moves_the_lines_words_up_and_keeps_the_cursor() {
    let mut st = pane();
    let lines = st.doc.lines.len();
    st.cursor = st.doc.lines[1].start + 1;
    let cursor = st.cursor;
    assert!(st.join_selected());
    assert_eq!(st.doc.lines.len(), lines - 1);
    assert_eq!(st.cursor, cursor);
    assert_eq!(st.selected_line(), 0);
}

#[test]
fn indent_and_label_edit_the_selected_line() {
    let mut st = pane();
    st.cursor = st.doc.lines[2].start;
    let indent = st.doc.lines[2].indent;
    assert!(st.indent_selected(1));
    assert_eq!(st.doc.lines[2].indent, indent + 1);
    assert!(st.label_selected(Some(Relation::Time)));
    assert_eq!(st.doc.lines[2].label, Some(Relation::Time));
    assert!(st.label_selected(Some(Relation::Time)));
    assert_eq!(st.doc.lines[2].label, None);
}

#[test]
fn redrafting_in_poetry_mode_switches_mode_and_is_undoable() {
    let mut st = pane();
    let prose = st.doc.clone();
    assert!(st.redraft(Mode::Poetry));
    assert_eq!(st.doc.mode, Mode::Poetry);
    assert!(st.undo());
    assert_eq!(st.doc, prose);
}

#[test]
fn an_edit_cancels_a_pending_redraft_confirmation() {
    let mut st = pane();
    st.confirm_redraft = true;
    st.cursor = 3;
    st.break_at_cursor();
    assert!(!st.confirm_redraft);
}

#[test]
fn connective_table_marks_clause_openers_only() {
    let st = pane();
    let marked: Vec<&str> = st
        .connectives
        .iter()
        .enumerate()
        .filter(|(_, r)| r.is_some())
        .map(|(i, _)| st.words[i].text.as_str())
        .collect();
    assert_eq!(marked, ["Therefore", "By", "But", "in", "that,", "while"]);
}

#[test]
fn line_keys_are_unique_per_pane_and_line() {
    assert_ne!(line_key(1, 2), line_key(2, 1));
    assert_ne!(line_key(1, 2), line_key(1, 3));
}
