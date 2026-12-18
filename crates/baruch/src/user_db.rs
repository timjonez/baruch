use crate::layout;
use crate::nav::{self, Ref};
use crate::structure;
use baruch_db::Book;
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const APP_DIR: &str = "baruch";
const USER_DB_NAME: &str = "user.sqlite";

pub const USER_SCHEMA_VERSION: i32 = 3;
pub const DEFAULT_HIGHLIGHT: &str = "gold";
pub const HIGHLIGHT_COLORS: &[&str] = &["gold", "green", "blue", "rose"];
pub const WHOLE_VERSE: i32 = layout::WHOLE_VERSE;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightMark {
    pub start: i32,
    pub end: i32,
    pub color: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerseMarks {
    pub bookmark: bool,
    pub note: bool,
    pub highlights: Vec<HighlightMark>,
}

impl VerseMarks {
    #[cfg(test)]
    pub fn highlight(&self) -> Option<&str> {
        self.highlights.first().map(|h| h.color.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub book: u8,
    pub chapter: u8,
    pub verse: u8,
    pub created_at: i64,
    pub label: String,
}

impl Bookmark {
    pub fn at(&self) -> Ref {
        Ref {
            book: self.book,
            chapter: self.chapter,
            verse: self.verse,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub book: u8,
    pub chapter: u8,
    pub verse: u8,
    pub text: String,
    pub updated_at: i64,
}

impl Note {
    pub fn at(&self) -> Ref {
        Ref {
            book: self.book,
            chapter: self.chapter,
            verse: self.verse,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportEntry {
    pub book: u8,
    pub chapter: u8,
    pub verse: u8,
    pub bookmark: bool,
    pub highlight: Option<String>,
    pub note: Option<String>,
}

/// Which kinds of marks an export includes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportKinds {
    pub bookmarks: bool,
    pub notes: bool,
    pub highlights: bool,
}

impl ExportKinds {
    pub const ALL: ExportKinds = ExportKinds {
        bookmarks: true,
        notes: true,
        highlights: true,
    };

    pub fn any(self) -> bool {
        self.bookmarks || self.notes || self.highlights
    }
}

impl ExportEntry {
    /// Drops the marks `kinds` excludes; `None` when nothing selected remains.
    fn restrict(mut self, kinds: ExportKinds) -> Option<ExportEntry> {
        self.bookmark &= kinds.bookmarks;
        if !kinds.notes {
            self.note = None;
        }
        if !kinds.highlights {
            self.highlight = None;
        }
        (self.bookmark || self.note.is_some() || self.highlight.is_some()).then_some(self)
    }
}

pub fn user_db_path_in(data_dir: &Path) -> PathBuf {
    data_dir.join(APP_DIR).join(USER_DB_NAME)
}

pub fn user_db_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("BARUCH_USER_DB").or_else(|_| std::env::var("BIBLE_APP_USER_DB")) {
        let p = PathBuf::from(p);
        if !p.as_os_str().is_empty() {
            return Some(p);
        }
    }
    #[cfg(test)]
    {
        Some(user_db_path_in(&crate::config::test_dir()))
    }
    #[cfg(not(test))]
    {
        Some(user_db_path_in(&dirs::data_dir()?))
    }
}

pub fn open_default() -> Result<Connection, String> {
    let path = user_db_path().ok_or_else(|| {
        "Could not determine a data directory for bookmarks, notes, and highlights.".to_string()
    })?;
    open(&path).map_err(|e| format!("Could not open {}:\n{e}", path.display()))
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let conn = Connection::open(path)?;
    init_schema(&conn)?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_memory() -> rusqlite::Result<Connection> {
    let conn = Connection::open_in_memory()?;
    init_schema(&conn)?;
    Ok(conn)
}

pub fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS bookmarks (
            book       INTEGER NOT NULL,
            chapter    INTEGER NOT NULL,
            verse      INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            label      TEXT NOT NULL DEFAULT '',
            PRIMARY KEY (book, chapter, verse)
        );

        CREATE TABLE IF NOT EXISTS notes (
            book       INTEGER NOT NULL,
            chapter    INTEGER NOT NULL,
            verse      INTEGER NOT NULL,
            text       TEXT NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (book, chapter, verse)
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
            text,
            book UNINDEXED,
            chapter UNINDEXED,
            verse UNINDEXED,
            tokenize = 'unicode61'
        );

        CREATE TABLE IF NOT EXISTS passage_structure (
            book       INTEGER NOT NULL,
            chapter    INTEGER NOT NULL,
            mode       TEXT NOT NULL,
            word_count INTEGER NOT NULL,
            lines      TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (book, chapter)
        );
        "#,
    )?;
    migrate_highlights(conn)?;
    ensure_notes_fts(conn)?;
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('schema_version', ?1)",
        [USER_SCHEMA_VERSION.to_string()],
    )?;
    Ok(())
}

fn table_columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    rows.collect()
}

fn migrate_highlights(conn: &Connection) -> rusqlite::Result<()> {
    let cols = table_columns(conn, "highlights")?;
    if cols.is_empty() {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS highlights (
                id         INTEGER PRIMARY KEY,
                book       INTEGER NOT NULL,
                chapter    INTEGER NOT NULL,
                verse      INTEGER NOT NULL,
                start      INTEGER NOT NULL,
                end        INTEGER NOT NULL,
                color      TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_highlights_ref
                ON highlights (book, chapter, verse);
            "#,
        )?;
        return Ok(());
    }
    if cols.iter().any(|c| c == "start") {
        return Ok(());
    }
    conn.execute_batch(
        r#"
        CREATE TABLE highlights_v2 (
            id         INTEGER PRIMARY KEY,
            book       INTEGER NOT NULL,
            chapter    INTEGER NOT NULL,
            verse      INTEGER NOT NULL,
            start      INTEGER NOT NULL,
            end        INTEGER NOT NULL,
            color      TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        INSERT INTO highlights_v2 (book, chapter, verse, start, end, color, created_at)
        SELECT book, chapter, verse, 0, -1, color, created_at FROM highlights;
        DROP TABLE highlights;
        ALTER TABLE highlights_v2 RENAME TO highlights;
        CREATE INDEX IF NOT EXISTS idx_highlights_ref
            ON highlights (book, chapter, verse);
        "#,
    )?;
    Ok(())
}

fn effective_end(end: i32) -> i32 {
    if end < 0 {
        i32::MAX
    } else {
        end
    }
}

fn delete_overlapping(conn: &Connection, at: Ref, start: i32, end: i32) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM highlights
         WHERE book = ?1 AND chapter = ?2 AND verse = ?3
           AND start < ?4
           AND CASE WHEN end < 0 THEN 2147483647 ELSE end END > ?5",
        rusqlite::params![at.book, at.chapter, at.verse, effective_end(end), start],
    )?;
    Ok(())
}

/// Whether any of `spans` overlaps a stored highlight, using the same rule
/// `apply_highlights` uses to replace or clear them.
pub fn spans_overlap_highlight(
    conn: &Connection,
    book: u8,
    chapter: u8,
    spans: &[(u8, i32, i32)],
) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(
        "SELECT 1 FROM highlights
         WHERE book = ?1 AND chapter = ?2 AND verse = ?3
           AND start < ?4
           AND CASE WHEN end < 0 THEN 2147483647 ELSE end END > ?5
         LIMIT 1",
    )?;
    for &(verse, start, end) in spans {
        let params = rusqlite::params![book, chapter, verse, effective_end(end), start];
        if stmt.exists(params)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn parse_color(s: &str) -> Option<&'static str> {
    let s = s.trim();
    HIGHLIGHT_COLORS
        .iter()
        .copied()
        .find(|c| c.eq_ignore_ascii_case(s))
}

pub fn is_bookmarked(conn: &Connection, at: Ref) -> rusqlite::Result<bool> {
    let found: Option<i32> = conn
        .query_row(
            "SELECT 1 FROM bookmarks WHERE book = ?1 AND chapter = ?2 AND verse = ?3",
            [at.book, at.chapter, at.verse],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Save a bookmark if it does not already exist, returning whether it was added.
pub fn add_bookmark(conn: &Connection, at: Ref) -> rusqlite::Result<bool> {
    let inserted = conn.execute(
        "INSERT INTO bookmarks (book, chapter, verse, created_at, label)
         VALUES (?1, ?2, ?3, ?4, '')
         ON CONFLICT(book, chapter, verse) DO NOTHING",
        rusqlite::params![at.book, at.chapter, at.verse, now_unix()],
    )?;
    Ok(inserted > 0)
}

pub fn toggle_bookmark(conn: &Connection, at: Ref) -> rusqlite::Result<bool> {
    if is_bookmarked(conn, at)? {
        delete_bookmark(conn, at)?;
        Ok(false)
    } else {
        add_bookmark(conn, at)?;
        Ok(true)
    }
}

pub fn list_bookmarks(conn: &Connection) -> rusqlite::Result<Vec<Bookmark>> {
    let mut stmt = conn.prepare(
        "SELECT book, chapter, verse, created_at, label
         FROM bookmarks
         ORDER BY book, chapter, verse",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(Bookmark {
            book: row.get(0)?,
            chapter: row.get(1)?,
            verse: row.get(2)?,
            created_at: row.get(3)?,
            label: row.get(4)?,
        })
    })?;
    rows.collect()
}

pub fn get_note(conn: &Connection, at: Ref) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT text FROM notes WHERE book = ?1 AND chapter = ?2 AND verse = ?3",
        [at.book, at.chapter, at.verse],
        |row| row.get(0),
    )
    .optional()
}

pub fn upsert_note(conn: &Connection, at: Ref, text: &str) -> rusqlite::Result<()> {
    let text = text.trim();
    if text.is_empty() {
        delete_note(conn, at)?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO notes (book, chapter, verse, text, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(book, chapter, verse) DO UPDATE SET
            text = excluded.text,
            updated_at = excluded.updated_at",
        rusqlite::params![at.book, at.chapter, at.verse, text, now_unix()],
    )?;
    replace_note_fts(conn, at, text)?;
    Ok(())
}

pub fn delete_note(conn: &Connection, at: Ref) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM notes WHERE book = ?1 AND chapter = ?2 AND verse = ?3",
        [at.book, at.chapter, at.verse],
    )?;
    delete_note_fts(conn, at)?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteHit {
    pub book: u8,
    pub chapter: u8,
    pub verse: u8,
    pub text: String,
}

pub struct NotePage {
    pub hits: Vec<NoteHit>,
    pub total: i64,
    pub by_book: Vec<(u8, i64)>,
}

#[allow(clippy::too_many_arguments)]
pub fn search_notes(
    conn: &Connection,
    compiled: &baruch_db::CompiledQuery,
    book_min: u8,
    book_max: u8,
    book: Option<u8>,
    chapter: Option<u8>,
    offset: usize,
    limit: usize,
) -> rusqlite::Result<NotePage> {
    if compiled.fts.trim().is_empty() && compiled.substring.is_none() {
        return Ok(NotePage {
            hits: Vec::new(),
            total: 0,
            by_book: Vec::new(),
        });
    }
    let book_n = i64::from(book.unwrap_or(0));
    let chapter_n = i64::from(chapter.unwrap_or(0));
    let book_min_n = i64::from(book_min);
    let book_max_n = i64::from(book_max);
    baruch_db::register_case_matcher(conn, compiled)?;
    let o = if compiled.substring.is_some() { 0 } else { 1 };
    let pred = baruch_db::text_pred(compiled, "notes_fts", "text");
    let count_sql = format!(
        "
        SELECT book, count(*)
        FROM notes_fts
        WHERE {pred}
          AND book BETWEEN ?{bmin} AND ?{bmax}
          AND (?{chapter} = 0 OR chapter = ?{chapter})
        GROUP BY book
        ORDER BY book
        ",
        bmin = o + 1,
        bmax = o + 2,
        chapter = o + 3,
    );
    let mut count_stmt = conn.prepare(&count_sql)?;
    let by_book = if compiled.substring.is_some() {
        count_stmt
            .query_map(
                rusqlite::params![book_min_n, book_max_n, chapter_n],
                |row| Ok((row.get::<_, u8>(0)?, row.get::<_, i64>(1)?)),
            )?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        count_stmt
            .query_map(
                rusqlite::params![compiled.fts, book_min, book_max, chapter_n],
                |row| Ok((row.get::<_, u8>(0)?, row.get::<_, i64>(1)?)),
            )?
            .collect::<Result<Vec<_>, _>>()?
    };
    let total: i64 = if book.is_some() {
        by_book
            .iter()
            .find(|(id, _)| Some(*id) == book)
            .map(|(_, n)| *n)
            .unwrap_or(0)
    } else {
        by_book.iter().map(|(_, n)| *n).sum()
    };
    if limit == 0 || offset as i64 >= total {
        return Ok(NotePage {
            hits: Vec::new(),
            total,
            by_book,
        });
    }
    let limit = limit as i64;
    let offset = offset as i64;
    let list_sql = format!(
        "
        SELECT book, chapter, verse, text
        FROM notes_fts
        WHERE {pred}
          AND book BETWEEN ?{bmin} AND ?{bmax}
          AND (?{book} = 0 OR book = ?{book})
          AND (?{chapter} = 0 OR chapter = ?{chapter})
        ORDER BY book, chapter, verse
        LIMIT ?{limit} OFFSET ?{offset}
        ",
        bmin = o + 1,
        bmax = o + 2,
        book = o + 3,
        chapter = o + 4,
        limit = o + 5,
        offset = o + 6,
    );
    let mut stmt = conn.prepare(&list_sql)?;
    let rows = if compiled.substring.is_some() {
        stmt.query_map(
            rusqlite::params![book_min_n, book_max_n, book_n, chapter_n, limit, offset],
            |row| {
                Ok(NoteHit {
                    book: row.get(0)?,
                    chapter: row.get(1)?,
                    verse: row.get(2)?,
                    text: row.get(3)?,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?
    } else {
        stmt.query_map(
            rusqlite::params![
                compiled.fts,
                book_min,
                book_max,
                book_n,
                chapter_n,
                limit,
                offset
            ],
            |row| {
                Ok(NoteHit {
                    book: row.get(0)?,
                    chapter: row.get(1)?,
                    verse: row.get(2)?,
                    text: row.get(3)?,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?
    };
    Ok(NotePage {
        hits: rows,
        total,
        by_book,
    })
}

fn ensure_notes_fts(conn: &Connection) -> rusqlite::Result<()> {
    let notes: i64 = conn.query_row("SELECT COUNT(*) FROM notes", [], |row| row.get(0))?;
    let indexed: i64 = conn.query_row("SELECT COUNT(*) FROM notes_fts", [], |row| row.get(0))?;
    if notes == indexed {
        return Ok(());
    }
    conn.execute("DELETE FROM notes_fts", [])?;
    conn.execute(
        "INSERT INTO notes_fts (text, book, chapter, verse)
         SELECT text, book, chapter, verse FROM notes",
        [],
    )?;
    Ok(())
}

fn replace_note_fts(conn: &Connection, at: Ref, text: &str) -> rusqlite::Result<()> {
    delete_note_fts(conn, at)?;
    conn.execute(
        "INSERT INTO notes_fts (text, book, chapter, verse) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![text, at.book, at.chapter, at.verse],
    )?;
    Ok(())
}

fn delete_note_fts(conn: &Connection, at: Ref) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM notes_fts WHERE book = ?1 AND chapter = ?2 AND verse = ?3",
        [at.book, at.chapter, at.verse],
    )?;
    Ok(())
}

pub fn list_notes(conn: &Connection) -> rusqlite::Result<Vec<Note>> {
    let mut stmt = conn.prepare(
        "SELECT book, chapter, verse, text, updated_at
         FROM notes
         ORDER BY book, chapter, verse",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(Note {
            book: row.get(0)?,
            chapter: row.get(1)?,
            verse: row.get(2)?,
            text: row.get(3)?,
            updated_at: row.get(4)?,
        })
    })?;
    rows.collect()
}

pub fn get_highlight(conn: &Connection, at: Ref) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT color FROM highlights
         WHERE book = ?1 AND chapter = ?2 AND verse = ?3
         ORDER BY id
         LIMIT 1",
        [at.book, at.chapter, at.verse],
        |row| row.get(0),
    )
    .optional()
}

pub fn set_highlight(
    conn: &Connection,
    at: Ref,
    color: Option<&str>,
) -> rusqlite::Result<Option<String>> {
    apply_highlights(
        conn,
        at.book,
        at.chapter,
        &[(at.verse, 0, WHOLE_VERSE)],
        color,
    )?;
    get_highlight(conn, at)
}

pub fn apply_highlights(
    conn: &Connection,
    book: u8,
    chapter: u8,
    spans: &[(u8, i32, i32)],
    color: Option<&str>,
) -> rusqlite::Result<()> {
    if spans.is_empty() {
        return Ok(());
    }
    let parsed = match color {
        None => None,
        Some(s) if s.trim().is_empty() || s.eq_ignore_ascii_case("none") => None,
        Some(s) => match parse_color(s) {
            Some(c) => Some(c),
            None => return Ok(()),
        },
    };
    for &(verse, start, end) in spans {
        let at = Ref {
            book,
            chapter,
            verse,
        };
        delete_overlapping(conn, at, start, end)?;
        if let Some(color) = parsed {
            conn.execute(
                "INSERT INTO highlights (book, chapter, verse, start, end, color, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![at.book, at.chapter, at.verse, start, end, color, now_unix()],
            )?;
        }
    }
    Ok(())
}

pub fn delete_bookmark(conn: &Connection, at: Ref) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM bookmarks WHERE book = ?1 AND chapter = ?2 AND verse = ?3",
        [at.book, at.chapter, at.verse],
    )?;
    Ok(())
}

pub fn chapter_marks(
    conn: &Connection,
    book: u8,
    chapter: u8,
) -> rusqlite::Result<HashMap<u8, VerseMarks>> {
    let mut map: HashMap<u8, VerseMarks> = HashMap::new();
    {
        let mut stmt =
            conn.prepare("SELECT verse FROM bookmarks WHERE book = ?1 AND chapter = ?2")?;
        let rows = stmt.query_map([book, chapter], |row| row.get::<_, u8>(0))?;
        for verse in rows {
            map.entry(verse?).or_default().bookmark = true;
        }
    }
    {
        let mut stmt = conn.prepare("SELECT verse FROM notes WHERE book = ?1 AND chapter = ?2")?;
        let rows = stmt.query_map([book, chapter], |row| row.get::<_, u8>(0))?;
        for verse in rows {
            map.entry(verse?).or_default().note = true;
        }
    }
    {
        let mut stmt = conn.prepare(
            "SELECT verse, start, end, color FROM highlights
             WHERE book = ?1 AND chapter = ?2
             ORDER BY id",
        )?;
        let rows = stmt.query_map([book, chapter], |row| {
            Ok((
                row.get::<_, u8>(0)?,
                row.get::<_, i32>(1)?,
                row.get::<_, i32>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (verse, start, end, color) = row?;
            map.entry(verse)
                .or_default()
                .highlights
                .push(HighlightMark { start, end, color });
        }
    }
    Ok(map)
}

pub fn export_entries(conn: &Connection) -> rusqlite::Result<Vec<ExportEntry>> {
    let mut stmt = conn.prepare(
        "SELECT
            v.book, v.chapter, v.verse,
            CASE WHEN b.book IS NOT NULL THEN 1 ELSE 0 END,
            h.color,
            n.text
         FROM (
            SELECT book, chapter, verse FROM bookmarks
            UNION
            SELECT book, chapter, verse FROM notes
            UNION
            SELECT book, chapter, verse FROM highlights
         ) AS v
         LEFT JOIN bookmarks AS b
            ON b.book = v.book AND b.chapter = v.chapter AND b.verse = v.verse
         LEFT JOIN (
            SELECT book, chapter, verse, MIN(color) AS color
            FROM highlights
            GROUP BY book, chapter, verse
         ) AS h
            ON h.book = v.book AND h.chapter = v.chapter AND h.verse = v.verse
         LEFT JOIN notes AS n
            ON n.book = v.book AND n.chapter = v.chapter AND n.verse = v.verse
         ORDER BY v.book, v.chapter, v.verse",
    )?;
    let rows = stmt.query_map([], |row| {
        let bookmark: i32 = row.get(3)?;
        let note: Option<String> = row.get(5)?;
        Ok(ExportEntry {
            book: row.get(0)?,
            chapter: row.get(1)?,
            verse: row.get(2)?,
            bookmark: bookmark != 0,
            highlight: row.get(4)?,
            note: note.filter(|s| !s.trim().is_empty()),
        })
    })?;
    rows.collect()
}

pub fn verse_quote(library: &Connection, book: u8, chapter: u8, verse: u8) -> String {
    match baruch_db::get_verse(library, book, chapter, verse) {
        Ok(v) => {
            let (stored, _) = layout::split_notes(&v.text);
            let (text, _) = layout::strip_supplied(&stored);
            text
        }
        Err(_) => String::new(),
    }
}

pub fn export_markdown(
    user: &Connection,
    library: &Connection,
    books: &[Book],
    kinds: ExportKinds,
) -> rusqlite::Result<String> {
    let entries: Vec<ExportEntry> = export_entries(user)?
        .into_iter()
        .filter_map(|e| e.restrict(kinds))
        .collect();
    Ok(render_export(&entries, library, books))
}

pub fn render_export(entries: &[ExportEntry], library: &Connection, books: &[Book]) -> String {
    let mut out = String::from("# Baruch notes\n");
    if entries.is_empty() {
        out.push_str("\nNo bookmarks, notes, or highlights.\n");
        return out;
    }
    let mut last_book = 0u8;
    for e in entries {
        out.push('\n');
        if last_book != 0 && e.book != last_book {
            out.push('\n');
        }
        last_book = e.book;
        let at = Ref {
            book: e.book,
            chapter: e.chapter,
            verse: e.verse,
        };
        out.push_str("## ");
        out.push_str(&nav::format_ref(books, at));
        out.push('\n');
        if let Some(color) = &e.highlight {
            out.push_str("**Highlight:** ");
            out.push_str(color);
            out.push('\n');
        }
        if e.bookmark {
            out.push_str("**Bookmark**\n");
        }
        let quote = verse_quote(library, e.book, e.chapter, e.verse);
        if !quote.is_empty() {
            for line in quote.lines() {
                out.push_str("> ");
                out.push_str(line);
                out.push('\n');
            }
        }
        if let Some(note) = &e.note {
            let note = note.trim();
            if !note.is_empty() {
                out.push('\n');
                out.push_str(note);
                out.push('\n');
            }
        }
    }
    out
}

/// A chapter's saved Passage Structure, if the reader has edited one. A layout
/// saved against a different word count (the library's text changed) is dropped,
/// since its line starts no longer point at the same words.
pub fn get_structure(
    conn: &Connection,
    book: u8,
    chapter: u8,
    word_count: usize,
) -> rusqlite::Result<Option<structure::Doc>> {
    let row: Option<(String, i64, String)> = conn
        .query_row(
            "SELECT mode, word_count, lines FROM passage_structure
             WHERE book = ?1 AND chapter = ?2",
            [book, chapter],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((mode, stored_count, lines)) = row else {
        return Ok(None);
    };
    if stored_count != word_count as i64 {
        return Ok(None);
    }
    let doc = structure::Mode::parse(&mode)
        .zip(structure::decode_lines(&lines))
        .and_then(|(mode, lines)| structure::Doc { mode, lines }.normalized(word_count));
    Ok(doc)
}

pub fn save_structure(
    conn: &Connection,
    book: u8,
    chapter: u8,
    word_count: usize,
    doc: &structure::Doc,
) -> rusqlite::Result<()> {
    let now = now_unix();
    conn.execute(
        "INSERT INTO passage_structure
            (book, chapter, mode, word_count, lines, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT (book, chapter) DO UPDATE SET
            mode = excluded.mode,
            word_count = excluded.word_count,
            lines = excluded.lines,
            updated_at = excluded.updated_at",
        rusqlite::params![
            book,
            chapter,
            doc.mode.as_str(),
            word_count as i64,
            structure::encode_lines(&doc.lines),
            now
        ],
    )?;
    Ok(())
}

pub fn delete_structure(conn: &Connection, book: u8, chapter: u8) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM passage_structure WHERE book = ?1 AND chapter = ?2",
        [book, chapter],
    )?;
    Ok(())
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(book: u8, chapter: u8, verse: u8) -> Ref {
        Ref {
            book,
            chapter,
            verse,
        }
    }

    fn seed_library() -> Connection {
        let conn = baruch_db::open_memory().unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO books (id, abbrev, name) VALUES (1, 'Ge', 'Genesis'), (2, 'Ex', 'Exodus');
            INSERT INTO verses (book, chapter, verse, text, para_break) VALUES
                (1, 1, 1, 'In the beginning God created the [heaven] and the earth. {Heb. created.}', 1),
                (1, 1, 2, 'And the earth was without form', 0),
                (2, 1, 1, 'Now these are the names of the children of Israel', 1);
            "#,
        )
        .unwrap();
        conn
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    }

    fn structure_doc() -> structure::Doc {
        structure::Doc {
            mode: structure::Mode::Poetry,
            lines: vec![
                structure::Line { start: 0, indent: 0, label: None },
                structure::Line {
                    start: 4,
                    indent: 1,
                    label: Some(structure::Relation::Reason),
                },
            ],
        }
    }

    #[test]
    fn structure_round_trips_and_updates_in_place() {
        let conn = open_memory().unwrap();
        assert_eq!(get_structure(&conn, 19, 23, 10).unwrap(), None);

        let mut doc = structure_doc();
        save_structure(&conn, 19, 23, 10, &doc).unwrap();
        assert_eq!(get_structure(&conn, 19, 23, 10).unwrap(), Some(doc.clone()));

        doc.lines[1].indent = 3;
        save_structure(&conn, 19, 23, 10, &doc).unwrap();
        assert_eq!(get_structure(&conn, 19, 23, 10).unwrap(), Some(doc));
        assert_eq!(count(&conn, "passage_structure"), 1);
    }

    #[test]
    fn structure_keeps_created_at_and_bumps_updated_at() {
        let conn = open_memory().unwrap();
        save_structure(&conn, 19, 23, 10, &structure_doc()).unwrap();
        conn.execute(
            "UPDATE passage_structure SET created_at = 1, updated_at = 1",
            [],
        )
        .unwrap();
        save_structure(&conn, 19, 23, 10, &structure_doc()).unwrap();
        let (created, updated): (i64, i64) = conn
            .query_row(
                "SELECT created_at, updated_at FROM passage_structure",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(created, 1);
        assert!(updated > 1);
    }

    #[test]
    fn structure_saved_for_other_text_is_ignored() {
        let conn = open_memory().unwrap();
        save_structure(&conn, 19, 23, 10, &structure_doc()).unwrap();
        assert_eq!(get_structure(&conn, 19, 23, 11).unwrap(), None);
    }

    #[test]
    fn corrupt_structure_is_ignored() {
        let conn = open_memory().unwrap();
        conn.execute(
            "INSERT INTO passage_structure VALUES (19, 23, 'poetry', 10, 'garbage', 0, 0)",
            [],
        )
        .unwrap();
        assert_eq!(get_structure(&conn, 19, 23, 10).unwrap(), None);
    }

    #[test]
    fn deleting_structure_restores_the_draft() {
        let conn = open_memory().unwrap();
        save_structure(&conn, 19, 23, 10, &structure_doc()).unwrap();
        delete_structure(&conn, 19, 23).unwrap();
        assert_eq!(get_structure(&conn, 19, 23, 10).unwrap(), None);
    }

    #[test]
    fn tests_never_touch_the_real_user_db() {
        if std::env::var_os("BARUCH_USER_DB").is_some()
            || std::env::var_os("BIBLE_APP_USER_DB").is_some()
        {
            return; // explicit override wins; nothing to check
        }
        let path = user_db_path().unwrap();
        assert!(path.starts_with(crate::config::test_dir()), "{path:?}");
    }

    #[test]
    fn user_db_path_in_joins_app_dir() {
        let dir = PathBuf::from("/tmp/xdg-data");
        assert_eq!(
            user_db_path_in(&dir),
            PathBuf::from("/tmp/xdg-data/baruch/user.sqlite")
        );
    }

    #[test]
    fn file_roundtrip_uses_temp_dir() {
        let dir = std::env::temp_dir().join(format!(
            "baruch-user-{}-{}",
            std::process::id(),
            now_unix()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = user_db_path_in(&dir);
        {
            let conn = open(&path).unwrap();
            assert!(toggle_bookmark(&conn, at(1, 1, 1)).unwrap());
            upsert_note(&conn, at(1, 1, 1), "a note").unwrap();
            set_highlight(&conn, at(1, 1, 1), Some("gold")).unwrap();
        }
        let conn = open(&path).unwrap();
        assert!(is_bookmarked(&conn, at(1, 1, 1)).unwrap());
        assert_eq!(
            get_note(&conn, at(1, 1, 1)).unwrap().as_deref(),
            Some("a note")
        );
        assert_eq!(
            get_highlight(&conn, at(1, 1, 1)).unwrap().as_deref(),
            Some("gold")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmark_toggle_and_uniqueness() {
        let conn = open_memory().unwrap();
        assert!(toggle_bookmark(&conn, at(1, 1, 1)).unwrap());
        assert!(is_bookmarked(&conn, at(1, 1, 1)).unwrap());
        assert_eq!(count(&conn, "bookmarks"), 1);
        let err = conn.execute(
            "INSERT INTO bookmarks (book, chapter, verse, created_at, label)
             VALUES (1, 1, 1, 0, '')",
            [],
        );
        assert!(err.is_err());
        assert!(!toggle_bookmark(&conn, at(1, 1, 1)).unwrap());
        assert!(!is_bookmarked(&conn, at(1, 1, 1)).unwrap());
        assert_eq!(count(&conn, "bookmarks"), 0);
        assert!(toggle_bookmark(&conn, at(1, 1, 1)).unwrap());
        assert!(toggle_bookmark(&conn, at(1, 1, 2)).unwrap());
        assert_eq!(list_bookmarks(&conn).unwrap().len(), 2);
    }

    #[test]
    fn note_upsert_replace_and_empty_deletes() {
        let conn = open_memory().unwrap();
        upsert_note(&conn, at(43, 3, 16), "first").unwrap();
        upsert_note(&conn, at(43, 3, 16), "  second  ").unwrap();
        assert_eq!(
            get_note(&conn, at(43, 3, 16)).unwrap().as_deref(),
            Some("second")
        );
        assert_eq!(count(&conn, "notes"), 1);
        upsert_note(&conn, at(43, 3, 16), "   \n").unwrap();
        assert_eq!(get_note(&conn, at(43, 3, 16)).unwrap(), None);
        assert_eq!(count(&conn, "notes"), 0);
        upsert_note(&conn, at(1, 1, 1), "genesis").unwrap();
        delete_note(&conn, at(1, 1, 1)).unwrap();
        assert!(list_notes(&conn).unwrap().is_empty());
    }

    #[test]
    fn highlight_set_replace_and_remove() {
        let conn = open_memory().unwrap();
        assert_eq!(
            set_highlight(&conn, at(1, 1, 1), Some("gold"))
                .unwrap()
                .as_deref(),
            Some("gold")
        );
        assert_eq!(
            set_highlight(&conn, at(1, 1, 1), Some("GREEN"))
                .unwrap()
                .as_deref(),
            Some("green")
        );
        assert_eq!(count(&conn, "highlights"), 1);
        assert_eq!(
            get_highlight(&conn, at(1, 1, 1)).unwrap().as_deref(),
            Some("green")
        );
        assert_eq!(
            set_highlight(&conn, at(1, 1, 1), Some("nope"))
                .unwrap()
                .as_deref(),
            Some("green")
        );
        assert_eq!(count(&conn, "highlights"), 1);
        set_highlight(&conn, at(1, 1, 1), Some("none")).unwrap();
        assert_eq!(get_highlight(&conn, at(1, 1, 1)).unwrap(), None);
        set_highlight(&conn, at(1, 1, 1), Some("blue")).unwrap();
        set_highlight(&conn, at(1, 1, 1), None).unwrap();
        assert_eq!(count(&conn, "highlights"), 0);
    }

    #[test]
    fn highlight_ranges_on_one_verse() {
        let conn = open_memory().unwrap();
        apply_highlights(&conn, 1, 1, &[(1, 2, 6)], Some("gold")).unwrap();
        apply_highlights(&conn, 1, 1, &[(1, 10, 14)], Some("blue")).unwrap();
        let marks = chapter_marks(&conn, 1, 1).unwrap();
        assert_eq!(marks[&1].highlights.len(), 2);
        assert_eq!(marks[&1].highlights[0].color, "gold");
        assert_eq!(marks[&1].highlights[0].start, 2);
        assert_eq!(marks[&1].highlights[1].color, "blue");
        apply_highlights(&conn, 1, 1, &[(1, 4, 12)], Some("green")).unwrap();
        let marks = chapter_marks(&conn, 1, 1).unwrap();
        assert_eq!(marks[&1].highlights.len(), 1);
        assert_eq!(marks[&1].highlight(), Some("green"));
        apply_highlights(&conn, 1, 1, &[(1, 4, 12)], Some("none")).unwrap();
        assert!(chapter_marks(&conn, 1, 1).unwrap().is_empty());
    }

    #[test]
    fn spans_overlap_highlight_only_when_touching_a_stored_range() {
        let conn = open_memory().unwrap();
        assert!(!spans_overlap_highlight(&conn, 1, 1, &[(1, 0, 20)]).unwrap());
        apply_highlights(&conn, 1, 1, &[(1, 10, 14)], Some("gold")).unwrap();
        // Before, after, and touching-but-not-overlapping ranges don't count.
        assert!(!spans_overlap_highlight(&conn, 1, 1, &[(1, 2, 6)]).unwrap());
        assert!(!spans_overlap_highlight(&conn, 1, 1, &[(1, 14, 20)]).unwrap());
        assert!(!spans_overlap_highlight(&conn, 1, 1, &[(1, 4, 10)]).unwrap());
        // Other verses, chapters, and books don't count.
        assert!(!spans_overlap_highlight(&conn, 1, 1, &[(2, 10, 14)]).unwrap());
        assert!(!spans_overlap_highlight(&conn, 1, 2, &[(1, 10, 14)]).unwrap());
        assert!(!spans_overlap_highlight(&conn, 2, 1, &[(1, 10, 14)]).unwrap());
        // Any overlap counts, including via a later span or a whole-verse range.
        assert!(spans_overlap_highlight(&conn, 1, 1, &[(1, 12, 13)]).unwrap());
        assert!(spans_overlap_highlight(&conn, 1, 1, &[(2, 0, 5), (1, 13, 20)]).unwrap());
        assert!(spans_overlap_highlight(&conn, 1, 1, &[(1, 0, WHOLE_VERSE)]).unwrap());
        set_highlight(&conn, at(1, 1, 3), Some("blue")).unwrap();
        assert!(spans_overlap_highlight(&conn, 1, 1, &[(3, 40, 45)]).unwrap());
    }

    #[test]
    fn migrates_v1_highlights_to_whole_verse_range() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE highlights (
                book INTEGER NOT NULL,
                chapter INTEGER NOT NULL,
                verse INTEGER NOT NULL,
                color TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (book, chapter, verse)
            );
            INSERT INTO highlights (book, chapter, verse, color, created_at)
            VALUES (1, 1, 1, 'gold', 0);
            "#,
        )
        .unwrap();
        init_schema(&conn).unwrap();
        let marks = chapter_marks(&conn, 1, 1).unwrap();
        assert_eq!(marks[&1].highlight(), Some("gold"));
        assert_eq!(marks[&1].highlights[0].start, 0);
        assert_eq!(marks[&1].highlights[0].end, WHOLE_VERSE);
        apply_highlights(&conn, 1, 1, &[(1, 3, 8)], Some("rose")).unwrap();
        let marks = chapter_marks(&conn, 1, 1).unwrap();
        assert_eq!(marks[&1].highlights.len(), 1);
        assert_eq!(marks[&1].highlight(), Some("rose"));
        assert_eq!(marks[&1].highlights[0].start, 3);
    }

    #[test]
    fn chapter_marks_merge_three_tables() {
        let conn = open_memory().unwrap();
        toggle_bookmark(&conn, at(1, 1, 1)).unwrap();
        upsert_note(&conn, at(1, 1, 1), "note").unwrap();
        set_highlight(&conn, at(1, 1, 2), Some("rose")).unwrap();
        upsert_note(&conn, at(1, 2, 1), "other chapter").unwrap();
        let marks = chapter_marks(&conn, 1, 1).unwrap();
        assert_eq!(marks.len(), 2);
        assert!(marks[&1].bookmark);
        assert!(marks[&1].note);
        assert!(marks[&1].highlight().is_none());
        assert!(!marks[&2].bookmark);
        assert_eq!(marks[&2].highlight(), Some("rose"));
        assert_eq!(marks[&2].highlights[0].end, WHOLE_VERSE);
        assert!(!marks.contains_key(&3));
    }

    #[test]
    fn export_markdown_citation_quote_without_notes_or_brackets() {
        let library = seed_library();
        let user = open_memory().unwrap();
        let books = baruch_db::books(&library).unwrap();
        toggle_bookmark(&user, at(1, 1, 1)).unwrap();
        set_highlight(&user, at(1, 1, 1), Some("gold")).unwrap();
        upsert_note(&user, at(1, 1, 1), "My note text here.").unwrap();
        upsert_note(&user, at(2, 1, 1), "An Exodus note.").unwrap();
        let md = export_markdown(&user, &library, &books, ExportKinds::ALL).unwrap();
        assert!(md.starts_with("# Baruch notes\n"));
        assert!(md.contains("## Genesis 1:1"));
        assert!(md.contains("**Highlight:** gold"));
        assert!(md.contains("**Bookmark**"));
        assert!(md.contains("> In the beginning God created the heaven and the earth."));
        assert!(!md.contains("{Heb."));
        assert!(!md.contains("[heaven]"));
        assert!(!md.contains("Heb. created"));
        assert!(md.contains("My note text here."));
        assert!(md.contains("## Exodus 1:1"));
        assert!(md.contains("An Exodus note."));
        let genesis = md.find("## Genesis 1:1").unwrap();
        let exodus = md.find("## Exodus 1:1").unwrap();
        assert!(genesis < exodus);
    }

    #[test]
    fn export_markdown_only_includes_selected_kinds() {
        let library = seed_library();
        let user = open_memory().unwrap();
        let books = baruch_db::books(&library).unwrap();
        toggle_bookmark(&user, at(1, 1, 1)).unwrap();
        set_highlight(&user, at(1, 1, 2), Some("gold")).unwrap();
        upsert_note(&user, at(1, 1, 1), "Genesis note.").unwrap();
        upsert_note(&user, at(2, 1, 1), "Exodus note.").unwrap();
        let kinds = ExportKinds {
            bookmarks: false,
            notes: true,
            highlights: false,
        };
        let md = export_markdown(&user, &library, &books, kinds).unwrap();
        assert!(md.contains("## Genesis 1:1"));
        assert!(md.contains("Genesis note."));
        assert!(md.contains("## Exodus 1:1"));
        assert!(!md.contains("**Bookmark**"));
        assert!(!md.contains("## Genesis 1:2"));
        assert!(!md.contains("**Highlight:**"));

        let kinds = ExportKinds {
            bookmarks: true,
            notes: false,
            highlights: false,
        };
        let md = export_markdown(&user, &library, &books, kinds).unwrap();
        assert!(md.contains("## Genesis 1:1"));
        assert!(md.contains("**Bookmark**"));
        assert!(!md.contains("Genesis note."));
        assert!(!md.contains("## Exodus 1:1"));
    }

    #[test]
    fn note_search_finds_saved_text() {
        let user = open_memory().unwrap();
        upsert_note(&user, at(43, 3, 16), "a note about everlasting life").unwrap();
        upsert_note(&user, at(1, 1, 1), "creation").unwrap();
        let query =
            baruch_db::compile_query("everlasting", baruch_db::MatchMode::ExactWord).unwrap();
        let page = search_notes(&user, &query, 1, 66, None, None, 0, 20).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.hits.len(), 1);
        assert_eq!(
            (page.hits[0].book, page.hits[0].chapter, page.hits[0].verse),
            (43, 3, 16)
        );
        assert_eq!(page.by_book, vec![(43, 1)]);
        delete_note(&user, at(43, 3, 16)).unwrap();
        let page = search_notes(&user, &query, 1, 66, None, None, 0, 20).unwrap();
        assert_eq!(page.total, 0);
        assert!(page.hits.is_empty());
    }

    #[test]
    fn parse_color_accepts_known_names() {
        assert_eq!(parse_color("Gold"), Some("gold"));
        assert_eq!(parse_color(" rose "), Some("rose"));
        assert_eq!(parse_color("purple"), None);
        assert_eq!(parse_color(""), None);
        assert_eq!(parse_color(DEFAULT_HIGHLIGHT), Some("gold"));
    }
}
