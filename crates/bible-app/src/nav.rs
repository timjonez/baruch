use bible_app_db::{self, Book};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ref {
    pub book: u8,
    pub chapter: u8,
    pub verse: u8,
}

/// Parse "John 3:16", "Jn 3:16", "Genesis 1", "3:16" (current book), or "1".
pub fn parse_ref(input: &str, books: &[Book], current: Ref) -> Option<Ref> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    let (book_part, rest) = split_book_and_nums(input);
    let (chapter, verse) = parse_chapter_verse(rest, current)?;

    let book = if book_part.is_empty() {
        current.book
    } else {
        match_book(book_part, books)?
    };

    Some(Ref {
        book,
        chapter: chapter.max(1),
        verse: verse.max(1),
    })
}

fn split_book_and_nums(input: &str) -> (&str, &str) {
    let bytes = input.as_bytes();
    let mut i = bytes.len();
    while i > 0 {
        let c = bytes[i - 1];
        if c.is_ascii_digit() || c == b':' || c == b'.' || c.is_ascii_whitespace() {
            i -= 1;
        } else {
            break;
        }
    }
    // include leading book tokens like "1" in "1 John 3:16"
    let book = input[..i].trim();
    let nums = input[i..].trim();
    (book, nums)
}

fn parse_chapter_verse(rest: &str, current: Ref) -> Option<(u8, u8)> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Some((1, 1));
    }
    let rest = rest.replace('.', ":");
    let parts: Vec<&str> = rest
        .split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    match parts.as_slice() {
        [c] => Some((c.parse().ok()?, 1)),
        [c, v] => Some((c.parse().ok()?, v.parse().ok()?)),
        _ => {
            let _ = current;
            None
        }
    }
}

const ALIASES: &[(&str, &str)] = &[
    ("gn", "genesis"),
    ("jn", "john"),
    ("joh", "john"),
    ("mt", "matthew"),
    ("mk", "mark"),
    ("mr", "mark"),
    ("lk", "luke"),
    ("lu", "luke"),
    ("ac", "acts"),
    ("ro", "romans"),
    ("ps", "psalms"),
    ("rev", "revelation"),
    ("re", "revelation"),
];

fn match_book(query: &str, books: &[Book]) -> Option<u8> {
    let q = normalize(query);
    if q.is_empty() {
        return None;
    }
    let q = ALIASES
        .iter()
        .find(|(alias, _)| *alias == q)
        .map(|(_, name)| (*name).to_string())
        .unwrap_or(q);
    if let Some(b) = books
        .iter()
        .find(|b| normalize(&b.abbrev) == q || normalize(&b.name) == q)
    {
        return Some(b.id);
    }
    let matches: Vec<_> = books
        .iter()
        .filter(|b| normalize(&b.name).starts_with(&q) || normalize(&b.abbrev).starts_with(&q))
        .collect();
    if matches.len() == 1 {
        Some(matches[0].id)
    } else {
        None
    }
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn format_chapter(books: &[Book], book: u8, chapter: u8) -> String {
    let name = book_name(books, book);
    format!("{name} {chapter}")
}

pub fn format_ref(books: &[Book], at: Ref) -> String {
    format!("{} {}:{}", book_name(books, at.book), at.chapter, at.verse)
}

/// One chapter of a commentary or treasury, as a single document.
pub struct StackedText {
    pub text: String,
    /// Character offset where each section heading starts, in input order.
    pub heading_at: Vec<i32>,
    pub heading_len: Vec<i32>,
}

/// Join `(heading, body)` sections with a blank line between them.
pub fn stack_sections(sections: &[(&str, &str)]) -> StackedText {
    let mut text = String::new();
    let mut heading_at = Vec::with_capacity(sections.len());
    let mut heading_len = Vec::with_capacity(sections.len());
    for (i, (head, body)) in sections.iter().enumerate() {
        if i > 0 {
            text.push_str("\n\n");
        }
        heading_at.push(text.chars().count() as i32);
        heading_len.push(head.chars().count() as i32);
        text.push_str(head);
        text.push_str("\n\n");
        text.push_str(body.trim());
    }
    StackedText {
        text,
        heading_at,
        heading_len,
    }
}

/// Offset of the section that covers `verse` (the last heading at or before it).
pub fn section_offset(verses: &[u8], offsets: &[i32], verse: u8) -> Option<i32> {
    let mut chosen = None;
    for (v, off) in verses.iter().zip(offsets) {
        if *v <= verse {
            chosen = Some(*off);
        } else {
            break;
        }
    }
    chosen.or_else(|| offsets.first().copied())
}

/// Verse or chapter number meaning "to the end" of the chapter or book.
pub const END: u8 = u8::MAX;

/// An inclusive run of verses. `to` may use [`END`] for its chapter or verse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerseRange {
    pub from: Ref,
    pub to: Ref,
}

impl VerseRange {
    pub fn chapter(book: u8, chapter: u8) -> Self {
        Self {
            from: Ref {
                book,
                chapter,
                verse: 1,
            },
            to: Ref {
                book,
                chapter,
                verse: END,
            },
        }
    }

    /// The whole chapter, starting at verse 1 and running to the end.
    pub fn is_chapter(&self) -> bool {
        self.from.book == self.to.book
            && self.from.chapter == self.to.chapter
            && self.from.verse == 1
            && self.to.verse == END
    }

    pub fn contains(&self, at: Ref) -> bool {
        let key = |r: Ref| (r.book, r.chapter, r.verse);
        key(at) >= key(self.from) && key(at) <= key(self.to)
    }

    /// Does any verse of `book` `chapter` fall in this range?
    pub fn touches_chapter(&self, book: u8, chapter: u8) -> bool {
        (book, chapter) >= (self.from.book, self.from.chapter)
            && (book, chapter) <= (self.to.book, self.to.chapter)
    }

    pub fn words(&self) -> bible_app_db::WordRange {
        bible_app_db::WordRange {
            from: (self.from.book, self.from.chapter, self.from.verse),
            to: (self.to.book, self.to.chapter, self.to.verse),
        }
    }
}

/// Parse a passage for Word Study: "John 15", "John 13-17", "Gen 1:1-2:3",
/// "Ps 23:1-4", "Romans" (whole book), "Gen 1 - Exod 20", or "15:1-8"
/// in the current book. En and em dashes work as well as hyphens.
pub fn parse_range(input: &str, books: &[Book], current: Ref) -> Option<VerseRange> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let (left, right) = match input.find(['-', '–', '—']) {
        Some(i) => {
            let dash = input[i..].chars().next()?.len_utf8();
            (input[..i].trim(), Some(input[i + dash..].trim()))
        }
        None => (input, None),
    };
    let start = parse_point(left, books, current.book)?;
    let book = start.book?;
    let from = Ref {
        book,
        chapter: start.chapter.unwrap_or(1),
        verse: start.verse.unwrap_or(1),
    };
    let to = match right {
        None => Ref {
            book,
            chapter: start.chapter.unwrap_or(END),
            verse: start.verse.unwrap_or(END),
        },
        Some(right) => {
            let end = parse_point(right, books, book)?;
            match (end.named, end.chapter, end.verse) {
                (true, chapter, verse) => Ref {
                    book: end.book?,
                    chapter: chapter.unwrap_or(END),
                    verse: verse.unwrap_or(END),
                },
                (false, Some(chapter), Some(verse)) => Ref {
                    book,
                    chapter,
                    verse,
                },
                (false, Some(n), None) if start.verse.is_some() => Ref {
                    book,
                    chapter: from.chapter,
                    verse: n,
                },
                (false, Some(n), None) => Ref {
                    book,
                    chapter: n,
                    verse: END,
                },
                (false, None, _) => return None,
            }
        }
    };
    let key = |r: Ref| (r.book, r.chapter, r.verse);
    (key(from) <= key(to)).then_some(VerseRange { from, to })
}

struct Point {
    book: Option<u8>,
    /// The text named a book, rather than only numbers.
    named: bool,
    chapter: Option<u8>,
    verse: Option<u8>,
}

fn parse_point(text: &str, books: &[Book], current_book: u8) -> Option<Point> {
    let (book_part, nums) = split_book_and_nums(text);
    let (book, named) = if book_part.is_empty() {
        (Some(current_book), false)
    } else {
        (Some(match_book(book_part, books)?), true)
    };
    let nums = nums.replace('.', ":");
    let parts: Vec<&str> = nums
        .split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let num = |s: &str| s.parse::<u8>().ok().filter(|n| *n > 0 && *n < END);
    let (chapter, verse) = match parts.as_slice() {
        [] => (None, None),
        [c] => (Some(num(c)?), None),
        [c, v] => (Some(num(c)?), Some(num(v)?)),
        _ => return None,
    };
    if !named && chapter.is_none() {
        return None;
    }
    Some(Point {
        book,
        named,
        chapter,
        verse,
    })
}

/// "John 15", "John 13–17", "John 15:1–8", "Genesis 1:1–2:3", "Romans",
/// or "Genesis 1 – Exodus 20". `last_verse` resolves [`END`] for display.
pub fn format_range(
    books: &[Book],
    range: VerseRange,
    last_chapter: impl Fn(u8) -> u8,
    last_verse: impl Fn(u8, u8) -> u8,
) -> String {
    let VerseRange { from, mut to } = range;
    if to.chapter == END {
        to.chapter = last_chapter(to.book);
    }
    let to_end = to.verse == END || to.verse >= last_verse(to.book, to.chapter);
    if to.verse == END {
        to.verse = last_verse(to.book, to.chapter);
    }
    let name = book_name(books, from.book);
    let whole_chapters = from.verse == 1 && to_end;
    if from.book != to.book {
        let left = if from.verse == 1 {
            format!("{name} {}", from.chapter)
        } else {
            format!("{name} {}:{}", from.chapter, from.verse)
        };
        let right_name = book_name(books, to.book);
        let right = if to_end {
            format!("{right_name} {}", to.chapter)
        } else {
            format!("{right_name} {}:{}", to.chapter, to.verse)
        };
        return format!("{left} – {right}");
    }
    if whole_chapters {
        if from.chapter == 1 && to.chapter >= last_chapter(from.book) {
            return name.to_string();
        }
        if from.chapter == to.chapter {
            return format!("{name} {}", from.chapter);
        }
        return format!("{name} {}–{}", from.chapter, to.chapter);
    }
    if from.chapter == to.chapter {
        if from.verse == to.verse {
            return format!("{name} {}:{}", from.chapter, from.verse);
        }
        return format!("{name} {}:{}–{}", from.chapter, from.verse, to.verse);
    }
    format!(
        "{name} {}:{}–{}:{}",
        from.chapter, from.verse, to.chapter, to.verse
    )
}

fn book_name(books: &[Book], book: u8) -> &str {
    books
        .iter()
        .find(|b| b.id == book)
        .map(|b| b.name.as_str())
        .unwrap_or("Book")
}

pub fn next_chapter(
    conn: &rusqlite::Connection,
    books: &[Book],
    at: Ref,
) -> Result<Ref, bible_app_db::DbError> {
    let max_ch = bible_app_db::max_chapter(conn, at.book)?;
    if at.chapter < max_ch {
        return Ok(Ref {
            book: at.book,
            chapter: at.chapter + 1,
            verse: 1,
        });
    }
    let Some(next_book) = books.iter().find(|b| b.id > at.book) else {
        return Ok(Ref {
            book: at.book,
            chapter: at.chapter,
            verse: 1,
        });
    };
    Ok(Ref {
        book: next_book.id,
        chapter: 1,
        verse: 1,
    })
}

pub fn prev_chapter(
    conn: &rusqlite::Connection,
    books: &[Book],
    at: Ref,
) -> Result<Ref, bible_app_db::DbError> {
    if at.chapter > 1 {
        return Ok(Ref {
            book: at.book,
            chapter: at.chapter - 1,
            verse: 1,
        });
    }
    let prev = books.iter().rev().find(|b| b.id < at.book);
    let Some(prev) = prev else {
        return Ok(Ref {
            book: at.book,
            chapter: 1,
            verse: 1,
        });
    };
    let ch = bible_app_db::max_chapter(conn, prev.id)?;
    Ok(Ref {
        book: prev.id,
        chapter: ch,
        verse: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn books() -> Vec<Book> {
        vec![
            Book {
                id: 1,
                abbrev: "Ge".into(),
                name: "Genesis".into(),
            },
            Book {
                id: 43,
                abbrev: "Joh".into(),
                name: "John".into(),
            },
            Book {
                id: 62,
                abbrev: "1Jo".into(),
                name: "1 John".into(),
            },
        ]
    }

    fn cur() -> Ref {
        Ref {
            book: 1,
            chapter: 1,
            verse: 1,
        }
    }

    #[test]
    fn parses_full_and_abbrev() {
        let b = books();
        assert_eq!(
            parse_ref("John 3:16", &b, cur()).unwrap(),
            Ref {
                book: 43,
                chapter: 3,
                verse: 16
            }
        );
        assert_eq!(
            parse_ref("jn 3:16", &b, cur()).unwrap(),
            Ref {
                book: 43,
                chapter: 3,
                verse: 16
            }
        );
        assert_eq!(
            parse_ref("Genesis 1", &b, cur()).unwrap(),
            Ref {
                book: 1,
                chapter: 1,
                verse: 1
            }
        );
        assert_eq!(
            parse_ref("3:16", &b, cur()).unwrap(),
            Ref {
                book: 1,
                chapter: 3,
                verse: 16
            }
        );
    }

    #[test]
    fn one_john_not_john() {
        let b = books();
        assert_eq!(parse_ref("1 John 1:1", &b, cur()).unwrap().book, 62);
    }

    #[test]
    fn formats_ref() {
        let b = books();
        assert_eq!(
            format_ref(
                &b,
                Ref {
                    book: 43,
                    chapter: 3,
                    verse: 16
                }
            ),
            "John 3:16"
        );
    }

    #[test]
    fn stack_sections_records_heading_offsets() {
        let stacked = stack_sections(&[
            ("Genesis 1:1", "In the beginning"),
            ("Genesis 1:3", "And God said"),
        ]);
        assert!(stacked.text.starts_with("Genesis 1:1\n\nIn the beginning"));
        assert_eq!(stacked.heading_at.len(), 2);
        assert_eq!(stacked.heading_len[0], "Genesis 1:1".chars().count() as i32);
        let second = stacked.heading_at[1] as usize;
        let len = stacked.heading_len[1] as usize;
        let head: String = stacked.text.chars().skip(second).take(len).collect();
        assert_eq!(head, "Genesis 1:3");
    }

    fn r(book: u8, chapter: u8, verse: u8) -> Ref {
        Ref {
            book,
            chapter,
            verse,
        }
    }

    fn range(text: &str) -> Option<(Ref, Ref)> {
        parse_range(text, &books(), r(43, 3, 1)).map(|v| (v.from, v.to))
    }

    #[test]
    fn parses_word_study_ranges() {
        assert_eq!(range("John 15"), Some((r(43, 15, 1), r(43, 15, END))));
        assert_eq!(range("John 13-17"), Some((r(43, 13, 1), r(43, 17, END))));
        assert_eq!(range("John 15:1–8"), Some((r(43, 15, 1), r(43, 15, 8))));
        assert_eq!(range("Gen 1:1-2:3"), Some((r(1, 1, 1), r(1, 2, 3))));
        assert_eq!(range("1 John"), Some((r(62, 1, 1), r(62, END, END))));
        assert_eq!(range("1 John 4:7 - 5:3"), Some((r(62, 4, 7), r(62, 5, 3))));
        assert_eq!(
            range("Genesis 50 — John 2"),
            Some((r(1, 50, 1), r(43, 2, END)))
        );
        assert_eq!(range("15:1-8"), Some((r(43, 15, 1), r(43, 15, 8))));
        assert_eq!(range("John 3:16"), Some((r(43, 3, 16), r(43, 3, 16))));
        assert_eq!(range("John 5-3"), None);
        assert_eq!(range("Nowhere 1"), None);
        assert_eq!(range(""), None);
        assert_eq!(range("John 15-"), None);
    }

    #[test]
    fn formats_word_study_ranges() {
        let b = books();
        let last_ch = |_| 21;
        let last_v = |_, _| 25;
        let f = |from, to| format_range(&b, VerseRange { from, to }, last_ch, last_v);
        assert_eq!(f(r(43, 15, 1), r(43, 15, END)), "John 15");
        assert_eq!(f(r(43, 13, 1), r(43, 17, 25)), "John 13–17");
        assert_eq!(f(r(43, 1, 1), r(43, END, END)), "John");
        assert_eq!(f(r(43, 15, 1), r(43, 15, 8)), "John 15:1–8");
        assert_eq!(f(r(43, 3, 16), r(43, 3, 16)), "John 3:16");
        assert_eq!(f(r(1, 1, 1), r(1, 2, 3)), "Genesis 1:1–2:3");
        assert_eq!(f(r(1, 50, 1), r(43, 2, END)), "Genesis 50 – John 2");
    }

    #[test]
    fn verse_range_bounds() {
        let v = VerseRange {
            from: r(43, 15, 4),
            to: r(43, 16, 2),
        };
        assert!(v.contains(r(43, 15, 30)));
        assert!(!v.contains(r(43, 15, 3)));
        assert!(v.touches_chapter(43, 16));
        assert!(!v.touches_chapter(43, 17));
        assert!(VerseRange::chapter(43, 15).is_chapter());
        assert!(!v.is_chapter());
    }

    #[test]
    fn section_offset_uses_the_covering_verse() {
        let verses = [1, 3, 6];
        let offsets = [0, 40, 80];
        assert_eq!(section_offset(&verses, &offsets, 1), Some(0));
        assert_eq!(section_offset(&verses, &offsets, 4), Some(40));
        assert_eq!(section_offset(&verses, &offsets, 9), Some(80));
        assert_eq!(section_offset(&[], &[], 1), None);
    }
}
