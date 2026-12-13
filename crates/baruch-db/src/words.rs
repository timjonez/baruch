//! English word counts for Word Study.
//!
//! The index is derived from `verses` and `verse_words`. It is built once
//! (shipped in the library, or on first open of an older copy) so that any
//! verse range can be counted with a few indexed sums.

use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

use crate::DbError;

/// Bump when tokenizing, word families, or the stop list change.
pub const WORD_INDEX_VERSION: &str = "2";

const FORMS: &str = include_str!("../../../data/kjv-forms.tsv");
const STOPWORDS: &str = include_str!("../../../data/kjv-stopwords.txt");

/// Key in a row's Strong's breakdown for words with no Strong's number.
pub const UNTAGGED: &str = "";
/// Key in a row's Strong's breakdown for supplied (italic) words.
pub const SUPPLIED: &str = "[supplied]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Text,
    /// Inside `[...]`: words the translators supplied, printed in italics.
    Supplied,
    /// A `<<...>>` heading at the start of a verse, such as a Psalm title.
    Title,
    /// A `<<...>>` colophon after an epistle. Not counted.
    Subscription,
}

/// One word in a stored verse. Offsets are in chars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub surface: String,
    pub region: Region,
    /// First word of the verse or after punctuation, where a capital may only
    /// mark the position ("And", "said, Behold") and not the word.
    pub clause_start: bool,
}

/// Punctuation after which the KJV may capitalize the next word: sentences,
/// and quoted speech after a comma or colon ("And God said, Let there be light").
pub fn opens_clause(c: char) -> bool {
    matches!(c, '.' | '?' | '!' | ':' | ';' | ',')
}

pub fn tokenize(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    tokenize_chars(&chars)
}

/// Words in stored KJV markup: `[supplied]`, `{notes}` (skipped), and
/// `<<titles>>`. Internal apostrophes and hyphens join a word (God's, God-ward).
pub fn tokenize_chars(chars: &[char]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut brace = 0u32;
    let mut bracket = 0u32;
    let mut angle: Option<Region> = None;
    let mut boundary = true;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '<' && chars.get(i + 1) == Some(&'<') {
            angle = Some(if out.is_empty() {
                Region::Title
            } else {
                Region::Subscription
            });
            i += 2;
            continue;
        }
        if c == '>' && chars.get(i + 1) == Some(&'>') {
            angle = None;
            i += 2;
            continue;
        }
        match c {
            '{' => {
                brace += 1;
                i += 1;
                continue;
            }
            '}' => {
                brace = brace.saturating_sub(1);
                i += 1;
                continue;
            }
            _ => {}
        }
        if brace > 0 {
            i += 1;
            continue;
        }
        match c {
            '[' => {
                bracket += 1;
                i += 1;
                continue;
            }
            ']' => {
                bracket = bracket.saturating_sub(1);
                i += 1;
                continue;
            }
            _ => {}
        }
        if !c.is_alphabetic() {
            boundary |= opens_clause(c);
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i + 1;
        while j < chars.len() {
            let d = chars[j];
            if d.is_alphabetic() {
                j += 1;
            } else if matches!(d, '\'' | '’' | '-')
                && chars.get(j + 1).is_some_and(|n| n.is_alphabetic())
            {
                j += 2;
            } else {
                break;
            }
        }
        let region = angle.unwrap_or(if bracket > 0 {
            Region::Supplied
        } else {
            Region::Text
        });
        out.push(Token {
            start,
            end: j,
            surface: chars[start..j].iter().collect(),
            region,
            clause_start: boundary,
        });
        boundary = false;
        i = j;
    }
    out
}

/// The form a word is counted under, when its case settles it: LORD, God and
/// god are three words. `None` for a capitalized word at the start of a verse
/// or clause, where the capital may only mark the position ("And", "Behold");
/// [`term_of`] settles those.
pub fn written_term(surface: &str, clause_start: bool) -> Option<String> {
    let surface = surface.replace('’', "'");
    let capital = surface.chars().next().is_some_and(char::is_uppercase);
    let letters = surface.chars().filter(|c| c.is_alphabetic()).count();
    let all_caps = letters >= 2 && !surface.chars().any(char::is_lowercase);
    if clause_start && capital && !all_caps {
        None
    } else {
        Some(surface)
    }
}

/// The counted form of a word. Case is kept (LORD, God, god), except that a
/// capital at the start of a verse or clause goes to whichever spelling the
/// word takes elsewhere: "And" counts as and, but a verse-initial "God" stays
/// God. `seen` counts each form; a capital wins ties and unseen words.
pub fn term_of(surface: &str, clause_start: bool, seen: &HashMap<String, i64>) -> String {
    if let Some(term) = written_term(surface, clause_start) {
        return term;
    }
    let capital = surface.replace('’', "'");
    let lower = capital.to_lowercase();
    let count = |t: &str| seen.get(t).copied().unwrap_or(0);
    if count(&lower) > count(&capital) {
        lower
    } else {
        capital
    }
}

/// Where in a clause a highlighted word form may match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormAt {
    Anywhere,
    /// Only as the first word of a verse or clause: "And" for the form and.
    ClauseStart,
    /// Not as the first word: a verse-initial "Lord" that counts as lord.
    MidClause,
}

/// Spellings to highlight for word-study forms, so the passage marks exactly
/// the words counted under them. Matching is case-sensitive. Without
/// `match_case`, a form also marks its other spelling (god marks God), but not
/// a word printed in capitals (LORD).
pub fn highlight_forms(
    conn: &Connection,
    forms: &[String],
    match_case: bool,
) -> Result<Vec<(String, FormAt)>, DbError> {
    if !match_case {
        let mut out: Vec<(String, FormAt)> = Vec::new();
        for form in forms {
            let lower = fold_case(form);
            let mut chars = lower.chars();
            let capital: String = match chars.next() {
                Some(h) => h.to_uppercase().chain(chars).collect(),
                None => continue,
            };
            for f in [form.clone(), lower, capital] {
                if !out.iter().any(|(o, _)| *o == f) {
                    out.push((f, FormAt::Anywhere));
                }
            }
        }
        return Ok(out);
    }
    let mut stmt = conn.prepare("SELECT n + supplied + title FROM word_terms WHERE form = ?1")?;
    let mut count = |t: &str| -> Result<i64, DbError> {
        Ok(stmt.query_row([t], |r| r.get(0)).optional()?.unwrap_or(0))
    };
    let mut out = Vec::new();
    for form in forms {
        let (first, rest) = match form.split_once(' ') {
            Some((a, b)) => (a, Some(b)),
            None => (form.as_str(), None),
        };
        let mut chars = first.chars();
        let Some(head) = chars.next() else { continue };
        let tail = chars.as_str();
        let with_rest = |w: String| match rest {
            Some(r) => format!("{w} {r}"),
            None => w,
        };
        if head.is_lowercase() {
            let capital: String = head.to_uppercase().chain(tail.chars()).collect();
            out.push((form.clone(), FormAt::Anywhere));
            if count(first)? > count(&capital)? {
                out.push((with_rest(capital), FormAt::ClauseStart));
            }
        } else if head.is_uppercase() && tail.chars().any(char::is_lowercase) {
            let lower = first.to_lowercase();
            let at = if count(&lower)? > count(first)? {
                FormAt::MidClause
            } else {
                FormAt::Anywhere
            };
            out.push((form.clone(), at));
        } else {
            out.push((form.clone(), FormAt::Anywhere));
        }
    }
    Ok(out)
}

/// Every counted form with its Bible-wide total, for [`term_of`].
fn form_counts(conn: &Connection) -> Result<HashMap<String, i64>, DbError> {
    let mut stmt = conn.prepare("SELECT form, n + supplied + title FROM word_terms")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn overrides() -> HashMap<&'static str, &'static str> {
    FORMS
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut parts = l.split('\t');
            Some((parts.next()?.trim(), parts.next()?.trim()))
        })
        .collect()
}

pub fn stopwords() -> HashSet<&'static str> {
    STOPWORDS
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

struct Families<'a> {
    vocab: &'a HashMap<String, i64>,
    overrides: HashMap<&'static str, &'static str>,
}

const RULES: &[(&str, &str)] = &[
    ("iedst", "y"),
    ("ieth", "y"),
    ("iest", "y"),
    ("ied", "y"),
    ("ies", "y"),
    ("edst", ""),
    ("eth", ""),
    ("est", ""),
    ("ing", ""),
    ("ed", ""),
    ("es", ""),
    ("s", ""),
];

impl Families<'_> {
    /// Capitalized forms (names, God, Lord) keep their own family, apart from
    /// the lowercase words: gods belongs with god, not God.
    fn proper(&self, term: &str) -> bool {
        term.chars().next().is_some_and(char::is_uppercase)
    }

    fn known(&self, cand: &str, term: &str) -> bool {
        cand != term
            && cand.chars().count() >= 3
            && self.vocab.contains_key(cand)
            && !self.proper(cand)
    }

    fn family(&self, term: &str) -> String {
        self.family_depth(term, 0)
    }

    fn family_depth(&self, term: &str, depth: u8) -> String {
        if depth > 4 {
            return term.to_string();
        }
        if !term.chars().any(char::is_lowercase) && term.chars().any(char::is_alphabetic) {
            return term.strip_suffix("'S").unwrap_or(term).to_string();
        }
        if let Some(fam) = self.overrides.get(term) {
            return (*fam).to_string();
        }
        if let Some(base) = term.strip_suffix("'s") {
            return self.family_depth(base, depth + 1);
        }
        if let Some(base) = term.strip_suffix("s'") {
            return self.family_depth(&format!("{base}s"), depth + 1);
        }
        if self.proper(term) {
            return term.to_string();
        }
        for (suffix, replace) in RULES {
            let Some(stem) = term.strip_suffix(suffix) else {
                continue;
            };
            if !replace.is_empty() {
                let cand = format!("{stem}{replace}");
                if self.known(&cand, term) {
                    return self.family_depth(&cand, depth + 1);
                }
                continue;
            }
            if stem.chars().count() < 3 {
                continue;
            }
            if *suffix == "s" && (stem.ends_with('s') || stem.ends_with('u') || stem.ends_with('i'))
            {
                continue;
            }
            if *suffix == "es"
                && !["s", "x", "z", "ch", "sh", "o"]
                    .iter()
                    .any(|end| stem.ends_with(end))
            {
                continue;
            }
            let mut cands = Vec::new();
            if *suffix != "s" && *suffix != "es" {
                cands.push(format!("{stem}e"));
            }
            cands.push(stem.to_string());
            let chars: Vec<char> = stem.chars().collect();
            if chars.len() >= 4 {
                let last = chars[chars.len() - 1];
                if last == chars[chars.len() - 2] && last != 'l' && last != 's' {
                    cands.push(chars[..chars.len() - 1].iter().collect());
                }
            }
            for cand in cands {
                if self.known(&cand, term) {
                    return self.family_depth(&cand, depth + 1);
                }
            }
        }
        term.to_string()
    }
}

pub(crate) const WORD_SCHEMA: &str = r#"
    CREATE TABLE IF NOT EXISTS word_terms (
        id       INTEGER PRIMARY KEY,
        form     TEXT NOT NULL UNIQUE,
        family   TEXT NOT NULL,
        common   INTEGER NOT NULL,
        n        INTEGER NOT NULL,
        supplied INTEGER NOT NULL,
        title    INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS word_terms_family ON word_terms(family);
    CREATE TABLE IF NOT EXISTS word_verses (
        vid      INTEGER PRIMARY KEY,
        book     INTEGER NOT NULL,
        chapter  INTEGER NOT NULL,
        verse    INTEGER NOT NULL,
        n        INTEGER NOT NULL,
        supplied INTEGER NOT NULL,
        title    INTEGER NOT NULL,
        UNIQUE (book, chapter, verse)
    );
    CREATE TABLE IF NOT EXISTS word_counts (
        vid      INTEGER NOT NULL,
        term     INTEGER NOT NULL,
        n        INTEGER NOT NULL,
        supplied INTEGER NOT NULL,
        title    INTEGER NOT NULL,
        PRIMARY KEY (vid, term)
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS word_counts_term ON word_counts(term, vid);
    CREATE TABLE IF NOT EXISTS word_codes (
        vid  INTEGER NOT NULL,
        term INTEGER NOT NULL,
        code  TEXT NOT NULL,
        n     INTEGER NOT NULL,
        title INTEGER NOT NULL,
        PRIMARY KEY (vid, term, code)
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS word_book_terms (
        book     INTEGER NOT NULL,
        term     INTEGER NOT NULL,
        n        INTEGER NOT NULL,
        supplied INTEGER NOT NULL,
        title    INTEGER NOT NULL,
        PRIMARY KEY (book, term)
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS word_books (
        book     INTEGER PRIMARY KEY,
        n        INTEGER NOT NULL,
        supplied INTEGER NOT NULL,
        title    INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS word_strongs (
        code   TEXT PRIMARY KEY,
        n      INTEGER NOT NULL,
        common INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS word_book_strongs (
        book INTEGER NOT NULL,
        code TEXT NOT NULL,
        n    INTEGER NOT NULL,
        PRIMARY KEY (book, code)
    ) WITHOUT ROWID;
"#;

/// Build the word index when it is missing or was built by older rules.
pub fn ensure_word_index(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(WORD_SCHEMA)?;
    let version = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'word_index_version'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    let verses: i64 = conn.query_row("SELECT COUNT(*) FROM verses", [], |r| r.get(0))?;
    let indexed: i64 = conn.query_row("SELECT COUNT(*) FROM word_verses", [], |r| r.get(0))?;
    if version.as_deref() != Some(WORD_INDEX_VERSION) || verses != indexed {
        rebuild_word_index(conn)?;
    }
    Ok(())
}

pub fn rebuild_word_index(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(WORD_SCHEMA)?;
    conn.execute_batch("BEGIN")?;
    let result = build(conn);
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

type VerseKey = (u8, u8, u8);

struct SpanRow {
    start: usize,
    end: usize,
    codes: Vec<String>,
}

fn load_spans(conn: &Connection) -> Result<HashMap<VerseKey, Vec<SpanRow>>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT book, chapter, verse, start, end_pos, strongs FROM verse_words
         ORDER BY book, chapter, verse, i",
    )?;
    let mut rows = stmt.query([])?;
    let mut out: HashMap<VerseKey, Vec<SpanRow>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let key: VerseKey = (row.get(0)?, row.get(1)?, row.get(2)?);
        let start: i64 = row.get(3)?;
        let end: i64 = row.get(4)?;
        let codes: String = row.get(5)?;
        if start < 0 || end <= start {
            continue;
        }
        let mut list: Vec<String> = Vec::new();
        for code in codes.split_whitespace() {
            if !list.iter().any(|c| c == code) {
                list.push(code.to_string());
            }
        }
        out.entry(key).or_default().push(SpanRow {
            start: start as usize,
            end: end as usize,
            codes: list,
        });
    }
    Ok(out)
}

#[derive(Default, Clone, Copy)]
struct Tally {
    n: i64,
    supplied: i64,
    title: i64,
}

impl Tally {
    fn add(&mut self, region: Region) {
        match region {
            Region::Text => self.n += 1,
            Region::Supplied => self.supplied += 1,
            Region::Title => self.title += 1,
            Region::Subscription => {}
        }
    }

    fn plus(&mut self, other: Tally) {
        self.n += other.n;
        self.supplied += other.supplied;
        self.title += other.title;
    }
}

fn build(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(
        "DELETE FROM word_terms; DELETE FROM word_verses; DELETE FROM word_counts;
         DELETE FROM word_codes; DELETE FROM word_book_terms; DELETE FROM word_books;
         DELETE FROM word_strongs; DELETE FROM word_book_strongs;",
    )?;
    let verses: Vec<(u8, u8, u8, String)> = {
        let mut stmt = conn.prepare(
            "SELECT book, chapter, verse, text FROM verses ORDER BY book, chapter, verse",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let spans = load_spans(conn)?;

    let raw: Vec<Vec<Token>> = verses
        .iter()
        .map(|(_, _, _, text)| {
            tokenize(text)
                .into_iter()
                .filter(|t| t.region != Region::Subscription)
                .collect()
        })
        .collect();
    // Spellings away from clause starts decide the case of words that begin one.
    let mut written: HashMap<String, i64> = HashMap::new();
    for t in raw.iter().flatten() {
        if let Some(term) = written_term(&t.surface, t.clause_start) {
            *written.entry(term).or_default() += 1;
        }
    }
    let mut vocab: HashMap<String, i64> = HashMap::new();
    let tokenized: Vec<Vec<(String, Region, usize)>> = raw
        .iter()
        .map(|toks| {
            toks.iter()
                .map(|t| {
                    let term = term_of(&t.surface, t.clause_start, &written);
                    *vocab.entry(term.clone()).or_default() += 1;
                    (term, t.region, t.start)
                })
                .collect()
        })
        .collect();

    let families = Families {
        vocab: &vocab,
        overrides: overrides(),
    };
    let stop = stopwords();
    let mut terms: Vec<&String> = vocab.keys().collect();
    terms.sort();
    let ids: HashMap<&str, i64> = terms
        .iter()
        .enumerate()
        .map(|(i, t)| (t.as_str(), i as i64 + 1))
        .collect();
    let common: Vec<bool> = terms
        .iter()
        .map(|t| stop.contains(t.to_lowercase().as_str()))
        .collect();

    let mut term_totals: Vec<Tally> = vec![Tally::default(); terms.len() + 1];
    let mut book_terms: HashMap<(u8, i64), Tally> = HashMap::new();
    let mut book_sizes: HashMap<u8, Tally> = HashMap::new();
    let mut book_strongs: HashMap<(u8, String), i64> = HashMap::new();
    // Spans per code, and spans whose words are all common words.
    let mut code_spans: HashMap<String, (i64, i64)> = HashMap::new();

    {
        let mut ins_verse = conn.prepare(
            "INSERT INTO word_verses (vid, book, chapter, verse, n, supplied, title)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut ins_count = conn.prepare(
            "INSERT INTO word_counts (vid, term, n, supplied, title) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let mut ins_code = conn.prepare(
            "INSERT INTO word_codes (vid, term, code, n, title) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let empty: Vec<SpanRow> = Vec::new();
        for (idx, ((book, chapter, verse, _), toks)) in verses.iter().zip(&tokenized).enumerate() {
            let vid = idx as i64 + 1;
            let verse_spans = spans.get(&(*book, *chapter, *verse)).unwrap_or(&empty);
            let mut size = Tally::default();
            let mut counts: HashMap<i64, Tally> = HashMap::new();
            let mut codes: HashMap<(i64, &str), (i64, i64)> = HashMap::new();
            for (term, region, start) in toks {
                let id = ids[term.as_str()];
                size.add(*region);
                counts.entry(id).or_default().add(*region);
                if *region == Region::Supplied {
                    continue;
                }
                let bump = |slot: &mut (i64, i64)| {
                    if *region == Region::Title {
                        slot.1 += 1;
                    } else {
                        slot.0 += 1;
                    }
                };
                match verse_spans
                    .iter()
                    .find(|s| *start >= s.start && *start < s.end)
                {
                    Some(span) => {
                        for code in &span.codes {
                            bump(codes.entry((id, code.as_str())).or_default());
                        }
                    }
                    None => bump(codes.entry((id, UNTAGGED)).or_default()),
                }
            }
            for span in verse_spans {
                let inside: Vec<i64> = toks
                    .iter()
                    .filter(|(_, region, start)| {
                        *region != Region::Supplied && *start >= span.start && *start < span.end
                    })
                    .map(|(term, _, _)| ids[term.as_str()])
                    .collect();
                let all_common =
                    !inside.is_empty() && inside.iter().all(|id| common[*id as usize - 1]);
                for code in &span.codes {
                    *book_strongs.entry((*book, code.clone())).or_default() += 1;
                    let entry = code_spans.entry(code.clone()).or_default();
                    entry.0 += 1;
                    if all_common {
                        entry.1 += 1;
                    }
                }
            }
            ins_verse.execute(params![
                vid,
                book,
                chapter,
                verse,
                size.n,
                size.supplied,
                size.title
            ])?;
            book_sizes.entry(*book).or_default().plus(size);
            for (id, tally) in &counts {
                ins_count.execute(params![vid, id, tally.n, tally.supplied, tally.title])?;
                term_totals[*id as usize].plus(*tally);
                book_terms.entry((*book, *id)).or_default().plus(*tally);
            }
            for ((id, code), (n, title)) in &codes {
                ins_code.execute(params![vid, id, code, n, title])?;
            }
        }
    }

    {
        let mut ins = conn.prepare(
            "INSERT INTO word_terms (id, form, family, common, n, supplied, title)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (i, term) in terms.iter().enumerate() {
            let id = i as i64 + 1;
            let t = term_totals[id as usize];
            ins.execute(params![
                id,
                term,
                families.family(term),
                common[i],
                t.n,
                t.supplied,
                t.title
            ])?;
        }
        let mut ins = conn.prepare(
            "INSERT INTO word_book_terms (book, term, n, supplied, title) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for ((book, id), t) in &book_terms {
            ins.execute(params![book, id, t.n, t.supplied, t.title])?;
        }
        let mut ins = conn
            .prepare("INSERT INTO word_books (book, n, supplied, title) VALUES (?1, ?2, ?3, ?4)")?;
        for (book, t) in &book_sizes {
            ins.execute(params![book, t.n, t.supplied, t.title])?;
        }
        let mut ins =
            conn.prepare("INSERT INTO word_book_strongs (book, code, n) VALUES (?1, ?2, ?3)")?;
        for ((book, code), n) in &book_strongs {
            ins.execute(params![book, code, n])?;
        }
        let mut ins =
            conn.prepare("INSERT INTO word_strongs (code, n, common) VALUES (?1, ?2, ?3)")?;
        for (code, (n, all_common)) in &code_spans {
            ins.execute(params![code, n, all_common * 2 > *n])?;
        }
    }
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('word_index_version', ?1)",
        [WORD_INDEX_VERSION],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Queries

/// Inclusive verse range. `to.2 == 255` reaches the end of that chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordRange {
    pub from: VerseKey,
    pub to: VerseKey,
}

impl WordRange {
    pub fn contains(&self, at: VerseKey) -> bool {
        at >= self.from && at <= self.to
    }

    pub fn books(&self) -> (u8, u8) {
        (self.from.0, self.to.0)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WordGroup {
    #[default]
    Form,
    Family,
    Strongs,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Baseline {
    #[default]
    Book,
    Bible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordOpts {
    pub group: WordGroup,
    pub hide_common: bool,
    /// Keep God and god apart. Off folds them together; LORD and GOD, printed
    /// in capitals, stay apart either way.
    pub match_case: bool,
    /// Count `[supplied]` words.
    pub supplied: bool,
    /// Count Psalm titles and other verse headings.
    pub titles: bool,
    pub baseline: Baseline,
}

impl Default for WordOpts {
    fn default() -> Self {
        Self {
            group: WordGroup::Form,
            hide_common: true,
            match_case: true,
            supplied: false,
            titles: true,
            baseline: Baseline::Book,
        }
    }
}

impl WordOpts {
    fn pick(&self, t: Tally) -> i64 {
        t.n + if self.supplied { t.supplied } else { 0 } + if self.titles { t.title } else { 0 }
    }

    fn sum_sql(&self, prefix: &str) -> String {
        let mut s = format!("{prefix}n");
        if self.supplied {
            s.push_str(&format!(" + {prefix}supplied"));
        }
        if self.titles {
            s.push_str(&format!(" + {prefix}title"));
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WordRow {
    /// Form, family headword, or Strong's code.
    pub key: String,
    /// Strong's lemma, for Strong's rows.
    pub gloss: String,
    pub count: i64,
    /// Count in the baseline (book or Bible).
    pub baseline: i64,
    pub per_k: f64,
    /// Signed log-likelihood against the rest of the baseline. Positive when
    /// the word is more frequent here.
    pub keyness: f64,
    /// Forms counted in this row, most frequent first.
    pub forms: Vec<(String, i64)>,
    /// Strong's codes behind the English, most frequent first. Uses
    /// [`UNTAGGED`] and [`SUPPLIED`] for words without a code.
    pub codes: Vec<(String, i64)>,
    pub common: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WordStats {
    pub words: i64,
    pub verses: i64,
    pub baseline_words: i64,
    pub rows: Vec<WordRow>,
}

/// Dunning's G² for a count `a` in `c` words against `big_a` in `big_d`
/// words, where the range is part of the baseline. Signed by direction.
pub fn keyness(a: i64, c: i64, big_a: i64, big_d: i64) -> f64 {
    let b = (big_a - a).max(0) as f64;
    let d = (big_d - c) as f64;
    let (a, c) = (a as f64, c as f64);
    if c <= 0.0 || d <= 0.0 || a + b <= 0.0 {
        return 0.0;
    }
    let e1 = c * (a + b) / (c + d);
    let e2 = d * (a + b) / (c + d);
    let part = |o: f64, e: f64| {
        if o > 0.0 && e > 0.0 {
            o * (o / e).ln()
        } else {
            0.0
        }
    };
    let g = 2.0 * (part(a, e1) + part(b, e2));
    if a / c < b / d {
        -g
    } else {
        g
    }
}

fn vid_bounds(conn: &Connection, range: WordRange) -> Result<Option<(i64, i64)>, DbError> {
    let (lo, hi): (Option<i64>, Option<i64>) = conn.query_row(
        "SELECT MIN(vid), MAX(vid) FROM word_verses
         WHERE (book, chapter, verse) >= (?1, ?2, ?3) AND (book, chapter, verse) <= (?4, ?5, ?6)",
        params![
            range.from.0,
            range.from.1,
            range.from.2,
            range.to.0,
            range.to.1,
            range.to.2
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(lo.zip(hi))
}

struct TermInfo {
    form: String,
    family: String,
    common: bool,
    total: Tally,
}

fn term_info(conn: &Connection) -> Result<HashMap<i64, TermInfo>, DbError> {
    let mut stmt =
        conn.prepare("SELECT id, form, family, common, n, supplied, title FROM word_terms")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            TermInfo {
                form: r.get(1)?,
                family: r.get(2)?,
                common: r.get(3)?,
                total: Tally {
                    n: r.get(4)?,
                    supplied: r.get(5)?,
                    title: r.get(6)?,
                },
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn baseline_words(conn: &Connection, range: WordRange, opts: &WordOpts) -> Result<i64, DbError> {
    let sum = opts.sum_sql("");
    let n: Option<i64> = match opts.baseline {
        Baseline::Bible => {
            conn.query_row(&format!("SELECT SUM({sum}) FROM word_books"), [], |r| {
                r.get(0)
            })?
        }
        Baseline::Book => conn.query_row(
            &format!("SELECT SUM({sum}) FROM word_books WHERE book BETWEEN ?1 AND ?2"),
            params![range.from.0, range.to.0],
            |r| r.get(0),
        )?,
    };
    Ok(n.unwrap_or(0))
}

pub fn word_stats(
    conn: &Connection,
    range: WordRange,
    opts: WordOpts,
) -> Result<WordStats, DbError> {
    let Some((lo, hi)) = vid_bounds(conn, range)? else {
        return Ok(WordStats::default());
    };
    let sum = opts.sum_sql("");
    let words: i64 = conn
        .query_row(
            &format!("SELECT SUM({sum}) FROM word_verses WHERE vid BETWEEN ?1 AND ?2"),
            params![lo, hi],
            |r| r.get::<_, Option<i64>>(0),
        )?
        .unwrap_or(0);
    let verses = hi - lo + 1;
    let baseline_words = baseline_words(conn, range, &opts)?;
    let rows = match opts.group {
        WordGroup::Strongs => strongs_rows(conn, range, &opts, words, baseline_words)?,
        WordGroup::Form | WordGroup::Family => {
            word_rows(conn, range, (lo, hi), &opts, words, baseline_words)?
        }
    };
    Ok(WordStats {
        words,
        verses,
        baseline_words,
        rows,
    })
}

fn per_k(count: i64, words: i64) -> f64 {
    if words > 0 {
        count as f64 * 1000.0 / words as f64
    } else {
        0.0
    }
}

fn sorted(map: HashMap<String, i64>) -> Vec<(String, i64)> {
    let mut v: Vec<(String, i64)> = map.into_iter().filter(|(_, n)| *n > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

fn word_rows(
    conn: &Connection,
    range: WordRange,
    (lo, hi): (i64, i64),
    opts: &WordOpts,
    words: i64,
    baseline_words: i64,
) -> Result<Vec<WordRow>, DbError> {
    let info = term_info(conn)?;
    let mut here: HashMap<i64, Tally> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT term, SUM(n), SUM(supplied), SUM(title) FROM word_counts
             WHERE vid BETWEEN ?1 AND ?2 GROUP BY term",
        )?;
        let mut rows = stmt.query(params![lo, hi])?;
        while let Some(r) = rows.next()? {
            here.insert(
                r.get(0)?,
                Tally {
                    n: r.get(1)?,
                    supplied: r.get(2)?,
                    title: r.get(3)?,
                },
            );
        }
    }
    let mut codes: HashMap<i64, HashMap<String, i64>> = HashMap::new();
    {
        let title = if opts.titles { " + title" } else { "" };
        let mut stmt = conn.prepare(&format!(
            "SELECT term, code, SUM(n{title}) FROM word_codes WHERE vid BETWEEN ?1 AND ?2
             GROUP BY term, code"
        ))?;
        let mut rows = stmt.query(params![lo, hi])?;
        while let Some(r) = rows.next()? {
            codes
                .entry(r.get(0)?)
                .or_default()
                .insert(r.get(1)?, r.get(2)?);
        }
    }
    let base: HashMap<i64, Tally> = match opts.baseline {
        Baseline::Bible => info.iter().map(|(id, t)| (*id, t.total)).collect(),
        Baseline::Book => {
            let mut stmt = conn.prepare(
                "SELECT term, SUM(n), SUM(supplied), SUM(title) FROM word_book_terms
                 WHERE book BETWEEN ?1 AND ?2 GROUP BY term",
            )?;
            let rows = stmt.query_map(params![range.from.0, range.to.0], |r| {
                Ok((
                    r.get(0)?,
                    Tally {
                        n: r.get(1)?,
                        supplied: r.get(2)?,
                        title: r.get(3)?,
                    },
                ))
            })?;
            rows.collect::<Result<_, _>>()?
        }
    };

    struct Acc {
        count: i64,
        baseline: i64,
        forms: HashMap<String, i64>,
        codes: HashMap<String, i64>,
        common: bool,
    }
    let mut groups: HashMap<String, Acc> = HashMap::new();
    for (id, tally) in &here {
        let Some(term) = info.get(id) else { continue };
        let count = opts.pick(*tally);
        if count == 0 {
            continue;
        }
        let key = row_key(opts, &term.form, &term.family);
        let acc = groups.entry(key).or_insert_with(|| Acc {
            count: 0,
            baseline: 0,
            forms: HashMap::new(),
            codes: HashMap::new(),
            common: true,
        });
        acc.count += count;
        acc.baseline += base.get(id).map(|t| opts.pick(*t)).unwrap_or(0);
        acc.common &= term.common;
        *acc.forms.entry(term.form.clone()).or_default() += count;
        if let Some(cs) = codes.get(id) {
            for (code, n) in cs {
                *acc.codes.entry(code.clone()).or_default() += n;
            }
        }
        if opts.supplied && tally.supplied > 0 {
            *acc.codes.entry(SUPPLIED.to_string()).or_default() += tally.supplied;
        }
    }
    if opts.group == WordGroup::Family {
        // A family named by a common word (have: hath, had, having) is common.
        let stop = stopwords();
        for (key, acc) in groups.iter_mut() {
            acc.common |= stop.contains(key.to_lowercase().as_str());
        }
    }
    let mut rows: Vec<WordRow> = groups
        .into_iter()
        .filter(|(_, acc)| !(opts.hide_common && acc.common))
        .map(|(key, acc)| WordRow {
            key,
            gloss: String::new(),
            count: acc.count,
            baseline: acc.baseline,
            per_k: per_k(acc.count, words),
            keyness: keyness(acc.count, words, acc.baseline, baseline_words),
            forms: sorted(acc.forms),
            codes: sorted(acc.codes),
            common: acc.common,
        })
        .collect();
    rows.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    Ok(rows)
}

fn range_params(range: WordRange) -> [u8; 6] {
    [
        range.from.0,
        range.from.1,
        range.from.2,
        range.to.0,
        range.to.1,
        range.to.2,
    ]
}

const RANGE_SQL: &str =
    "(book, chapter, verse) >= (?1, ?2, ?3) AND (book, chapter, verse) <= (?4, ?5, ?6)";

fn strongs_rows(
    conn: &Connection,
    range: WordRange,
    opts: &WordOpts,
    words: i64,
    baseline_words: i64,
) -> Result<Vec<WordRow>, DbError> {
    let mut counts: HashMap<String, i64> = HashMap::new();
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT strongs FROM verse_words WHERE {RANGE_SQL}"
        ))?;
        let mut rows = stmt.query(rusqlite::params_from_iter(range_params(range)))?;
        while let Some(r) = rows.next()? {
            let codes: String = r.get(0)?;
            let mut seen: Vec<&str> = Vec::new();
            for code in codes.split_whitespace() {
                if !seen.contains(&code) {
                    seen.push(code);
                    *counts.entry(code.to_string()).or_default() += 1;
                }
            }
        }
    }
    let base: HashMap<String, i64> = match opts.baseline {
        Baseline::Bible => {
            let mut stmt = conn.prepare("SELECT code, n FROM word_strongs")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        }
        Baseline::Book => {
            let mut stmt = conn.prepare(
                "SELECT code, SUM(n) FROM word_book_strongs WHERE book BETWEEN ?1 AND ?2
                 GROUP BY code",
            )?;
            let rows = stmt.query_map(params![range.from.0, range.to.0], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            rows.collect::<Result<_, _>>()?
        }
    };
    let mut common_stmt = conn.prepare("SELECT common FROM word_strongs WHERE code = ?1")?;
    let mut lemma_stmt = conn.prepare("SELECT lemma FROM strongs WHERE num = ?1 AND lang = ?2")?;
    let mut rows = Vec::new();
    for (code, count) in counts {
        let common: bool = common_stmt
            .query_row([&code], |r| r.get(0))
            .optional()?
            .unwrap_or(false);
        if opts.hide_common && common {
            continue;
        }
        let gloss = crate::parse_strongs_code(&code)
            .and_then(|(num, lang)| {
                lemma_stmt
                    .query_row(params![num, lang], |r| r.get::<_, String>(0))
                    .optional()
                    .ok()
                    .flatten()
            })
            .unwrap_or_default();
        let baseline = base.get(&code).copied().unwrap_or(count);
        rows.push(WordRow {
            gloss,
            count,
            baseline,
            per_k: per_k(count, words),
            keyness: keyness(count, words, baseline, baseline_words),
            forms: Vec::new(),
            codes: Vec::new(),
            common,
            key: code,
        });
    }
    rows.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    Ok(rows)
}

fn code_pattern(code: &str) -> Option<String> {
    let (num, lang) = crate::parse_strongs_code(code)?;
    Some(format!("% {lang}{num} %"))
}

/// English renderings of a Strong's code in the range: the tagged words,
/// without brackets, most frequent first. Without `match_case`, God and god
/// are one rendering.
pub fn code_renderings(
    conn: &Connection,
    range: WordRange,
    code: &str,
    match_case: bool,
) -> Result<Vec<(String, i64)>, DbError> {
    let Some(pattern) = code_pattern(code) else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare(
        "SELECT v.text, w.start, w.end_pos FROM verse_words w
         JOIN verses v ON v.book = w.book AND v.chapter = w.chapter AND v.verse = w.verse
         WHERE (w.book, w.chapter, w.verse) >= (?1, ?2, ?3)
           AND (w.book, w.chapter, w.verse) <= (?4, ?5, ?6)
           AND (' ' || w.strongs || ' ') LIKE ?7",
    )?;
    let p = range_params(range);
    let mut rows = stmt.query(params![p[0], p[1], p[2], p[3], p[4], p[5], pattern])?;
    let stop = stopwords();
    let seen = form_counts(conn)?;
    let mut out: HashMap<String, i64> = HashMap::new();
    while let Some(r) = rows.next()? {
        let text: String = r.get(0)?;
        let start: i64 = r.get(1)?;
        let end: i64 = r.get(2)?;
        if start < 0 || end <= start {
            continue;
        }
        let (start, end) = (start as usize, end as usize);
        // The whole verse, so a word knows whether it starts a clause.
        let phrase: Vec<String> = tokenize(&text)
            .iter()
            .filter(|t| t.start >= start && t.start < end)
            .map(|t| term_of(&t.surface, t.clause_start, &seen))
            .map(|t| if match_case { t } else { fold_case(&t) })
            .collect();
        if phrase.is_empty() {
            continue;
        }
        // "upon the earth" renders H776 as earth; keep a phrase of only
        // common words (such as "unto") as it is.
        let content: Vec<String> = phrase
            .iter()
            .filter(|w| !stop.contains(w.to_lowercase().as_str()))
            .cloned()
            .collect();
        let phrase = if content.is_empty() { phrase } else { content };
        *out.entry(phrase.join(" ")).or_default() += 1;
    }
    Ok(sorted(out))
}

/// What a distribution counts: a set of word forms, or one Strong's code.
#[derive(Debug, Clone, Copy)]
pub enum WordTarget<'a> {
    Forms(&'a [String]),
    Code(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChapterCount {
    pub book: u8,
    pub chapter: u8,
    pub count: i64,
    pub words: i64,
}

/// Per-chapter counts across every chapter of the range's books, zeros included.
pub fn word_distribution(
    conn: &Connection,
    range: WordRange,
    target: WordTarget<'_>,
    opts: WordOpts,
) -> Result<Vec<ChapterCount>, DbError> {
    let (b0, b1) = range.books();
    let sum = opts.sum_sql("");
    let mut chapters: Vec<ChapterCount> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT book, chapter, SUM({sum}) FROM word_verses WHERE book BETWEEN ?1 AND ?2
             GROUP BY book, chapter ORDER BY book, chapter"
        ))?;
        let rows = stmt.query_map(params![b0, b1], |r| {
            Ok(ChapterCount {
                book: r.get(0)?,
                chapter: r.get(1)?,
                count: 0,
                words: r.get(2)?,
            })
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let mut counts: HashMap<(u8, u8), i64> = HashMap::new();
    match target {
        WordTarget::Forms(forms) => {
            let mut id_stmt = conn.prepare("SELECT id FROM word_terms WHERE form = ?1")?;
            let mut ids = Vec::new();
            for form in forms {
                if let Some(id) = id_stmt
                    .query_row([form], |r| r.get::<_, i64>(0))
                    .optional()?
                {
                    ids.push(id.to_string());
                }
            }
            if !ids.is_empty() {
                let sum = opts.sum_sql("c.");
                let mut stmt = conn.prepare(&format!(
                    "SELECT v.book, v.chapter, SUM({sum}) FROM word_counts c
                     JOIN word_verses v ON v.vid = c.vid
                     WHERE c.term IN ({}) AND v.book BETWEEN ?1 AND ?2
                     GROUP BY v.book, v.chapter",
                    ids.join(",")
                ))?;
                let mut rows = stmt.query(params![b0, b1])?;
                while let Some(r) = rows.next()? {
                    counts.insert((r.get(0)?, r.get(1)?), r.get(2)?);
                }
            }
        }
        WordTarget::Code(code) => {
            if let Some(pattern) = code_pattern(code) {
                let mut stmt = conn.prepare(
                    "SELECT book, chapter, COUNT(*) FROM verse_words
                     WHERE book BETWEEN ?1 AND ?2 AND (' ' || strongs || ' ') LIKE ?3
                     GROUP BY book, chapter",
                )?;
                let mut rows = stmt.query(params![b0, b1, pattern])?;
                while let Some(r) = rows.next()? {
                    counts.insert((r.get(0)?, r.get(1)?), r.get(2)?);
                }
            }
        }
    }
    for ch in &mut chapters {
        ch.count = counts.get(&(ch.book, ch.chapter)).copied().unwrap_or(0);
    }
    Ok(chapters)
}

/// Forms that belong to `family`, for highlighting a family row.
pub fn family_forms(conn: &Connection, family: &str) -> Result<Vec<String>, DbError> {
    let mut stmt = conn.prepare("SELECT form FROM word_terms WHERE family = ?1 ORDER BY form")?;
    let rows = stmt.query_map([family], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A form with case folded away, as counted when Match case is off: God and
/// god become god. Words printed in capitals (LORD, GOD) keep them.
pub fn fold_case(term: &str) -> String {
    let letters = term.chars().filter(|c| c.is_alphabetic()).count();
    if letters >= 2 && !term.chars().any(char::is_lowercase) {
        term.to_string()
    } else {
        term.to_lowercase()
    }
}

/// The row a form is counted under for these options.
fn row_key(opts: &WordOpts, form: &str, family: &str) -> String {
    let key = match opts.group {
        WordGroup::Family => family,
        _ => form,
    };
    if opts.match_case {
        key.to_string()
    } else {
        fold_case(key)
    }
}

/// Every form counted under a Word or Family row, across the Bible, for its
/// chart and highlighting. A Strong's row is its code.
pub fn row_forms(conn: &Connection, key: &str, opts: WordOpts) -> Result<Vec<String>, DbError> {
    match (opts.group, opts.match_case) {
        (WordGroup::Strongs, _) | (WordGroup::Form, true) => Ok(vec![key.to_string()]),
        (WordGroup::Family, true) => family_forms(conn, key),
        (_, false) => {
            let mut stmt = conn.prepare("SELECT form, family FROM word_terms ORDER BY form")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for row in rows {
                let (form, family) = row?;
                if row_key(&opts, &form, &family) == key {
                    out.push(form);
                }
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(conn: &Connection) {
        conn.execute_batch(
            r#"
            INSERT INTO books (id, abbrev, name) VALUES (19, 'Ps', 'Psalms'), (43, 'Joh', 'John');
            INSERT INTO verses (book, chapter, verse, text, para_break) VALUES
                (19, 3, 1, '<<A Psalm of David.>> LORD, how are they increased that trouble me!', 1),
                (43, 15, 1, 'I am the true vine, and my Father is the husbandman.', 1),
                (43, 15, 4, 'Abide in me, and I in you. As the branch cannot bear fruit of itself, except it abide in the vine; no more can ye, except ye abide in me.', 0),
                (43, 15, 5, 'I am the vine, ye [are] the branches: He that abideth in me, and I in him, the same bringeth forth much fruit. {abideth: or, dwelleth}', 0),
                (43, 15, 9, 'As the Father hath loved me, so have I loved you: continue ye in my love.', 0),
                (43, 16, 1, 'These things have I spoken unto you, that ye should not be offended.', 1);
            INSERT INTO verse_words (book, chapter, verse, i, start, end_pos, strongs) VALUES
                (43, 15, 4, 0, 0, 5, 'G3306'),
                (43, 15, 4, 1, 80, 85, 'G3306'),
                (43, 15, 4, 2, 125, 130, 'G3306'),
                (43, 15, 5, 0, 46, 53, 'G3306'),
                (43, 15, 9, 0, 19, 24, 'G25'),
                (43, 15, 9, 1, 39, 44, 'G25'),
                (43, 15, 9, 2, 68, 72, 'G26');
            INSERT INTO strongs (num, lang, lemma, pronunciation, definition) VALUES
                (3306, 'G', 'menō', '', 'to remain'),
                (25, 'G', 'agapaō', '', 'to love');
            "#,
        )
        .unwrap();
        rebuild_word_index(conn).unwrap();
    }

    fn john(from: (u8, u8), to: (u8, u8)) -> WordRange {
        WordRange {
            from: (43, from.0, from.1),
            to: (43, to.0, to.1),
        }
    }

    #[test]
    fn tokenizer_marks_supplied_titles_and_skips_notes() {
        let toks = tokenize("<<A Psalm.>> I [am] God's {Heb. x} servant. <<Written [from] Rome.>>");
        let got: Vec<(&str, Region)> = toks
            .iter()
            .map(|t| (t.surface.as_str(), t.region))
            .collect();
        assert_eq!(
            got,
            vec![
                ("A", Region::Title),
                ("Psalm", Region::Title),
                ("I", Region::Text),
                ("am", Region::Supplied),
                ("God's", Region::Text),
                ("servant", Region::Text),
                ("Written", Region::Subscription),
                ("from", Region::Subscription),
                ("Rome", Region::Subscription),
            ]
        );
        assert_eq!(toks[4].start, 20);
        assert_eq!(toks[4].end, 25);
    }

    #[test]
    fn hyphen_joins_but_dash_does_not() {
        let toks = tokenize("to God-ward, sin--; and");
        let words: Vec<&str> = toks.iter().map(|t| t.surface.as_str()).collect();
        assert_eq!(words, vec!["to", "God-ward", "sin", "and"]);
    }

    #[test]
    fn tokenizer_marks_clause_starts() {
        let toks = tokenize(
            "<<A Psalm.>> And God said: He [is] good. {Or, Thus.} Thou, O god? Yea; Behold",
        );
        let starts: Vec<&str> = toks
            .iter()
            .filter(|t| t.clause_start)
            .map(|t| t.surface.as_str())
            .collect();
        // Punctuation inside a note does not count.
        assert_eq!(starts, vec!["A", "And", "He", "Thou", "O", "Yea", "Behold"]);
    }

    #[test]
    fn case_is_kept_away_from_clause_starts() {
        let seen = HashMap::new();
        assert_eq!(term_of("LORD", false, &seen), "LORD");
        assert_eq!(term_of("LORD", true, &seen), "LORD");
        assert_eq!(term_of("Lord", false, &seen), "Lord");
        assert_eq!(term_of("God", false, &seen), "God");
        assert_eq!(term_of("god", false, &seen), "god");
        assert_eq!(term_of("god", true, &seen), "god");
        assert_eq!(term_of("I", false, &seen), "I");
        assert_eq!(term_of("God’s", false, &seen), "God's");
        assert_eq!(written_term("And", true), None);
        assert_eq!(written_term("GOD", true).as_deref(), Some("GOD"));
    }

    #[test]
    fn clause_start_capitals_follow_the_usual_spelling() {
        let seen: HashMap<String, i64> = [("and", 50), ("And", 2), ("God", 40), ("god", 3)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        assert_eq!(term_of("And", true, &seen), "and");
        assert_eq!(term_of("God", true, &seen), "God");
        // A word never seen mid-clause keeps its capital (a name in a list).
        assert_eq!(term_of("Sheth", true, &seen), "Sheth");
    }

    #[test]
    fn families_fold_regular_and_irregular_forms() {
        let mut vocab = HashMap::new();
        for w in [
            "love", "loveth", "loved", "abide", "abideth", "gates", "gate", "gat", "sin", "sinned",
            "for", "forest", "Judas", "Juda", "carry", "carrieth", "David", "God", "god", "gods",
        ] {
            vocab.insert(w.to_string(), 10);
        }
        let f = Families {
            vocab: &vocab,
            overrides: overrides(),
        };
        assert_eq!(f.family("loveth"), "love");
        assert_eq!(f.family("loved"), "love");
        assert_eq!(f.family("abideth"), "abide");
        assert_eq!(f.family("gates"), "gate");
        assert_eq!(f.family("sinned"), "sin");
        assert_eq!(f.family("carrieth"), "carry");
        assert_eq!(f.family("forest"), "forest");
        assert_eq!(f.family("Judas"), "Judas");
        assert_eq!(f.family("David's"), "David");
        assert_eq!(f.family("gods"), "god");
        assert_eq!(f.family("God's"), "God");
        assert_eq!(f.family("Gods"), "Gods");
        assert_eq!(f.family("spake"), "speak");
        assert_eq!(f.family("thee"), "thou");
        assert_eq!(f.family("LORD'S"), "LORD");
    }

    #[test]
    fn god_and_god_are_counted_apart() {
        let conn = crate::open_memory().unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO books (id, abbrev, name) VALUES (1, 'Ge', 'Genesis');
            INSERT INTO verses (book, chapter, verse, text, para_break) VALUES
                (1, 1, 1, 'In the beginning God created the heaven and the earth.', 1),
                (1, 1, 2, 'And God said, Let there be light: and let the gods see it.', 0),
                (1, 1, 3, 'God saw the light; And Laban said, Thy god is a god of stone.', 0),
                (1, 1, 4, 'And the lord of the house said, Let me go to the LORD.', 0);
            "#,
        )
        .unwrap();
        rebuild_word_index(&conn).unwrap();
        let range = WordRange {
            from: (1, 1, 1),
            to: (1, 1, 255),
        };
        let opts = WordOpts {
            hide_common: false,
            ..WordOpts::default()
        };
        let stats = word_stats(&conn, range, opts).unwrap();
        let count = |k: &str| stats.rows.iter().find(|r| r.key == k).map(|r| r.count);
        assert_eq!(count("God"), Some(3), "verse-initial God stays God");
        assert_eq!(count("god"), Some(2));
        assert_eq!(count("gods"), Some(1));
        assert_eq!(
            count("and"),
            Some(5),
            "And at a verse or clause start is and"
        );
        assert_eq!(count("And"), None);
        assert_eq!(
            count("let"),
            Some(3),
            "speech after a comma is not its own word"
        );
        assert_eq!(count("Let"), None);
        assert_eq!(count("lord"), Some(1));
        assert_eq!(count("Laban"), Some(1));

        let fam = word_stats(
            &conn,
            range,
            WordOpts {
                group: WordGroup::Family,
                ..opts
            },
        )
        .unwrap();
        let god = fam.rows.iter().find(|r| r.key == "god").unwrap();
        assert_eq!(
            god.forms,
            vec![("god".to_string(), 2), ("gods".to_string(), 1)]
        );
        let god = fam.rows.iter().find(|r| r.key == "God").unwrap();
        assert_eq!(god.forms, vec![("God".to_string(), 3)]);

        let hl = highlight_forms(&conn, &["and".into(), "God".into(), "god".into()], true).unwrap();
        assert_eq!(
            hl,
            vec![
                ("and".to_string(), FormAt::Anywhere),
                ("And".to_string(), FormAt::ClauseStart),
                ("God".to_string(), FormAt::Anywhere),
                ("god".to_string(), FormAt::Anywhere),
            ]
        );

        // Match case off: God and god are one word; LORD stays apart.
        let folded = WordOpts {
            match_case: false,
            ..opts
        };
        let stats = word_stats(&conn, range, folded).unwrap();
        let god = stats.rows.iter().find(|r| r.key == "god").unwrap();
        assert_eq!(god.count, 5);
        assert_eq!(
            god.forms,
            vec![("God".to_string(), 3), ("god".to_string(), 2)]
        );
        assert!(stats.rows.iter().all(|r| r.key != "God"));
        assert_eq!(
            stats.rows.iter().find(|r| r.key == "lord").map(|r| r.count),
            Some(1)
        );
        assert!(stats.rows.iter().any(|r| r.key == "LORD"));
        assert_eq!(row_forms(&conn, "god", folded).unwrap(), vec!["God", "god"]);
        assert_eq!(row_forms(&conn, "God", opts).unwrap(), vec!["God"]);

        let fam = WordOpts {
            group: WordGroup::Family,
            ..folded
        };
        let stats = word_stats(&conn, range, fam).unwrap();
        let god = stats.rows.iter().find(|r| r.key == "god").unwrap();
        assert_eq!(god.count, 6);
        assert_eq!(
            row_forms(&conn, "god", fam).unwrap(),
            vec!["God", "god", "gods"]
        );

        let hl = highlight_forms(&conn, &["god".into(), "LORD".into()], false).unwrap();
        assert_eq!(
            hl,
            vec![
                ("god".to_string(), FormAt::Anywhere),
                ("God".to_string(), FormAt::Anywhere),
                ("LORD".to_string(), FormAt::Anywhere),
            ]
        );
    }

    #[test]
    fn keyness_is_signed_and_zero_without_rest() {
        assert!(keyness(10, 100, 12, 10_000) > 0.0);
        assert!(keyness(1, 1000, 500, 10_000) < 0.0);
        assert_eq!(keyness(5, 100, 5, 100), 0.0);
    }

    #[test]
    fn counts_a_partial_chapter_range() {
        let conn = crate::open_memory().unwrap();
        seed(&conn);
        let opts = WordOpts {
            hide_common: false,
            ..WordOpts::default()
        };
        let stats = word_stats(&conn, john((15, 4), (15, 5)), opts).unwrap();
        assert_eq!(stats.verses, 2);
        let abide = stats.rows.iter().find(|r| r.key == "abide").unwrap();
        assert_eq!(abide.count, 3);
        assert_eq!(abide.codes, vec![("G3306".to_string(), 3)]);
        // "are" is supplied and not counted by default.
        assert!(stats.rows.iter().all(|r| r.key != "are"));
        // The note's "dwelleth" is not scripture text.
        assert!(stats.rows.iter().all(|r| r.key != "dwelleth"));

        let fam = word_stats(
            &conn,
            john((15, 4), (15, 5)),
            WordOpts {
                group: WordGroup::Family,
                ..opts
            },
        )
        .unwrap();
        let abide = fam.rows.iter().find(|r| r.key == "abide").unwrap();
        assert_eq!(abide.count, 4);
        assert_eq!(
            abide.forms,
            vec![("abide".to_string(), 3), ("abideth".to_string(), 1)]
        );
    }

    #[test]
    fn supplied_and_titles_follow_options() {
        let conn = crate::open_memory().unwrap();
        seed(&conn);
        let with = WordOpts {
            hide_common: false,
            supplied: true,
            ..WordOpts::default()
        };
        let stats = word_stats(&conn, john((15, 5), (15, 5)), with).unwrap();
        let are = stats.rows.iter().find(|r| r.key == "are").unwrap();
        assert_eq!(are.codes, vec![(SUPPLIED.to_string(), 1)]);

        let ps = WordRange {
            from: (19, 3, 1),
            to: (19, 3, 255),
        };
        let titled = word_stats(&conn, ps, with).unwrap();
        assert!(titled.rows.iter().any(|r| r.key == "Psalm"));
        assert!(titled.rows.iter().any(|r| r.key == "LORD"));
        let plain = word_stats(
            &conn,
            ps,
            WordOpts {
                titles: false,
                ..with
            },
        )
        .unwrap();
        assert!(plain.rows.iter().all(|r| r.key != "Psalm"));
        assert_eq!(titled.words - plain.words, 4);
    }

    #[test]
    fn common_words_hide() {
        let conn = crate::open_memory().unwrap();
        seed(&conn);
        let stats = word_stats(&conn, john((15, 1), (16, 1)), WordOpts::default()).unwrap();
        assert!(stats.rows.iter().all(|r| !r.common));
        assert!(stats.rows.iter().all(|r| r.key != "the" && r.key != "ye"));
        assert!(stats.rows.iter().any(|r| r.key == "vine"));
        let fam = word_stats(
            &conn,
            john((15, 1), (16, 1)),
            WordOpts {
                group: WordGroup::Family,
                ..WordOpts::default()
            },
        )
        .unwrap();
        assert!(fam.rows.iter().all(|r| r.key != "have" && r.key != "be"));
    }

    #[test]
    fn strongs_rows_and_renderings() {
        let conn = crate::open_memory().unwrap();
        seed(&conn);
        let stats = word_stats(
            &conn,
            john((15, 1), (15, 255)),
            WordOpts {
                group: WordGroup::Strongs,
                ..WordOpts::default()
            },
        )
        .unwrap();
        let meno = stats.rows.iter().find(|r| r.key == "G3306").unwrap();
        assert_eq!(meno.count, 4);
        assert_eq!(meno.gloss, "menō");
        let r = code_renderings(&conn, john((15, 1), (15, 255)), "G3306", true).unwrap();
        assert_eq!(
            r,
            vec![("abide".to_string(), 3), ("abideth".to_string(), 1)]
        );
    }

    #[test]
    fn distribution_lists_every_chapter() {
        let conn = crate::open_memory().unwrap();
        seed(&conn);
        let forms = vec!["abide".to_string(), "abideth".to_string()];
        let d = word_distribution(
            &conn,
            john((15, 1), (15, 255)),
            WordTarget::Forms(&forms),
            WordOpts::default(),
        )
        .unwrap();
        assert_eq!(
            d.iter().map(|c| (c.chapter, c.count)).collect::<Vec<_>>(),
            vec![(15, 4), (16, 0)]
        );
        let d = word_distribution(
            &conn,
            john((15, 1), (15, 255)),
            WordTarget::Code("G25"),
            WordOpts::default(),
        )
        .unwrap();
        assert_eq!(d[0].count, 2);
    }

    #[test]
    fn ensure_rebuilds_only_when_stale() {
        let conn = crate::open_memory().unwrap();
        seed(&conn);
        conn.execute(
            "DELETE FROM word_counts WHERE term = (SELECT id FROM word_terms WHERE form = 'vine')",
            [],
        )
        .unwrap();
        ensure_word_index(&conn).unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM word_counts WHERE term = (SELECT id FROM word_terms WHERE form = 'vine')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "current index is left alone");
        conn.execute(
            "UPDATE meta SET value = '0' WHERE key = 'word_index_version'",
            [],
        )
        .unwrap();
        ensure_word_index(&conn).unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM word_counts WHERE term = (SELECT id FROM word_terms WHERE form = 'vine')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 3);
    }

    /// Checks against the real library. Run with
    /// `BARUCH_DB=path cargo test -p baruch-db --release -- --ignored shipped`.
    #[test]
    #[ignore]
    fn shipped_library_counts() {
        let Ok(path) = std::env::var("BARUCH_DB").or_else(|_| std::env::var("BIBLE_APP_DB")) else {
            return;
        };
        let conn = crate::open(std::path::Path::new(&path)).unwrap();
        let john15 = john((15, 1), (15, 255));
        let stats = word_stats(&conn, john15, WordOpts::default()).unwrap();
        let abide = stats.rows.iter().find(|r| r.key == "abide").unwrap();
        // Exact-word count from the verse text itself, outside brackets and notes.
        let seen = form_counts(&conn).unwrap();
        let mut expect = 0;
        for v in crate::chapter(&conn, 43, 15).unwrap() {
            expect += tokenize(&v.text)
                .iter()
                .filter(|t| {
                    t.region == Region::Text
                        && term_of(&t.surface, t.clause_start, &seen) == "abide"
                })
                .count() as i64;
        }
        assert_eq!(abide.count, expect);
        assert!(abide.keyness > 0.0);
        assert_eq!(abide.codes.first().map(|c| c.0.as_str()), Some("G3306"));
        let top: Vec<&str> = stats.rows.iter().take(5).map(|r| r.key.as_str()).collect();
        eprintln!("John 15 top words: {top:?}");

        let lord = word_stats(
            &conn,
            WordRange {
                from: (19, 1, 1),
                to: (19, 150, 255),
            },
            WordOpts::default(),
        )
        .unwrap();
        assert!(lord.rows.iter().any(|r| r.key == "LORD"));
        assert!(lord.rows.iter().any(|r| r.key == "Lord"));
        assert!(lord.rows.iter().any(|r| r.key == "lord"));
        assert!(lord.rows.iter().any(|r| r.key == "God"));
        assert!(lord.rows.iter().any(|r| r.key == "gods"));
        assert!(lord
            .rows
            .iter()
            .all(|r| r.key != "Behold" && r.key != "Let"));

        for group in [WordGroup::Form, WordGroup::Family, WordGroup::Strongs] {
            let started = std::time::Instant::now();
            let psalms = WordRange {
                from: (19, 1, 1),
                to: (19, 150, 255),
            };
            let s = word_stats(
                &conn,
                psalms,
                WordOpts {
                    group,
                    baseline: Baseline::Bible,
                    ..WordOpts::default()
                },
            )
            .unwrap();
            eprintln!(
                "Psalms {group:?}: {} rows in {:?}",
                s.rows.len(),
                started.elapsed()
            );
        }
        let started = std::time::Instant::now();
        let whole = WordRange {
            from: (1, 1, 1),
            to: (66, 255, 255),
        };
        let s = word_stats(&conn, whole, WordOpts::default()).unwrap();
        eprintln!("Bible: {} rows in {:?}", s.rows.len(), started.elapsed());
        let charity = word_stats(
            &conn,
            WordRange {
                from: (46, 13, 1),
                to: (46, 13, 255),
            },
            WordOpts::default(),
        )
        .unwrap();
        let row = charity.rows.iter().find(|r| r.key == "charity").unwrap();
        assert_eq!(row.codes.first().map(|c| c.0.as_str()), Some("G26"));
    }
}
