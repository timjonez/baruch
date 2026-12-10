use baruch_db::{self, Book, VerseIndex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ref {
    pub book: u8,
    pub chapter: u8,
    pub verse: u8,
}

#[derive(Clone, Copy)]
pub struct ReferenceLookup<'a> {
    pub books: &'a [Book],
    pub verses: &'a VerseIndex,
}

impl ReferenceLookup<'_> {
    pub fn contains(self, at: Ref) -> bool {
        self.verses.contains(&(at.book, at.chapter, at.verse))
    }
}

pub fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{000b}' | '\u{000c}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

/// Parse an existing reference such as "John 3:16", "Jn 3:16", "Genesis 1", or "3:16".
pub fn parse_ref(input: &str, references: ReferenceLookup<'_>, current: Ref) -> Option<Ref> {
    let input = input.trim();
    if input.is_empty() || input.contains(is_line_break) {
        return None;
    }

    let (book_part, rest) = split_book_and_nums(input);
    let (chapter, verse) = parse_chapter_verse(rest)?;

    let book = if book_part.is_empty() {
        current.book
    } else {
        match_book(book_part, references.books)?
    };

    let at = Ref {
        book,
        chapter,
        verse,
    };
    references.contains(at).then_some(at)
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

fn parse_chapter_verse(rest: &str) -> Option<(u8, u8)> {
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
        _ => None,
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

pub fn match_book(query: &str, books: &[Book]) -> Option<u8> {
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

    pub fn words(&self) -> baruch_db::WordRange {
        baruch_db::WordRange {
            from: (self.from.book, self.from.chapter, self.from.verse),
            to: (self.to.book, self.to.chapter, self.to.verse),
        }
    }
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

pub fn book_name(books: &[Book], book: u8) -> &str {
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
) -> Result<Ref, baruch_db::DbError> {
    let max_ch = baruch_db::max_chapter(conn, at.book)?;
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
) -> Result<Ref, baruch_db::DbError> {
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
    let ch = baruch_db::max_chapter(conn, prev.id)?;
    Ok(Ref {
        book: prev.id,
        chapter: ch,
        verse: 1,
    })
}

#[cfg(test)]
pub fn test_references() -> ReferenceLookup<'static> {
    static BIBLE: std::sync::OnceLock<(Vec<Book>, VerseIndex)> = std::sync::OnceLock::new();
    let (books, verses) = BIBLE.get_or_init(|| {
        let books = [
            (1, "Ge", "Genesis"),
            (2, "Ex", "Exodus"),
            (3, "Le", "Leviticus"),
            (4, "Nu", "Numbers"),
            (5, "De", "Deuteronomy"),
            (6, "Jos", "Joshua"),
            (9, "1Sa", "1 Samuel"),
            (10, "2Sa", "2 Samuel"),
            (11, "1Ki", "1 Kings"),
            (13, "1Ch", "1 Chronicles"),
            (14, "2Ch", "2 Chronicles"),
            (18, "Job", "Job"),
            (19, "Ps", "Psalms"),
            (20, "Pr", "Proverbs"),
            (23, "Isa", "Isaiah"),
            (35, "Hab", "Habakkuk"),
            (40, "Mt", "Matthew"),
            (41, "Mr", "Mark"),
            (43, "Joh", "John"),
            (44, "Ac", "Acts"),
            (45, "Ro", "Romans"),
            (46, "1Co", "1 Corinthians"),
            (50, "Php", "Philippians"),
            (52, "1Th", "1 Thessalonians"),
            (58, "Heb", "Hebrews"),
            (61, "2Pe", "2 Peter"),
            (62, "1Jo", "1 John"),
            (63, "2Jo", "2 John"),
            (64, "3Jo", "3 John"),
        ]
        .into_iter()
        .map(|(id, abbrev, name)| Book {
            id,
            abbrev: abbrev.into(),
            name: name.into(),
        })
        .collect();
        // Only the chapters cited by the parser and layout fixtures.
        let chapters: &[(u8, &[(u8, u8)])] = &[
            (1, &[(1, 31), (2, 25), (3, 24), (4, 26)]),
            (2, &[(20, 26), (21, 36), (31, 18)]),
            (3, &[(4, 35), (6, 30)]),
            (5, &[(4, 49)]),
            (9, &[(2, 36), (16, 23), (24, 22), (26, 25)]),
            (10, &[(1, 27)]),
            (11, &[(3, 28)]),
            (13, &[(16, 43)]),
            (14, &[(22, 12)]),
            (18, &[(1, 22), (26, 14), (31, 40)]),
            (19, &[(17, 15), (34, 22), (39, 13), (104, 35), (119, 176)]),
            (20, &[(3, 35), (8, 36), (16, 33)]),
            (23, &[(45, 25)]),
            (35, &[(3, 19)]),
            (40, &[(2, 23), (5, 48), (6, 34), (16, 28), (23, 39), (24, 51), (26, 75)]),
            (41, &[(13, 37)]),
            (
                43,
                &[
                    (1, 51), (2, 25), (3, 36), (5, 47), (6, 71), (7, 53), (8, 59), (9, 41),
                    (10, 42), (11, 57), (12, 50), (14, 31), (15, 27), (20, 31), (21, 25),
                ],
            ),
            (44, &[(2, 47)]),
            (45, &[(13, 14)]),
            (46, &[(3, 23)]),
            (50, &[(1, 30)]),
            (52, &[(4, 18)]),
            (58, &[(1, 14)]),
            (61, &[(1, 21)]),
            (62, &[(1, 10), (5, 21)]),
            (63, &[(1, 13)]),
            (64, &[(1, 14)]),
        ];
        let mut verses = VerseIndex::new();
        for &(book, chapters) in chapters {
            for &(chapter, last) in chapters {
                verses.extend((1..=last).map(|verse| (book, chapter, verse)));
            }
        }
        (books, verses)
    });
    ReferenceLookup { books, verses }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn books() -> &'static [Book] {
        test_references().books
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
        let refs = test_references();
        assert_eq!(
            parse_ref("John 3:16", refs, cur()).unwrap(),
            Ref {
                book: 43,
                chapter: 3,
                verse: 16
            }
        );
        assert_eq!(
            parse_ref("jn 3:16", refs, cur()).unwrap(),
            Ref {
                book: 43,
                chapter: 3,
                verse: 16
            }
        );
        assert_eq!(
            parse_ref("Genesis 1", refs, cur()).unwrap(),
            Ref {
                book: 1,
                chapter: 1,
                verse: 1
            }
        );
        assert_eq!(
            parse_ref("3:16", refs, cur()).unwrap(),
            Ref {
                book: 1,
                chapter: 3,
                verse: 16
            }
        );
    }

    #[test]
    fn one_john_not_john() {
        let at = parse_ref("1 John 1:1", test_references(), cur());
        assert_eq!(at, Some(r(62, 1, 1)));
    }

    #[test]
    fn rejects_nonexistent_and_multiline_references() {
        let refs = test_references();
        let john = r(43, 1, 1);
        for input in ["John 39", "21:26", "John 0:1", "John 1:0", "John\n21"] {
            assert_eq!(parse_ref(input, refs, john), None, "{input:?}");
        }
        assert_eq!(parse_ref("21:25", refs, john), Some(r(43, 21, 25)));
    }

    #[test]
    fn formats_ref() {
        let b = books();
        assert_eq!(
            format_ref(
                b,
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

    #[test]
    fn formats_word_study_ranges() {
        let b = books();
        let last_ch = |_| 21;
        let last_v = |_, _| 25;
        let f = |from, to| format_range(b, VerseRange { from, to }, last_ch, last_v);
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
