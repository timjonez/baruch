//! Cross-references between entries of the same Library module, such as Torrey's
//! "• See PRAYER" or Easton's "See Moses.".

use std::ops::Range;

/// A linked span of an entry body (byte range) and the index of the entry it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeeLink {
    pub range: Range<usize>,
    pub entry: i32,
}

/// Longest run of words tried as a headword after an inline "See".
const MAX_HEADWORD_WORDS: usize = 6;

/// Find "See X" references whose target `resolve` knows, returning the body to display
/// and its links.
///
/// Topical works (Torrey, Nave) store each reference as a "See LABEL" line followed by
/// a line holding the target headword. That pair collapses into the "See" line with
/// its label linked. Everything else is scanned for inline "See X" / "see X, Y, and Z".
pub fn link_see_refs(
    body: &str,
    mut resolve: impl FnMut(&str) -> Option<i32>,
) -> (String, Vec<SeeLink>) {
    let lines: Vec<&str> = body.split('\n').collect();
    let mut out = String::with_capacity(body.len());
    let mut links = Vec::new();
    let mut k = 0;
    while k < lines.len() {
        if k > 0 {
            out.push('\n');
        }
        let line = lines[k];
        let base = out.len();
        if let Some(label) = paired_label(line) {
            let target = lines.get(k + 1).map(|l| l.trim()).unwrap_or("");
            if let Some(entry) = (!target.is_empty()).then(|| resolve(target)).flatten() {
                out.push_str(line.trim_end());
                links.push(SeeLink {
                    range: base + label.start..base + label.end,
                    entry,
                });
                k += 2;
                continue;
            }
        }
        for (range, entry) in inline_refs(line, &mut resolve) {
            links.push(SeeLink {
                range: base + range.start..base + range.end,
                entry,
            });
        }
        out.push_str(line);
        k += 1;
    }
    (out, links)
}

/// Byte range of the label in a line like "    • See PRAYER " or "-See also BARN".
fn paired_label(line: &str) -> Option<Range<usize>> {
    let start = line.len() - line.trim_start().len();
    let mut rest = &line[start..];
    rest = rest
        .strip_prefix('•')
        .or_else(|| rest.strip_prefix('-'))
        .unwrap_or(rest)
        .trim_start();
    rest = rest.strip_prefix("See ")?.trim_start();
    for also in ["also, ", "also "] {
        if let Some(r) = rest.strip_prefix(also) {
            rest = r.trim_start();
            break;
        }
    }
    let label = rest.trim_end();
    if !label.chars().next()?.is_uppercase() {
        return None;
    }
    let from = line.len() - rest.len();
    Some(from..from + label.len())
}

/// Inline "See X" references on one line, as byte ranges within the line.
fn inline_refs(
    line: &str,
    resolve: &mut impl FnMut(&str) -> Option<i32>,
) -> Vec<(Range<usize>, i32)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find_see(line, from) {
        from = at + 4;
        let mut p = from;
        if line[p..].starts_with("also ") {
            p += 5;
        }
        // A list such as "See ADDER, ASP, COCKATRICE, and VIPER." links every item
        // until one fails to resolve in full.
        loop {
            let Some((len, entry, whole)) = resolve_item(&line[p..], resolve) else {
                break;
            };
            found.push((p..p + len, entry));
            if !whole {
                break;
            }
            let Some(sep) = separator_len(&line[p + len..]) else {
                break;
            };
            p += len + sep;
        }
    }
    found
}

/// Byte offset of the next "See " / "see " starting a word, at or after `from`.
fn find_see(line: &str, from: usize) -> Option<usize> {
    let mut i = from;
    while i < line.len() {
        let rest = &line[i..];
        let rel = rest
            .find("See ")
            .into_iter()
            .chain(rest.find("see "))
            .min()?;
        let at = i + rel;
        let starts_word = line[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        if starts_word {
            return Some(at);
        }
        i = at + 4;
    }
    None
}

/// Resolve the longest leading run of words in `rest` (up to punctuation) that names an
/// entry. Returns its byte length, the entry, and whether the whole item matched.
fn resolve_item(
    rest: &str,
    resolve: &mut impl FnMut(&str) -> Option<i32>,
) -> Option<(usize, i32, bool)> {
    if !rest.chars().next()?.is_uppercase() {
        return None;
    }
    let mut item_end = rest
        .find(|c: char| {
            matches!(
                c,
                ',' | '.' | ';' | ':' | '[' | ']' | '(' | ')' | '"' | '\n'
            )
        })
        .unwrap_or(rest.len());
    for conj in [" and ", " or "] {
        if let Some(i) = rest[..item_end].find(conj) {
            item_end = item_end.min(i);
        }
    }
    let item = rest[..item_end].trim_end();

    let mut word_ends = Vec::new();
    let mut in_word = false;
    for (i, c) in item.char_indices() {
        if c.is_whitespace() {
            if in_word {
                word_ends.push(i);
            }
            in_word = false;
        } else {
            in_word = true;
        }
    }
    if in_word {
        word_ends.push(item.len());
    }
    word_ends.truncate(MAX_HEADWORD_WORDS);

    word_ends
        .iter()
        .rev()
        .find_map(|&end| resolve(&item[..end]).map(|entry| (end, entry, end == item.len())))
}

/// Length of a list separator (", and ", ", ", " and ", " or ") at the start of `rest`.
fn separator_len(rest: &str) -> Option<usize> {
    [", and ", ", or ", ", ", " and ", " or "]
        .into_iter()
        .find(|sep| rest.starts_with(sep))
        .map(str::len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolver(headwords: &[(&str, i32)]) -> impl FnMut(&str) -> Option<i32> {
        let headwords: Vec<(String, i32)> = headwords
            .iter()
            .map(|(h, i)| (h.to_lowercase(), *i))
            .collect();
        move |name| {
            let name = name.trim().to_lowercase();
            headwords.iter().find(|(h, _)| *h == name).map(|(_, i)| *i)
        }
    }

    fn linked<'a>(body: &'a str, links: &[SeeLink]) -> Vec<(&'a str, i32)> {
        links
            .iter()
            .map(|l| (&body[l.range.clone()], l.entry))
            .collect()
    }

    #[test]
    fn collapses_torrey_see_line_and_target_line() {
        let body = "- In Prayer \n    Deuteronomy 4:7\n \n    • See PRAYER \n        Prayer \n \n- In his temple ";
        let (out, links) = link_see_refs(body, resolver(&[("Prayer", 42)]));
        assert_eq!(
            out,
            "- In Prayer \n    Deuteronomy 4:7\n \n    • See PRAYER\n \n- In his temple "
        );
        assert_eq!(linked(&out, &links), vec![("PRAYER", 42)]);
    }

    #[test]
    fn paired_label_links_to_target_line_not_label() {
        let body = "-See SIN, CONFESSION OF \n    SIN\n•See also BARN \n    BARN";
        let (out, links) = link_see_refs(body, resolver(&[("SIN", 1), ("BARN", 2)]));
        assert_eq!(out, "-See SIN, CONFESSION OF\n•See also BARN");
        assert_eq!(
            linked(&out, &links),
            vec![("SIN, CONFESSION OF", 1), ("BARN", 2)]
        );
    }

    #[test]
    fn keeps_pair_when_target_is_unknown() {
        let body = "    • See NOWHERE \n        Nowhere ";
        let (out, links) = link_see_refs(body, resolver(&[]));
        assert_eq!(out, body);
        assert!(links.is_empty());
    }

    #[test]
    fn links_inline_see_references() {
        let body =
            "were destroyed by fire. See Dead Sea. Stones of huge size, see Quarries were placed.";
        let (out, links) = link_see_refs(body, resolver(&[("Dead Sea", 3), ("Quarries", 4)]));
        assert_eq!(out, body);
        assert_eq!(linked(&out, &links), vec![("Dead Sea", 3), ("Quarries", 4)]);
    }

    #[test]
    fn links_longest_known_headword_before_running_text() {
        let body = "the chief corner stone. See Pinnacle In examining the walls";
        let (_, links) = link_see_refs(body, resolver(&[("Pinnacle", 5)]));
        assert_eq!(linked(body, &links), vec![("Pinnacle", 5)]);
    }

    #[test]
    fn links_each_item_of_a_see_list() {
        let body = "seven kinds are mentioned. See ADDER, ASP, COCKATRICE, and VIPER.";
        let (_, links) = link_see_refs(
            body,
            resolver(&[("Adder", 1), ("Asp", 2), ("Cockatrice", 3), ("Viper", 4)]),
        );
        assert_eq!(
            linked(body, &links),
            vec![("ADDER", 1), ("ASP", 2), ("COCKATRICE", 3), ("VIPER", 4)]
        );
    }

    #[test]
    fn links_bracketed_webster_reference() {
        let body = "ABA'RE, verb transitive [Sax abarian. See Bare.]";
        let (_, links) = link_see_refs(body, resolver(&[("Bare", 9)]));
        assert_eq!(linked(body, &links), vec![("Bare", 9)]);
    }

    #[test]
    fn ignores_see_inside_words_and_lowercase_targets() {
        let body = "Oversee the work; we shall see what comes. Foresee Moses.";
        let (_, links) = link_see_refs(body, resolver(&[("Moses", 1), ("what", 2)]));
        assert!(links.is_empty());
    }
}
