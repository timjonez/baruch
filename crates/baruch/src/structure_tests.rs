use super::*;

fn verse(n: u8, text: &str) -> Verse {
    Verse {
        book: 45,
        chapter: 5,
        verse: n,
        text: text.into(),
        para_break: false,
    }
}

fn words_of(verses: &[(u8, &str)]) -> Vec<Word> {
    let vs: Vec<Verse> = verses.iter().map(|(n, t)| verse(*n, t)).collect();
    chapter_words(&vs)
}

/// Each line's text, indented with two spaces per level and prefixed by its label.
fn render(words: &[Word], doc: &Doc) -> Vec<String> {
    (0..doc.lines.len())
        .map(|i| {
            let line = doc.lines[i];
            let text: Vec<&str> = doc
                .line_words(i, words.len())
                .map(|w| words[w].text.as_str())
                .collect();
            let label = line
                .label
                .map(|l| format!("[{}] ", l.label()))
                .unwrap_or_default();
            format!(
                "{}{label}{}",
                "  ".repeat(line.indent as usize),
                text.join(" ")
            )
        })
        .collect()
}

const ROMANS_5_1: &str =
    "Therefore being justified by faith, we have peace with God through our Lord Jesus Christ:";
const ROMANS_5_8: &str =
    "But God commendeth his love toward us, in that, while we were yet sinners, Christ died for us.";
const PSALM_23_1: &str = "<<A Psalm of David.>> The LORD [is] my shepherd; I shall not want.";
const PSALM_23_2: &str = "He maketh me to lie down in green pastures: he leadeth me beside the still waters. {green...: Heb. pastures of tender grass} {still...: Heb. waters of quietness}";

// --- words -----------------------------------------------------------------

#[test]
fn words_drop_translator_notes_and_brackets() {
    let words = words_of(&[(1, PSALM_23_2)]);
    let text: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(text.last(), Some(&"waters."));
    assert!(!text.iter().any(|t| t.contains('{') || t.contains("Heb.")));
}

#[test]
fn supplied_words_are_italic_without_brackets() {
    let words = words_of(&[(1, PSALM_23_1)]);
    let is = words
        .iter()
        .find(|w| w.text == "is")
        .expect("supplied word");
    assert!(is.italic);
    assert!(!words
        .iter()
        .any(|w| w.text.contains('[') || w.text.contains(']')));
    assert!(!words.iter().find(|w| w.text == "shepherd;").unwrap().italic);
}

#[test]
fn psalm_titles_are_marked_and_unwrapped() {
    let words = words_of(&[(1, PSALM_23_1)]);
    let title: Vec<&str> = words
        .iter()
        .filter(|w| w.title)
        .map(|w| w.text.as_str())
        .collect();
    assert_eq!(title, ["A", "Psalm", "of", "David."]);
    assert_eq!(words[4].text, "The");
    assert!(!words[4].title);
}

#[test]
fn closing_subscription_with_nested_brackets_is_a_title() {
    let words = words_of(&[(
        27,
        "To God only wise, [be] glory through Jesus Christ for ever. Amen. <<[Written to the Romans from Corinthus, [and sent] by Phebe.]>>",
    )]);
    let first_title = words.iter().position(|w| w.title).unwrap();
    assert_eq!(words[first_title].text, "Written");
    assert!(words[first_title..].iter().all(|w| w.title));
    assert!(
        words
            .iter()
            .find(|w| w.text == "sent]" || w.text == "sent")
            .unwrap()
            .italic
    );
}

// --- connecting words ---------------------------------------------------------

#[test]
fn connectives_are_found_only_where_a_clause_opens() {
    let words = words_of(&[(
        1,
        "He restoreth my soul: he leadeth me in the paths of righteousness for his name's sake.",
    )]);
    // "for his name's sake" is a preposition mid-clause, not "for" = because.
    assert!(connective_words(&words).is_empty());

    let words = words_of(&[(8, ROMANS_5_8)]);
    let found: Vec<(&str, Relation)> = connective_words(&words)
        .into_iter()
        .map(|(i, r)| (words[i].text.as_str(), r))
        .collect();
    assert_eq!(
        found,
        [
            ("But", Relation::Contrast),
            ("in", Relation::Reason),
            ("that,", Relation::Reason),
            ("while", Relation::Time),
        ]
    );
}

#[test]
fn longer_phrases_win_over_their_first_word() {
    let words = words_of(&[(1, "I will do it, so that ye may know.")]);
    let found = connective_words(&words);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|(_, r)| *r == Relation::Purpose));
}

#[test]
fn a_comma_inside_a_phrase_breaks_the_phrase() {
    // "even, so" is not "even so".
    let words = words_of(&[(1, "Thou art righteous, even, so be it.")]);
    let found = connective_words(&words);
    assert!(found.iter().all(|(i, _)| words[*i].text != "even,"));
}

// --- drafting ---------------------------------------------------------------

#[test]
fn prose_breaks_at_verses_and_clause_ends() {
    let words = words_of(&[(1, ROMANS_5_1), (2, "By whom also we have access by faith into this grace wherein we stand, and rejoice in hope of the glory of God.")]);
    let doc = suggest(&words, Mode::Prose);
    assert_eq!(
        render(&words, &doc),
        [
            "[Result] Therefore being justified by faith, we have peace with God through our Lord Jesus Christ:",
            "  [Means] By whom also we have access by faith into this grace wherein we stand,",
            "and rejoice in hope of the glory of God.",
        ]
    );
}

#[test]
fn prose_indents_dependent_clauses_and_keeps_short_ones_joined() {
    let words = words_of(&[(8, ROMANS_5_8)]);
    let doc = suggest(&words, Mode::Prose);
    assert_eq!(
        render(&words, &doc),
        [
            "[Contrast] But God commendeth his love toward us,",
            "  [Reason] in that, while we were yet sinners, Christ died for us.",
        ]
    );
}

#[test]
fn poetry_breaks_each_verse_at_its_colon_and_indents_the_second_half() {
    let words = words_of(&[(1, PSALM_23_1), (2, PSALM_23_2)]);
    let doc = suggest(&words, Mode::Poetry);
    assert_eq!(
        render(&words, &doc),
        [
            "A Psalm of David.",
            "The LORD is my shepherd;",
            "  I shall not want.",
            "He maketh me to lie down in green pastures:",
            "  he leadeth me beside the still waters.",
        ]
    );
    assert!(doc.lines.iter().all(|l| l.label.is_none()));
}

#[test]
fn drafts_start_at_zero_and_increase() {
    let words = words_of(&[(1, ROMANS_5_1), (8, ROMANS_5_8), (9, PSALM_23_1)]);
    for mode in [Mode::Prose, Mode::Poetry] {
        let doc = suggest(&words, mode);
        assert_eq!(doc.lines[0].start, 0);
        assert!(doc.lines.windows(2).all(|w| w[0].start < w[1].start));
        assert!(doc.lines.iter().all(|l| l.start < words.len()));
    }
}

#[test]
fn empty_chapter_drafts_no_lines() {
    assert!(suggest(&[], Mode::Prose).lines.is_empty());
}

#[test]
fn poetry_is_the_default_for_poetic_books() {
    assert_eq!(Mode::default_for_book(19), Mode::Poetry);
    assert_eq!(Mode::default_for_book(20), Mode::Poetry);
    assert_eq!(Mode::default_for_book(45), Mode::Prose);
    assert_eq!(Mode::default_for_book(21), Mode::Prose);
}

// --- editing ----------------------------------------------------------------

fn three_lines() -> (Vec<Word>, Doc) {
    let words = words_of(&[(1, ROMANS_5_1), (8, ROMANS_5_8)]);
    let doc = suggest(&words, Mode::Prose);
    (words, doc)
}

#[test]
fn split_starts_a_new_line_at_the_word_with_its_parents_indent() {
    let (words, mut doc) = three_lines();
    let before = doc.lines.len();
    doc.lines[0].indent = 2;
    let at = 4; // "faith,"
    let new = doc.split_at(at, words.len()).unwrap();
    assert_eq!(new, 1);
    assert_eq!(doc.lines.len(), before + 1);
    assert_eq!(
        doc.lines[1],
        Line {
            start: at,
            indent: 2,
            label: None
        }
    );
    assert_eq!(words[doc.line_words(0, words.len()).end - 1].text, "by");
}

#[test]
fn split_at_an_existing_line_start_or_the_first_word_does_nothing() {
    let (words, mut doc) = three_lines();
    let start = doc.lines[1].start;
    assert_eq!(doc.split_at(start, words.len()), None);
    assert_eq!(doc.split_at(0, words.len()), None);
    assert_eq!(doc.split_at(words.len(), words.len()), None);
}

#[test]
fn join_folds_a_line_into_the_one_above() {
    let (words, mut doc) = three_lines();
    let second_end = doc.line_words(1, words.len()).end;
    assert_eq!(doc.join_with_previous(1), Some(0));
    assert_eq!(doc.line_words(0, words.len()), 0..second_end);
    assert_eq!(doc.join_with_previous(0), None);
}

#[test]
fn indent_stays_within_bounds() {
    let (_, mut doc) = three_lines();
    doc.lines[0].indent = 0;
    assert!(!doc.shift_indent(0, -1));
    for _ in 0..20 {
        doc.shift_indent(0, 1);
    }
    assert_eq!(doc.lines[0].indent, MAX_INDENT);
    assert!(!doc.shift_indent(99, 1));
}

#[test]
fn choosing_a_lines_current_label_clears_it() {
    let (_, mut doc) = three_lines();
    doc.lines[0].label = None;
    assert!(doc.toggle_label(0, Some(Relation::Reason)));
    assert_eq!(doc.lines[0].label, Some(Relation::Reason));
    assert!(doc.toggle_label(0, Some(Relation::Reason)));
    assert_eq!(doc.lines[0].label, None);
}

#[test]
fn line_of_word_finds_the_holding_line() {
    let (words, doc) = three_lines();
    for idx in 0..doc.lines.len() {
        for w in doc.line_words(idx, words.len()) {
            assert_eq!(doc.line_of_word(w), idx);
        }
    }
}

#[test]
fn shortcuts_map_one_to_nine_onto_relations() {
    for r in Relation::ALL {
        assert_eq!(Relation::from_shortcut(r.shortcut()), Some(r));
    }
    assert_eq!(Relation::from_shortcut(0), None);
    assert_eq!(Relation::from_shortcut(10), None);
}

#[test]
fn undo_and_redo_walk_edits_back_and_forth() {
    let (words, mut doc) = three_lines();
    let original = doc.clone();
    let mut history = History::default();
    history.record(doc.clone());
    doc.split_at(3, words.len());
    let edited = doc.clone();

    doc = history.undo(&doc).unwrap();
    assert_eq!(doc, original);
    assert!(history.undo(&doc).is_none());
    doc = history.redo(&doc).unwrap();
    assert_eq!(doc, edited);
}

#[test]
fn a_new_edit_clears_redo() {
    let (_, doc) = three_lines();
    let mut history = History::default();
    history.record(doc.clone());
    let undone = history.undo(&doc).unwrap();
    history.record(undone.clone());
    assert!(history.redo(&undone).is_none());
}

// --- storage ------------------------------------------------------------------

#[test]
fn lines_round_trip_through_json() {
    let (_, doc) = three_lines();
    let json = encode_lines(&doc.lines);
    assert_eq!(decode_lines(&json).unwrap(), doc.lines);
    assert!(decode_lines("not json").is_none());
}

#[test]
fn normalizing_repairs_out_of_range_and_unsorted_lines() {
    let doc = Doc {
        mode: Mode::Prose,
        lines: vec![
            Line {
                start: 7,
                indent: 9,
                label: None,
            },
            Line {
                start: 3,
                indent: 1,
                label: Some(Relation::Time),
            },
            Line {
                start: 3,
                indent: 2,
                label: None,
            },
            Line {
                start: 50,
                indent: 0,
                label: None,
            },
        ],
    };
    let fixed = doc.normalized(10).unwrap();
    let starts: Vec<usize> = fixed.lines.iter().map(|l| l.start).collect();
    assert_eq!(starts, [0, 7]);
    assert_eq!(fixed.lines[1].indent, MAX_INDENT);
    assert!(Doc {
        mode: Mode::Prose,
        lines: vec![]
    }
    .normalized(0)
    .is_none());
}

#[test]
fn markdown_nests_lines_and_marks_verses_labels_and_italics() {
    let words = words_of(&[(1, PSALM_23_1)]);
    let doc = suggest(&words, Mode::Poetry);
    let books = vec![Book {
        id: 45,
        name: "Romans".into(),
        abbrev: "Rom".into(),
    }];
    let mut doc = doc;
    doc.lines[2].label = Some(Relation::Result);
    let md = to_markdown(&books, 45, 5, &words, &doc);
    assert_eq!(
        md,
        "# Romans 5 — Passage Structure\n\n\
         - **1** A Psalm of David.\n\
         - The LORD *is* my shepherd;\n  \
         - *(result)* I shall not want.\n"
    );
}
