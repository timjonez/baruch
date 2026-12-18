//! Passage Structure: a chapter laid out one clause per line, indented under the
//! clause each line modifies and optionally labelled with how it relates.
//!
//! The app drafts a layout from KJV punctuation and connecting words; the reader
//! then splits, joins, indents and labels lines. A layout never copies Scripture:
//! each line only records the index of its first word, so the text always comes
//! from the library and stays linked to it.

use crate::nav;
use baruch_db::{Book, Verse};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Deepest indent a line can take. Deeper nesting stops reading as structure.
pub const MAX_INDENT: u8 = 6;

/// Soft breaks (a connecting word after a comma) are dropped when either side
/// would be shorter than this many words, so the draft avoids two-word scraps.
const MIN_SOFT_LINE_WORDS: usize = 3;

/// Steps of undo kept per open pane.
const UNDO_LIMIT: usize = 100;

/// One word of the chapter as displayed: brackets, translator notes and title
/// markers removed, trailing punctuation kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub verse: u8,
    pub text: String,
    /// Supplied by the translators (printed in italics).
    pub italic: bool,
    /// Part of a Psalm title or an epistle's closing subscription.
    pub title: bool,
}

/// How one line relates to the line it is indented under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Reason,
    Purpose,
    Result,
    Condition,
    Contrast,
    Time,
    Comparison,
    Means,
    Series,
}

impl Relation {
    /// In menu and number-key order: key 1 is the first.
    pub const ALL: [Relation; 9] = [
        Relation::Reason,
        Relation::Purpose,
        Relation::Result,
        Relation::Condition,
        Relation::Contrast,
        Relation::Time,
        Relation::Comparison,
        Relation::Means,
        Relation::Series,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Relation::Reason => "Reason",
            Relation::Purpose => "Purpose",
            Relation::Result => "Result",
            Relation::Condition => "Condition",
            Relation::Contrast => "Contrast",
            Relation::Time => "Time",
            Relation::Comparison => "Comparison",
            Relation::Means => "Means",
            Relation::Series => "Series",
        }
    }

    /// Typical KJV words that signal this relation, for the legend.
    pub fn hint(self) -> &'static str {
        match self {
            Relation::Reason => "for, because",
            Relation::Purpose => "that, lest, to the end",
            Relation::Result => "therefore, wherefore, so",
            Relation::Condition => "if, unless",
            Relation::Contrast => "but, yet, nevertheless",
            Relation::Time => "when, while, until",
            Relation::Comparison => "as, even as, likewise",
            Relation::Means => "by, through",
            Relation::Series => "and, also",
        }
    }

    /// The number key that applies this label (1–9).
    pub fn shortcut(self) -> u8 {
        Relation::ALL.iter().position(|r| *r == self).unwrap_or(0) as u8 + 1
    }

    pub fn from_shortcut(digit: u8) -> Option<Relation> {
        Relation::ALL.get((digit as usize).checked_sub(1)?).copied()
    }
}

/// Prose drafts break at clauses; poetry drafts break each verse at its colon
/// and semicolon to show Hebrew parallelism.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Prose,
    Poetry,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Prose => "Phrases",
            Mode::Poetry => "Poetry",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Prose => "prose",
            Mode::Poetry => "poetry",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "prose" => Some(Mode::Prose),
            "poetry" => Some(Mode::Poetry),
            _ => None,
        }
    }

    /// Job, Psalms, Proverbs, Song of Solomon and Lamentations open as poetry.
    pub fn default_for_book(book: u8) -> Mode {
        match book {
            18 | 19 | 20 | 22 | 25 => Mode::Poetry,
            _ => Mode::Prose,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Index of the line's first word in the chapter.
    pub start: usize,
    #[serde(default)]
    pub indent: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<Relation>,
}

/// A chapter's layout: lines partition the chapter's words in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    pub mode: Mode,
    pub lines: Vec<Line>,
}

// ---------------------------------------------------------------------------
// Words
// ---------------------------------------------------------------------------

/// Split a chapter's stored verses into display words.
pub fn chapter_words(verses: &[Verse]) -> Vec<Word> {
    let mut words = Vec::new();
    for v in verses {
        push_verse_words(&mut words, v.verse, &v.text);
    }
    words
}

fn push_verse_words(out: &mut Vec<Word>, verse: u8, raw: &str) {
    let (body, _notes) = crate::layout::split_notes(raw);
    let mut italic_depth = 0u32;
    let mut in_title = false;
    let mut cur = String::new();
    let mut cur_italic = false;
    let mut cur_title = false;

    let mut flush = |cur: &mut String, italic: bool, title: bool| {
        if !cur.is_empty() {
            out.push(Word {
                verse,
                text: std::mem::take(cur),
                italic,
                title,
            });
        }
    };

    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '<' && next == Some('<') {
            flush(&mut cur, cur_italic, cur_title);
            in_title = true;
            i += 2;
            continue;
        }
        if c == '>' && next == Some('>') {
            flush(&mut cur, cur_italic, cur_title);
            in_title = false;
            i += 2;
            continue;
        }
        match c {
            '[' => italic_depth += 1,
            ']' => italic_depth = italic_depth.saturating_sub(1),
            c if c.is_whitespace() => flush(&mut cur, cur_italic, cur_title),
            c => {
                if cur.is_empty() {
                    cur_italic = italic_depth > 0;
                    cur_title = in_title;
                }
                cur.push(c);
            }
        }
        i += 1;
    }
    flush(&mut cur, cur_italic, cur_title);
}

/// Lowercase letters only: "Therefore," → "therefore", "LORD's" → "lords".
fn bare(word: &str) -> String {
    word.chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The word ends a clause: `:` `;` `.` `?` `!`, ignoring closing brackets and quotes.
fn ends_clause(word: &str) -> bool {
    matches!(
        word.trim_end_matches([')', '\'', '"', '’', '”'])
            .chars()
            .last(),
        Some(':' | ';' | '.' | '?' | '!')
    )
}

/// The word ends in any pause, including a comma or a closing parenthesis.
fn ends_pause(word: &str) -> bool {
    ends_clause(word)
        || matches!(
            word.trim_end_matches(['\'', '"', '’', '”']).chars().last(),
            Some(',' | ')')
        )
}

// ---------------------------------------------------------------------------
// Connecting words
// ---------------------------------------------------------------------------

struct Connective {
    words: &'static [&'static str],
    relation: Relation,
    /// Introduces a dependent clause, so a draft indents it.
    subordinate: bool,
}

const fn conn(words: &'static [&'static str], relation: Relation, subordinate: bool) -> Connective {
    Connective {
        words,
        relation,
        subordinate,
    }
}

/// Longer phrases first, so "so that" wins over "so".
const CONNECTIVES: &[Connective] = &[
    conn(&["to", "the", "end", "that"], Relation::Purpose, true),
    conn(&["in", "order", "that"], Relation::Purpose, true),
    conn(&["so", "that"], Relation::Purpose, true),
    conn(&["for", "that"], Relation::Reason, true),
    conn(&["in", "that"], Relation::Reason, true),
    conn(&["even", "as"], Relation::Comparison, true),
    conn(&["like", "as"], Relation::Comparison, true),
    conn(&["even", "so"], Relation::Comparison, false),
    conn(&["so", "also"], Relation::Comparison, false),
    conn(&["because"], Relation::Reason, true),
    conn(&["forasmuch"], Relation::Reason, true),
    conn(&["for"], Relation::Reason, false),
    conn(&["lest"], Relation::Purpose, true),
    conn(&["that"], Relation::Purpose, true),
    conn(&["therefore"], Relation::Result, false),
    conn(&["wherefore"], Relation::Result, false),
    conn(&["insomuch"], Relation::Result, false),
    conn(&["so"], Relation::Result, false),
    conn(&["if"], Relation::Condition, true),
    conn(&["unless"], Relation::Condition, true),
    conn(&["but"], Relation::Contrast, false),
    conn(&["yet"], Relation::Contrast, false),
    conn(&["nevertheless"], Relation::Contrast, false),
    conn(&["notwithstanding"], Relation::Contrast, false),
    conn(&["howbeit"], Relation::Contrast, false),
    conn(&["though"], Relation::Contrast, true),
    conn(&["although"], Relation::Contrast, true),
    conn(&["when"], Relation::Time, true),
    conn(&["while"], Relation::Time, true),
    conn(&["whilst"], Relation::Time, true),
    conn(&["until"], Relation::Time, true),
    conn(&["till"], Relation::Time, true),
    conn(&["likewise"], Relation::Comparison, false),
    conn(&["as"], Relation::Comparison, true),
    conn(&["by"], Relation::Means, true),
    conn(&["through"], Relation::Means, true),
];

/// A connecting word or phrase found at a clause opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectiveMatch {
    pub len: usize,
    pub relation: Relation,
    pub subordinate: bool,
}

/// The connecting phrase starting at `words[i]`, if any.
fn connective_at(words: &[Word], i: usize) -> Option<ConnectiveMatch> {
    CONNECTIVES.iter().find_map(|c| {
        let fits = c.words.iter().enumerate().all(|(k, w)| {
            words.get(i + k).is_some_and(|word| {
                // Only the last word of a phrase may carry the pause: "even so," but not "even, so".
                (k + 1 == c.words.len() || !ends_pause(&word.text)) && bare(&word.text) == *w
            })
        });
        fits.then_some(ConnectiveMatch {
            len: c.words.len(),
            relation: c.relation,
            subordinate: c.subordinate,
        })
    })
}

/// A word that opens a clause: first in its verse, or after a pause.
fn opens_clause(words: &[Word], i: usize) -> bool {
    i == 0 || words[i - 1].verse != words[i].verse || ends_pause(&words[i - 1].text)
}

/// Word indexes of the connecting words that open clauses, for highlighting.
/// Mid-clause uses ("for his name's sake") are left alone.
pub fn connective_words(words: &[Word]) -> Vec<(usize, Relation)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        if opens_clause(words, i) && !words[i].title {
            if let Some(m) = connective_at(words, i) {
                out.extend((i..i + m.len).map(|k| (k, m.relation)));
                i += m.len;
                continue;
            }
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// Drafting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Break {
    None,
    /// A connecting word after a comma: dropped when it leaves a scrap.
    Soft,
    /// A new verse, a title edge, or the end of a clause: always kept.
    Hard,
}

/// Draft a layout for `words`. Starts are strictly increasing and the first is 0.
pub fn suggest(words: &[Word], mode: Mode) -> Doc {
    if words.is_empty() {
        return Doc {
            mode,
            lines: Vec::new(),
        };
    }
    let breaks = match mode {
        Mode::Prose => prose_breaks(words),
        Mode::Poetry => poetry_breaks(words),
    };
    let starts = keep_breaks(&breaks);
    let lines = starts
        .iter()
        .map(|&start| {
            // A verse's first line, and the first after its title, sit at the margin;
            // the lines that answer it are indented.
            let opens_verse = start == 0
                || words[start - 1].verse != words[start].verse
                || words[start - 1].title;
            match mode {
                Mode::Poetry => Line {
                    start,
                    indent: u8::from(!opens_verse && !words[start].title),
                    label: None,
                },
                Mode::Prose => {
                    let found = (!words[start].title)
                        .then(|| connective_at(words, start))
                        .flatten();
                    Line {
                        start,
                        indent: found.map_or(0, |m| u8::from(m.subordinate)),
                        label: found.map(|m| m.relation),
                    }
                }
            }
        })
        .collect();
    Doc { mode, lines }
}

fn title_edge(words: &[Word], i: usize) -> bool {
    i > 0 && words[i - 1].title != words[i].title
}

fn new_verse(words: &[Word], i: usize) -> bool {
    i > 0 && words[i - 1].verse != words[i].verse
}

fn prose_breaks(words: &[Word]) -> Vec<Break> {
    (0..words.len())
        .map(|i| {
            if i == 0
                || new_verse(words, i)
                || title_edge(words, i)
                || ends_clause(&words[i - 1].text)
            {
                return Break::Hard;
            }
            if !ends_pause(&words[i - 1].text) {
                return Break::None;
            }
            let is_and = bare(&words[i].text) == "and";
            if is_and || connective_at(words, i).is_some() {
                Break::Soft
            } else {
                Break::None
            }
        })
        .collect()
}

fn poetry_breaks(words: &[Word]) -> Vec<Break> {
    (0..words.len())
        .map(|i| {
            if i == 0
                || new_verse(words, i)
                || title_edge(words, i)
                || ends_clause(&words[i - 1].text)
            {
                Break::Hard
            } else {
                Break::None
            }
        })
        .collect()
}

/// Turn break marks into line starts, dropping soft breaks that would leave a
/// line (on either side) shorter than [`MIN_SOFT_LINE_WORDS`].
fn keep_breaks(breaks: &[Break]) -> Vec<usize> {
    let hard: Vec<usize> = (0..breaks.len())
        .filter(|&i| breaks[i] == Break::Hard)
        .collect();
    let mut starts = Vec::new();
    for (h, &seg_start) in hard.iter().enumerate() {
        let seg_end = hard.get(h + 1).copied().unwrap_or(breaks.len());
        starts.push(seg_start);
        let mut last = seg_start;
        for (i, kind) in breaks.iter().enumerate().take(seg_end).skip(seg_start + 1) {
            if *kind == Break::Soft
                && i - last >= MIN_SOFT_LINE_WORDS
                && seg_end - i >= MIN_SOFT_LINE_WORDS
            {
                starts.push(i);
                last = i;
            }
        }
    }
    starts
}

// ---------------------------------------------------------------------------
// Editing
// ---------------------------------------------------------------------------

impl Doc {
    /// Word indexes of line `idx` in a chapter of `word_count` words.
    pub fn line_words(&self, idx: usize, word_count: usize) -> Range<usize> {
        let start = self.lines.get(idx).map_or(word_count, |l| l.start);
        let end = self.lines.get(idx + 1).map_or(word_count, |l| l.start);
        start..end
    }

    /// The line holding word `word`.
    pub fn line_of_word(&self, word: usize) -> usize {
        self.lines
            .partition_point(|l| l.start <= word)
            .saturating_sub(1)
    }

    /// Break the line holding `word` so a new line starts at `word`. The new line
    /// keeps its parent's indent and starts unlabelled. Returns the new line, or
    /// `None` when `word` already starts a line.
    pub fn split_at(&mut self, word: usize, word_count: usize) -> Option<usize> {
        if word == 0 || word >= word_count || self.lines.is_empty() {
            return None;
        }
        let idx = self.line_of_word(word);
        if self.lines[idx].start == word {
            return None;
        }
        let indent = self.lines[idx].indent;
        self.lines.insert(
            idx + 1,
            Line {
                start: word,
                indent,
                label: None,
            },
        );
        Some(idx + 1)
    }

    /// Fold line `idx` into the line above it. Returns the line that now holds
    /// its words, or `None` for the first line.
    pub fn join_with_previous(&mut self, idx: usize) -> Option<usize> {
        if idx == 0 || idx >= self.lines.len() {
            return None;
        }
        self.lines.remove(idx);
        Some(idx - 1)
    }

    /// Move line `idx` in or out by `delta`, within `0..=MAX_INDENT`.
    pub fn shift_indent(&mut self, idx: usize, delta: i8) -> bool {
        let Some(line) = self.lines.get_mut(idx) else {
            return false;
        };
        let next =
            (i16::from(line.indent) + i16::from(delta)).clamp(0, i16::from(MAX_INDENT)) as u8;
        let changed = next != line.indent;
        line.indent = next;
        changed
    }

    /// Set or clear line `idx`'s relation. Choosing the label it already has clears it.
    pub fn toggle_label(&mut self, idx: usize, label: Option<Relation>) -> bool {
        let Some(line) = self.lines.get_mut(idx) else {
            return false;
        };
        let next = if line.label == label { None } else { label };
        let changed = next != line.label;
        line.label = next;
        changed
    }

    /// Repair a layout read from disk against a chapter of `word_count` words:
    /// starts must be increasing, in range, and the first must be 0.
    pub fn normalized(mut self, word_count: usize) -> Option<Doc> {
        if word_count == 0 {
            return None;
        }
        self.lines.retain(|l| l.start < word_count);
        self.lines.sort_by_key(|l| l.start);
        self.lines.dedup_by_key(|l| l.start);
        for l in &mut self.lines {
            l.indent = l.indent.min(MAX_INDENT);
        }
        match self.lines.first_mut() {
            Some(first) => first.start = 0,
            None => self.lines.push(Line {
                start: 0,
                indent: 0,
                label: None,
            }),
        }
        self.lines.dedup_by_key(|l| l.start);
        Some(self)
    }
}

/// Edits with undo, for one open pane.
#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Doc>,
    redo: Vec<Doc>,
}

impl History {
    pub fn record(&mut self, before: Doc) {
        self.undo.push(before);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, current: &Doc) -> Option<Doc> {
        let prev = self.undo.pop()?;
        self.redo.push(current.clone());
        Some(prev)
    }

    pub fn redo(&mut self, current: &Doc) -> Option<Doc> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        Some(next)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

// ---------------------------------------------------------------------------
// Storage and export
// ---------------------------------------------------------------------------

/// Lines as stored in the user database.
pub fn encode_lines(lines: &[Line]) -> String {
    serde_json::to_string(lines).unwrap_or_else(|_| "[]".into())
}

pub fn decode_lines(json: &str) -> Option<Vec<Line>> {
    serde_json::from_str(json).ok()
}

/// The layout as an indented Markdown list. Verse numbers appear in bold where
/// a verse begins; supplied words stay in italics; labels lead their line.
pub fn to_markdown(books: &[Book], book: u8, chapter: u8, words: &[Word], doc: &Doc) -> String {
    let mut out = format!(
        "# {} — Passage Structure\n\n",
        nav::format_chapter(books, book, chapter)
    );
    for (idx, line) in doc.lines.iter().enumerate() {
        let range = doc.line_words(idx, words.len());
        out.push_str(&"  ".repeat(usize::from(line.indent)));
        out.push_str("- ");
        if let Some(label) = line.label {
            out.push_str(&format!("*({})* ", label.label().to_lowercase()));
        }
        let mut parts = Vec::with_capacity(range.len());
        for i in range {
            let w = &words[i];
            let mut piece = String::new();
            if i == 0 || words[i - 1].verse != w.verse {
                piece.push_str(&format!("**{}** ", w.verse));
            }
            if w.italic {
                piece.push('*');
                piece.push_str(&w.text);
                piece.push('*');
            } else {
                piece.push_str(&w.text);
            }
            parts.push(piece);
        }
        out.push_str(&parts.join(" "));
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[path = "structure_tests.rs"]
mod tests;
