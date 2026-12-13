//! Search-hit highlighting that follows the search's match mode, shared by result
//! snippets and the split-view passage.
//!
//! - Contains / Exact word with several words: the whole phrase is one unit, so
//!   "the church" highlights that pair, not every "the".
//! - All words / Any word, or explicit operators (AND, OR, NOT, NEAR/n): each word
//!   highlights on its own.
//! - Exact word, All words, and Any word need whole-word edges; Contains matches
//!   inside words, as the search itself does ("ear" finds hear).

use baruch_db::{opens_clause, FormAt, MatchMode};
use std::ops::Range;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HighlightQuery {
    /// Each unit is a run of tokens that must appear in order, separated only by
    /// spaces or punctuation.
    units: Vec<Vec<String>>,
    /// Where each unit may match. Empty means anywhere.
    at: Vec<FormAt>,
    whole_words: bool,
    match_case: bool,
}

impl HighlightQuery {
    pub fn new(query: &str, mode: MatchMode, match_case: bool) -> Self {
        let mut has_operator = query.contains('"');
        // A trailing `*` (kept on the token) is a stem that may run on, as in the
        // search: "wor*" marks works.
        let tokens: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-' && c != '*')
            .map(|t| t.trim_start_matches('*'))
            .filter(|t| !t.trim_end_matches('*').is_empty())
            .filter(|t| {
                let is_op = matches!(*t, "AND" | "OR" | "NOT") || t.starts_with("NEAR");
                has_operator |= is_op;
                !is_op
            })
            .map(str::to_owned)
            .collect();
        let as_phrase = !has_operator && matches!(mode, MatchMode::Phrase | MatchMode::ExactWord);
        let units = if as_phrase {
            if tokens.is_empty() { Vec::new() } else { vec![tokens] }
        } else {
            tokens.into_iter().map(|t| vec![t]).collect()
        };
        Self {
            units,
            at: Vec::new(),
            whole_words: mode != MatchMode::Phrase,
            match_case,
        }
    }

    /// Separate words (such as a Strong's search hit), each matched as whole
    /// words, case-insensitively. A multi-word entry matches as a phrase.
    pub fn forms<S: AsRef<str>>(forms: &[S]) -> Self {
        let list: Vec<(String, FormAt)> = forms
            .iter()
            .map(|f| (f.as_ref().to_owned(), FormAt::Anywhere))
            .collect();
        Self {
            match_case: false,
            ..Self::word_forms(&list)
        }
    }

    /// Word-study forms (or Strong's renderings), each matched as whole words and
    /// case-sensitively, so God and god mark different words. Where a form may
    /// match follows [`baruch_db::highlight_forms`]: "And" only at a clause start
    /// for the form and. A multi-word form matches as a phrase.
    pub fn word_forms(forms: &[(String, FormAt)]) -> Self {
        let (units, at) = forms
            .iter()
            .map(|(f, at)| {
                let unit = f
                    .split(|c: char| !is_word(c) && c != '\'' && c != '-')
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                (unit, *at)
            })
            .filter(|(u, _)| !u.is_empty())
            .unzip();
        Self {
            units,
            at,
            whole_words: true,
            match_case: true,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    /// Byte ranges of every match in `text`, sorted and non-overlapping.
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        self.find_ignoring(text, &[])
    }

    /// Like [`Self::find`], but ignores inline superscript spans (such as TSK
    /// cross-reference letters or interlinear lemma tags) when matching words
    /// and checking word boundaries, while returning byte ranges in `text`.
    pub fn find_ignoring(&self, text: &str, ignore_chars: &[Range<usize>]) -> Vec<Range<usize>> {
        let chars: Vec<(usize, char)> = text
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| !ignore_chars.iter().any(|r| r.contains(ci)))
            .map(|(_, pair)| pair)
            .collect();
        let mut out: Vec<Range<usize>> = Vec::new();
        for (u, unit) in self.units.iter().enumerate() {
            let at = self.at.get(u).copied().unwrap_or(FormAt::Anywhere);
            let mut i = 0;
            while i < chars.len() {
                let placed = match at {
                    FormAt::Anywhere => true,
                    FormAt::ClauseStart => clause_start(&chars, i),
                    FormAt::MidClause => !clause_start(&chars, i),
                };
                match placed.then(|| self.match_unit_at(&chars, i, unit)).flatten() {
                    Some(end) => {
                        let start_b = chars[i].0;
                        let end_b = chars[end - 1].0 + chars[end - 1].1.len_utf8();
                        out.push(start_b..end_b);
                        i = end;
                    }
                    None => i += 1,
                }
            }
        }
        out.sort_by_key(|r| (r.start, r.end));
        // Drop overlaps between units (Any word "the th").
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(out.len());
        for r in out {
            match merged.last_mut() {
                Some(last) if r.start < last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        merged
    }

    /// Char index just past `unit` when it matches starting at char `i`.
    fn match_unit_at(&self, chars: &[(usize, char)], i: usize, unit: &[String]) -> Option<usize> {
        if self.whole_words && i > 0 && is_word(chars[i - 1].1) {
            return None;
        }
        let mut pos = i;
        for (k, tok) in unit.iter().enumerate() {
            let stem = tok.ends_with('*');
            let tok = tok.trim_end_matches('*');
            if k > 0 {
                // At least one separator between phrase words.
                let sep_start = pos;
                while pos < chars.len() && !is_word(chars[pos].1) {
                    pos += 1;
                }
                if pos == sep_start {
                    return None;
                }
            }
            for tc in tok.chars() {
                let (_, c) = *chars.get(pos)?;
                if !self.chars_eq(c, tc) {
                    return None;
                }
                pos += 1;
            }
            // Inner words of a phrase end at a word edge; only the last may run on
            // in Contains mode ("the church" matches "the churches").
            let last = k + 1 == unit.len();
            if stem {
                // Mark the whole word the stem starts.
                while chars.get(pos).is_some_and(|c| is_word(c.1)) {
                    pos += 1;
                }
            } else if (self.whole_words || !last) && chars.get(pos).is_some_and(|c| is_word(c.1)) {
                return None;
            }
        }
        Some(pos)
    }

    fn chars_eq(&self, a: char, b: char) -> bool {
        if self.match_case {
            a == b
        } else {
            a == b || a.to_lowercase().eq(b.to_lowercase())
        }
    }
}

/// Word characters for edges. Apostrophes break words, as in the search index, so
/// "church" is a whole word in "church's".
fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

/// Whether the word at char `i` of passage text opens a verse or clause, as the
/// word index decides: nothing but a verse number, marks, or clause punctuation
/// before it.
fn clause_start(chars: &[(usize, char)], i: usize) -> bool {
    for &(_, c) in chars[..i].iter().rev() {
        if c.is_ascii_digit() || opens_clause(c) {
            return true;
        }
        if c.is_alphanumeric() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits<'a>(q: &HighlightQuery, text: &'a str) -> Vec<&'a str> {
        q.find(text).into_iter().map(|r| &text[r]).collect()
    }

    const VERSE: &str = "And when they were come, they rehearsed all that God had done with them, \
                         and the church; tell it unto the Church.";

    #[test]
    fn exact_word_phrase_highlights_only_the_phrase() {
        let q = HighlightQuery::new("the church", MatchMode::ExactWord, false);
        assert_eq!(hits(&q, VERSE), ["the church", "the Church"]);
    }

    #[test]
    fn exact_word_respects_word_edges_and_case() {
        let q = HighlightQuery::new("the church", MatchMode::ExactWord, true);
        assert_eq!(hits(&q, VERSE), ["the church"]);
        let q = HighlightQuery::new("church", MatchMode::ExactWord, false);
        assert_eq!(hits(&q, "the churches of the church"), ["church"]);
        assert_eq!(hits(&q, "the church's enemies"), ["church"]);
    }

    #[test]
    fn contains_phrase_lets_the_last_word_run_on() {
        let q = HighlightQuery::new("the church", MatchMode::Phrase, false);
        assert_eq!(hits(&q, "unto the churches; thee churchmen"), ["the church"]);
        let q = HighlightQuery::new("chu", MatchMode::Phrase, false);
        assert_eq!(hits(&q, "Allonbachuth and the church"), ["chu", "chu"]);
    }

    #[test]
    fn word_modes_and_operators_highlight_each_word() {
        let q = HighlightQuery::new("the church", MatchMode::AnyWord, false);
        assert_eq!(hits(&q, "then the church"), ["the", "church"]);
        // Whole words only: never inside father, neither, churches.
        assert_eq!(hits(&q, "God the Father; neither the churches"), ["the", "the"]);
        let q = HighlightQuery::new("the church", MatchMode::AllWords, false);
        assert_eq!(hits(&q, "there the church"), ["the", "church"]);
        // A starred stem still runs on, as the search does.
        let q = HighlightQuery::new("faith wor*", MatchMode::AnyWord, false);
        assert_eq!(hits(&q, "faithful works of faith"), ["works", "faith"]);
        let q = HighlightQuery::new("Holy NEAR/3 One", MatchMode::ExactWord, false);
        assert_eq!(hits(&q, "the Holy One of Israel"), ["Holy", "One"]);
    }

    #[test]
    fn phrase_spans_punctuation_between_words() {
        let q = HighlightQuery::new("lord god", MatchMode::ExactWord, false);
        assert_eq!(hits(&q, "O LORD, God of hosts"), ["LORD, God"]);
    }

    fn forms(list: &[(&str, FormAt)]) -> HighlightQuery {
        let owned: Vec<(String, FormAt)> =
            list.iter().map(|(f, at)| (f.to_string(), *at)).collect();
        HighlightQuery::word_forms(&owned)
    }

    #[test]
    fn forms_match_whole_words_and_case() {
        let q = forms(&[("God", FormAt::Anywhere), ("the LORD", FormAt::Anywhere)]);
        assert_eq!(hits(&q, "Godhead of God; the LORD thy god"), ["God", "the LORD"]);
        let q = forms(&[("god", FormAt::Anywhere)]);
        assert_eq!(hits(&q, "Godhead of God; the LORD thy god"), ["god"]);
    }

    #[test]
    fn plain_forms_ignore_case() {
        let q = HighlightQuery::forms(&["God", "the LORD"]);
        assert_eq!(hits(&q, "Godhead of God; the LORD thy god"), ["God", "the LORD", "god"]);
    }

    #[test]
    fn forms_follow_clause_starts() {
        let text = "1 And God said, And it was. 2 ¶ And the lord, Lord of all, saw and Lord";
        let q = forms(&[("and", FormAt::Anywhere), ("And", FormAt::ClauseStart)]);
        assert_eq!(hits(&q, text), ["And", "And", "And", "and"]);
        let q = forms(&[("Lord", FormAt::MidClause)]);
        // Only the last, mid-clause Lord; "lord, Lord of all" starts a clause.
        assert_eq!(&text[q.find(text)[0].start..], "Lord");
        assert_eq!(q.find(text).len(), 1);
    }

    #[test]
    fn empty_query_matches_nothing() {
        let q = HighlightQuery::new("  ", MatchMode::Phrase, false);
        assert!(q.is_empty());
        assert!(q.find(VERSE).is_empty());
    }

    #[test]
    fn ignores_inline_superscript_spans() {
        let text = "16 For Goda so loved the world, 17 For Goda sent not his Son";
        let q = forms(&[("God", FormAt::Anywhere)]);
        // Without ignoring superscript 'a' at char indices 10..11 and 42..43, nothing matches.
        assert!(q.find(text).is_empty());
        let ranges = q.find_ignoring(text, &[10..11, 42..43]);
        let matched: Vec<&str> = ranges.into_iter().map(|r| &text[r]).collect();
        assert_eq!(matched, ["God", "God"]);
    }
}
