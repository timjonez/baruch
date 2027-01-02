//! Application state and domain actions for the Rune Bible reader.

use crate::analytics::{self, track, track_with};
use crate::config;
use crate::highlight::HighlightQuery;
use crate::history::History;
use crate::layout::{self, ChapterLayout, LayoutOpts};
use crate::nav::{self, Ref, ReferenceLookup, VerseRange};
use crate::see_refs::{self, SeeLink};
use crate::updater::{self, CheckOutcome, ReleaseInfo, UpdateStatus};
use crate::structure_state::StructureState;
use crate::user_db::{self, Bookmark, ExportKinds, Note, VerseMarks};
use crate::workspace::TabKind;
use baruch_db::{
    self as db, Baseline, Book, BookCount, ChapterCount, ClickedDict, DictEntry, DictHit,
    DictModule, LibraryHit, MatchMode, Occurrence, SearchCursor, SearchScope, StrongDef, Verse,
    VerseFilter, VerseIndex, WordGroup, WordOpts, WordRow, WordStats, WordTarget,
};
use rune::{TextEdit, Tx};
use rusqlite::Connection;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

/// Shows the save dialog and writes `markdown` to the chosen file. Returns the
/// toast to show, or `None` when the user cancelled.
pub(crate) fn save_export(dialog: rfd::FileDialog, markdown: &str) -> Option<String> {
    let path = dialog.save_file()?;
    Some(match std::fs::write(&path, markdown) {
        Ok(()) => format!("Exported to {}", path.display()),
        Err(err) => format!("Export failed: {err}"),
    })
}

pub const MHC_MODULE: &str = "MHC";
pub const TSK_MODULE: &str = "TSK";

#[derive(Clone)]
pub struct ChapterCache {
    pub book: u8,
    pub chapter: u8,
    pub paragraphs: bool,
    pub interlinear: bool,
    pub verses: Vec<Verse>,
    pub layout: ChapterLayout,
    pub marks: HashMap<u8, VerseMarks>,
    pub mhc_verses: Vec<u8>,
    pub tsk_verses: Vec<u8>,
}

impl ChapterCache {
    fn has_opts(&self, opts: LayoutOpts) -> bool {
        self.paragraphs == opts.paragraphs && self.interlinear == opts.interlinear
    }
}

#[derive(Clone, Default)]
pub struct StudyCache {
    pub at: Option<Ref>,
    pub title: String,
    pub sections: Vec<(u8, String, String)>, // (verse, heading, body)
}

#[derive(Clone)]
pub struct SearchState {
    pub query: TextEdit,
    pub scope: SearchScope,
    pub mode: MatchMode,
    pub match_case: bool,
    pub book_chip: Option<u8>,
    pub by_book: Vec<BookCount>,
    pub total: i64,
    pub hits: Vec<LibraryHit>,
    pub cursor: Option<SearchCursor>,
    /// What to highlight in results, following the match mode.
    pub highlight: HighlightQuery,
    pub strongs_code: Option<String>,
    pub strongs_hits: Vec<Occurrence>,
    pub strongs_total: usize,
    pub goto_ref: Option<Ref>,
    pub selected: usize,
    /// Window clock (seconds) when a typed query should run; set while typing so
    /// results wait for a pause instead of re-querying on every keystroke.
    pub due: Option<f64>,
}

/// Pause after the last keystroke before a typed search runs.
pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);

/// Windows narrower than this, in logical pixels, open "beside" views as tabs.
pub const NARROW_WINDOW_PX: f32 = 720.0;

/// Pointer travel in logical points before pressing a tab becomes a reorder drag.
pub const TAB_DRAG_SLOP: f32 = 4.0;
/// Gap between tabs in the header bar (logical points).
pub const TAB_BAR_GAP: f32 = 4.0;

/// Active pointer gesture on a header tab for drag-to-reorder.
#[derive(Clone, Debug, PartialEq)]
pub struct TabDrag {
    /// Tab index where the press began.
    pub from: usize,
    /// Target index where the dragged tab will land if dropped now.
    pub to: usize,
    /// Resting `[x, width]` of every tab when the press began.
    pub rects: Vec<[f32; 2]>,
    /// Clamped horizontal offset for the dragged tab, in logical points.
    pub dx: f32,
    /// True once pointer travel has crossed `TAB_DRAG_SLOP`.
    pub active: bool,
}

impl TabDrag {
    pub fn new(from: usize, rects: Vec<[f32; 2]>) -> Self {
        Self {
            from,
            to: from,
            rects,
            dx: 0.0,
            active: false,
        }
    }

    /// Advance the gesture with horizontal pointer travel `raw_dx` since press.
    /// Returns whether the rendered tab offsets changed.
    pub fn update(&mut self, raw_dx: f32) -> bool {
        if !raw_dx.is_finite() || self.rects.len() <= 1 || self.from >= self.rects.len() {
            return false;
        }
        let was_active = self.active;
        if !self.active {
            if raw_dx.abs() < TAB_DRAG_SLOP {
                return false;
            }
            self.active = true;
        }
        let n = self.rects.len();
        let base_x = self.rects[0][0];
        let from_x = self.rects[self.from][0];

        // Compute the resting left edge of the dragged tab at every candidate slot `0..n`.
        let mut slots = Vec::with_capacity(n);
        let mut cursor = base_x;
        slots.push(cursor);
        for (i, &[_, w]) in self.rects.iter().enumerate() {
            if i != self.from {
                cursor += w + TAB_BAR_GAP;
                slots.push(cursor);
            }
        }

        let min_dx = slots[0] - from_x;
        let max_dx = slots[n - 1] - from_x;
        let clamped_dx = raw_dx.clamp(min_dx, max_dx);
        let cur_x = from_x + clamped_dx;

        let mut best = self.from;
        let mut best_dist = f32::INFINITY;
        for (k, &slot_x) in slots.iter().enumerate() {
            let dist = (cur_x - slot_x).abs();
            if dist < best_dist {
                best_dist = dist;
                best = k;
            }
        }

        let changed = !was_active || self.dx != clamped_dx || self.to != best;
        self.dx = clamped_dx;
        self.to = best;
        changed
    }

    /// Horizontal visual offset (in logical points) for tab `index` during the drag.
    pub fn shift(&self, index: usize) -> f32 {
        if !self.active || self.from >= self.rects.len() {
            return 0.0;
        }
        if index == self.from {
            return self.dx;
        }
        let drag_pitch = self.rects[self.from][1] + TAB_BAR_GAP;
        if self.from < index && index <= self.to {
            -drag_pitch
        } else if self.to <= index && index < self.from {
            drag_pitch
        } else {
            0.0
        }
    }
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            query: TextEdit::new(""),
            scope: SearchScope::Kjv,
            mode: MatchMode::Phrase,
            match_case: false,
            book_chip: None,
            by_book: Vec::new(),
            total: 0,
            hits: Vec::new(),
            cursor: None,
            highlight: HighlightQuery::default(),
            strongs_code: None,
            strongs_hits: Vec::new(),
            strongs_total: 0,
            goto_ref: None,
            selected: 0,
            due: None,
        }
    }
}

#[derive(Clone)]
pub struct LibraryState {
    pub module: String,
    pub filter: TextEdit,
    pub hits: Vec<DictHit>,
    pub entry_index: Option<i32>,
    pub entry_headword: Option<String>,
    pub entry_body: Option<String>,
    /// "See X" cross-references in `entry_body` to other entries of `module`.
    pub entry_links: Vec<SeeLink>,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            module: String::new(),
            filter: TextEdit::new(""),
            hits: Vec::new(),
            entry_index: None,
            entry_headword: None,
            entry_body: None,
            entry_links: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum WordSortCol {
    Word,
    #[default]
    Count,
    PerK,
    Keyness,
    Strongs,
}

#[derive(Clone)]
pub struct WordDetail {
    pub row: WordRow,
    pub chapters: Vec<ChapterCount>,
    pub codes: Vec<(String, String, i64)>, // (code, lemma, count)
    pub renderings: Vec<(String, i64)>,
}

#[derive(Clone)]
pub struct WordStudyState {
    pub opts: WordOpts,
    pub stats: WordStats,
    pub loaded_range: Option<VerseRange>,
    pub selected_key: Option<String>,
    pub sort_col: WordSortCol,
    pub sort_desc: bool,
    pub detail: Option<WordDetail>,
}

impl Default for WordStudyState {
    fn default() -> Self {
        Self {
            opts: WordOpts::default(),
            stats: WordStats::default(),
            loaded_range: None,
            selected_key: None,
            sort_col: WordSortCol::Count,
            sort_desc: true,
            detail: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WsPickTarget {
    FromBook,
    FromChapter,
    FromVerse,
    ToBook,
    ToChapter,
    ToVerse,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RefPart {
    Chapter,
    Verse,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VerseJump {
    pub at: Ref,
    pub highlight: bool,
}

/// Where continuous reading is: the reel chapter on the reading line and how far its
/// section's top sits below the top of the viewport (negative once scrolled past).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReelSpot {
    pub book: u8,
    pub chapter: u8,
    pub dy: f32,
}

const VERSE_HIGHLIGHT_HOLD: Duration = Duration::from_millis(1500);
const VERSE_HIGHLIGHT_FADE: Duration = Duration::from_millis(500);

pub struct VerseHighlight {
    pub at: Ref,
    pub strength: f32,
    fade_at: f64,
}

pub struct Tab {
    pub id: u64,
    pub kind: TabKind,
    pub guest: Option<Box<Tab>>,
    pub history: History<TabKind>,
    pub chapter: Option<ChapterCache>,
    /// Continuous reading: the run of chapters shown one after another, in order. The
    /// one at `kind`'s ref is also `chapter`.
    pub reel: Vec<ChapterCache>,
    /// Bumped when the reel restarts at a new chapter, so its scroll opens at the top.
    pub reel_gen: u64,
    /// Window top and height of the passage's scroll viewport, for finding which reel
    /// chapter is being read and where a jump lands its verse.
    pub reel_view: [f32; 2],
    /// The reader's place in the reel, so a passage that leaves the screen (another tab,
    /// a split opening) comes back where it was rather than at the top of the reel.
    pub reel_spot: Option<ReelSpot>,
    /// Navigation waiting for its passage text to be laid out.
    pub verse_jump: Option<VerseJump>,
    /// Brief arrival cue, independent of search matches and saved highlights.
    pub verse_highlight: Option<VerseHighlight>,
    pub mhc: StudyCache,
    pub tsk: StudyCache,
    pub search: SearchState,
    pub library: LibraryState,
    pub word_study: WordStudyState,
    pub structure: StructureState,
    pub note_editor: TextEdit,
    /// The verse chosen in this Bookmarks or Notes list.
    pub mark_ref: Option<Ref>,
    pub highlight_ranges: Vec<(i32, i32)>,
    /// Reference chosen in a blank tab's Read pickers, waiting for the Open button.
    pub launch_ref: Option<Ref>,
    /// Last vertical scroll offset per scrollable slot (`slot -> (content_key, y)`), so
    /// remounting a pane (switching tabs, toggling splits, moving a pane) restores place.
    pub scroll_offsets: Rc<RefCell<HashMap<&'static str, (String, f32)>>>,
}

impl Tab {
    pub fn new(id: u64, kind: TabKind) -> Self {
        let history = History::new(kind.clone());
        let verse_jump = match &kind {
            TabKind::Passage { at } => Some(VerseJump {
                at: *at,
                highlight: true,
            }),
            _ => None,
        };
        Self {
            id,
            kind,
            guest: None,
            history,
            chapter: None,
            reel: Vec::new(),
            reel_gen: 0,
            reel_view: [0.0, 0.0],
            reel_spot: None,
            verse_jump,
            verse_highlight: None,
            mhc: StudyCache::default(),
            tsk: StudyCache::default(),
            search: SearchState::default(),
            library: LibraryState::default(),
            word_study: WordStudyState::default(),
            structure: StructureState::default(),
            note_editor: TextEdit::new(""),
            mark_ref: None,
            highlight_ranges: Vec::new(),
            launch_ref: None,
            scroll_offsets: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    fn queue_verse_jump(&mut self, at: Ref, highlight: bool) {
        self.verse_jump = Some(VerseJump { at, highlight });
        self.verse_highlight = None;
    }

    pub fn show_verse_highlight(&mut self, at: Ref, tx: &mut Tx) {
        self.verse_highlight = Some(VerseHighlight {
            at,
            strength: 1.0,
            fade_at: tx.clock() + VERSE_HIGHLIGHT_HOLD.as_secs_f64(),
        });
        tx.wake_after(VERSE_HIGHLIGHT_HOLD);
    }

    fn update_verse_highlight(&mut self, now: f64, tx: &mut Tx) -> bool {
        let Some(cue) = &mut self.verse_highlight else {
            return false;
        };
        let elapsed = now - cue.fade_at;
        if elapsed < 0.0 {
            tx.wake_after(Duration::from_secs_f64(-elapsed));
            return false;
        }
        let strength = (1.0 - elapsed / VERSE_HIGHLIGHT_FADE.as_secs_f64()) as f32;
        if strength <= 0.0 {
            self.verse_highlight = None;
            return true;
        }
        tx.wake_after(Duration::ZERO);
        let changed = cue.strength != strength;
        cue.strength = strength;
        changed
    }

    pub fn title(&self, books: &[Book]) -> String {
        match &self.kind {
            TabKind::Passage { at } => nav::format_chapter(books, at.book, at.chapter),
            TabKind::Mhc { at, .. } => {
                format!("Henry · {}", nav::format_chapter(books, at.book, at.chapter))
            }
            TabKind::Tsk { at, .. } => {
                format!("Treasury · {}", nav::format_chapter(books, at.book, at.chapter))
            }
            TabKind::Library { headword, module } => {
                if let Some(hw) = headword {
                    format!("{hw} · {module}")
                } else if !module.is_empty() {
                    format!("Library · {module}")
                } else {
                    "Library".into()
                }
            }
            TabKind::Bookmarks => "Bookmarks".into(),
            TabKind::Notes => "Notes".into(),
            TabKind::Note { at } => format!("Note · {}", nav::format_ref(books, *at)),
            TabKind::Search => {
                let q = self.search.query.text.trim();
                if q.is_empty() {
                    "Search".into()
                } else {
                    format!("Search · {q}")
                }
            }
            TabKind::WordStudy { .. } => "Word Study".into(),
            TabKind::Structure { at } => {
                format!("Structure · {}", nav::format_chapter(books, at.book, at.chapter))
            }
            TabKind::Blank => "New Tab".into(),
        }
    }

    fn pane_mut(&mut self, is_guest: bool) -> Option<&mut Tab> {
        if is_guest {
            self.guest.as_deref_mut()
        } else {
            Some(self)
        }
    }
}

#[derive(Clone)]
pub struct WordSourceTab {
    pub id: String,
    pub label: String,
    pub kind: WordSourceKind,
}

#[derive(Clone)]
pub enum WordSourceKind {
    Strongs {
        defs: Vec<StrongDef>,
        counts: Vec<usize>,
    },
    Lexicon {
        entries: Vec<DictEntry>,
    },
    Dict {
        entries: Vec<DictEntry>,
        active: usize,
    },
}

/// A resource's "Open beside / Open in new tab" menu, at the right-click point.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceMenu {
    pub label: String,
    pub module: String,
    pub headword: Option<String>,
    pub pos: [f32; 2],
}

#[derive(Clone)]
pub struct WordLookupState {
    pub word: String,
    pub word_idx: usize,
    pub sources: Vec<WordSourceTab>,
    pub active_source: usize,
    pub rect: Option<[f32; 4]>,
}

#[derive(Clone)]
pub struct TskPopoverState {
    pub verse: u8,
    pub letter: String,
    pub heading: String,
    pub dests: Vec<Ref>,
    pub selected: usize,
    pub preview_ref: Option<Ref>,
    pub preview_text: String,
    pub rect: Option<[f32; 4]>,
}

pub enum Overlay {
    None,
    BookPicker {
        filter: TextEdit,
        for_guest: bool,
    },
    RefNumberPicker {
        part: RefPart,
        at: Ref,
        for_guest: bool,
    },
    GotoDialog {
        input: TextEdit,
    },
    ShortcutsDialog,
    /// First-launch question: share anonymous usage stats?
    AnalyticsConsent,
    ExportDialog {
        kinds: ExportKinds,
    },
    AboutDialog {
        section: usize,
    },
    AppMenu,
    StudyMenu,
    WordLookup(WordLookupState),
    TskPopover(TskPopoverState),
    TranslatorNote {
        verse: u8,
        text: String,
        rect: Option<[f32; 4]>,
    },
    VerseMenu {
        at: Ref,
        has_mhc: bool,
        has_tsk: bool,
        bookmarked: bool,
        has_note: bool,
        highlight: Option<String>,
        highlight_spans: Vec<(u8, i32, i32)>,
        /// Whether the selection overlaps an existing highlight (i.e. Clear would do something).
        selection_highlighted: bool,
        pos: [f32; 2],
    },
    CiteMenu {
        at: Ref,
        pos: [f32; 2],
    },
    WordStudyRangePicker {
        target: WsPickTarget,
        for_guest: bool,
    },
    LibraryModulePicker {
        for_guest: bool,
    },
}

pub struct AppState {
    pub db: Option<Rc<Connection>>,
    pub user_db: Option<Rc<Connection>>,
    pub db_error: Option<String>,
    pub books: Vec<Book>,
    verse_index: VerseIndex,
    pub dict_modules: Vec<DictModule>,
    pub config: config::State,
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    pub next_tab_id: u64,
    pub split_ratio: f32,
    pub theme_override: Option<bool>,
    /// When false, navigation and setting changes stay in memory instead of being
    /// written to `state.toml`. Snapshot scenes turn this off so rendering a scene
    /// never moves the user's saved reading position.
    pub persist: bool,
    pub overlay: Overlay,
    pub app_menu_library_open: bool,
    /// The passage last clicked is the side pane's, not the tab's own (a verse
    /// opened beside Search, or the right half of a passage split). Word, TSK,
    /// note, and verse popovers read that pane's chapter.
    pub reading_guest: bool,
    /// Right-click menu for a resource in a popover's source list. It stacks on
    /// top of the popover, which stays open beneath it.
    pub resource_menu: Option<ResourceMenu>,
    pub popover_drag: [f32; 2],
    pub popover_size: Option<[f32; 2]>,
    pub drag_start_col_w: f32,
    pub drag_start_popover: [f32; 2],
    pub drag_start_popover_size: [f32; 2],
    pub drag_start_split: f32,
    pub tab_drag: Option<TabDrag>,
    pub toast: Option<String>,
    pub bookmarks_cache: Vec<Bookmark>,
    pub notes_cache: Vec<Note>,
    /// Logical width of the main window, recorded by each view build.
    pub window_width: Cell<f32>,
    pub window_height: f32,
    pub update_status: UpdateStatus,
    pub app_handle: Option<rune::AppHandle<AppState>>,
    /// Verses per Strong's code, keyed by the uppercased code. Counting scans
    /// every tagged word in the Bible, so each code is counted once.
    pub strongs_counts: HashMap<String, usize>,
}

impl AppState {
    pub fn init() -> Self {
        let cfg = config::load_state();
        let library = config::locate_database().and_then(|path| {
            let conn = db::open(&path).map_err(|e| e.to_string())?;
            let verse_index = db::verse_index(&conn).map_err(|e| e.to_string())?;
            Ok((conn, verse_index))
        });
        let (db, db_error, books, verse_index, dict_modules) = match library {
            Ok((conn, verse_index)) => {
                let books = db::books(&conn).unwrap_or_default();
                let mut mods = db::dictionary_modules(&conn).unwrap_or_default();
                let lex = db::lexicon_modules(&conn).unwrap_or_default();
                for l in lex {
                    if !mods.iter().any(|m| m.id == l.id) {
                        mods.push(l);
                    }
                }
                if !mods.iter().any(|m| m.id == db::STRONGS_MODULE) {
                    mods.push(db::DictModule {
                        id: db::STRONGS_MODULE.to_string(),
                        title: "Strong's Concordance".to_string(),
                        kind: "lexicon".to_string(),
                    });
                }
                (Some(Rc::new(conn)), None, books, verse_index, mods)
            }
            Err(e) => (None, Some(e), Vec::new(), VerseIndex::new(), Vec::new()),
        };

        let user_db = user_db::open_default().ok().map(Rc::new);

        let initial_ref = Ref {
            book: cfg.book.max(1),
            chapter: cfg.chapter.max(1),
            verse: cfg.verse.max(1),
        };
        let mut first_tab = Tab::new(1, TabKind::Passage { at: initial_ref });
        first_tab.queue_verse_jump(initial_ref, false);
        if let Some(m) = dict_modules.first() {
            first_tab.library.module = m.id.clone();
        }
        first_tab.search.mode = match cfg.search_mode {
            1 => MatchMode::AllWords,
            2 => MatchMode::AnyWord,
            3 => MatchMode::ExactWord,
            _ => MatchMode::Phrase,
        };
        first_tab.search.match_case = cfg.search_match_case;

        let mut app = Self {
            db,
            user_db,
            db_error,
            books,
            verse_index,
            dict_modules,
            config: cfg,
            tabs: vec![first_tab],
            active_tab: 0,
            next_tab_id: 2,
            split_ratio: 0.56,
            theme_override: None,
            persist: true,
            overlay: Overlay::None,
            app_menu_library_open: false,
            reading_guest: false,
            resource_menu: None,
            popover_drag: [0.0, 0.0],
            popover_size: None,
            drag_start_col_w: 0.0,
            drag_start_popover: [0.0, 0.0],
            drag_start_popover_size: [0.0, 0.0],
            drag_start_split: 0.56,
            tab_drag: None,
            toast: None,
            bookmarks_cache: Vec::new(),
            notes_cache: Vec::new(),
            window_width: Cell::new(1280.0),
            window_height: 840.0,
            update_status: UpdateStatus::Idle,
            app_handle: None,
            strongs_counts: HashMap::new(),
        };
        if analytics::available() && app.config.analytics.is_none() {
            app.overlay = Overlay::AnalyticsConsent;
        }
        app.reload_marks_lists();
        app.ensure_active_loaded();
        app
    }

    /// Record the user's answer to sharing usage stats and start or stop sending.
    pub fn set_analytics(&mut self, on: bool) {
        if matches!(self.overlay, Overlay::AnalyticsConsent) {
            self.overlay = Overlay::None;
        }
        self.config.analytics = Some(on);
        self.persist_config();
        self.start_analytics();
    }

    /// Begin (or stop) sending according to the saved consent.
    pub fn start_analytics(&self) {
        let launch = self.analytics_launch_props();
        analytics::set_enabled(self.config.analytics == Some(true), move || launch);
    }

    /// Settings snapshot sent with the launch event. No reading position or content.
    fn analytics_launch_props(&self) -> analytics::Props {
        let mut props: analytics::Props = vec![
            ("layout", if self.config.paragraphs { "paragraphs" } else { "verses" }.into()),
            ("continuous", self.config.continuous.into()),
            ("font_size", self.config.font_size.into()),
            (
                "column_width",
                if self.config.column_width > 0 { "custom" } else { "auto" }.into(),
            ),
            ("install", updater::install_kind().into()),
            ("has_bookmarks", (!self.bookmarks_cache.is_empty()).into()),
            ("has_notes", (!self.notes_cache.is_empty()).into()),
        ];
        if cfg!(target_os = "linux") {
            if let Ok(desktop) = std::env::var("XDG_CURRENT_DESKTOP") {
                props.push(("desktop", desktop.chars().take(40).collect::<String>().into()));
            }
        }
        props
    }

    /// Unique KJV verses tagged with `code`, counted once per code.
    pub fn strongs_count(&mut self, code: &str) -> usize {
        let key = code.trim().to_ascii_uppercase();
        if let Some(&n) = self.strongs_counts.get(&key) {
            return n;
        }
        let Some(db) = self.db.as_deref() else { return 0 };
        let Ok(n) = db::strongs_occurrence_count(db, &key) else {
            return 0;
        };
        self.strongs_counts.insert(key, n);
        n
    }

    pub fn check_for_updates(&mut self) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let installed_db_sha = config::installed_db_sha256();
        std::thread::spawn(move || {
            let result = updater::check_for_update(installed_db_sha.as_deref());
            handle.update(move |s, _| match result {
                Ok(CheckOutcome::UpdateAvailable(info)) => {
                    s.update_status = UpdateStatus::Available(info);
                }
                Ok(CheckOutcome::UpToDate) => {
                    s.update_status = UpdateStatus::Idle;
                    s.set_toast(format!(
                        "Baruch is up to date (v{})",
                        updater::CURRENT_VERSION
                    ));
                }
                Err(message) => {
                    s.update_status = UpdateStatus::Error {
                        message,
                        retry_install: None,
                    };
                }
            });
        });
    }

    pub fn start_install_update(&mut self, release: ReleaseInfo) {
        if matches!(self.update_status, UpdateStatus::Downloading { .. }) {
            return;
        }
        if updater::PACKAGED {
            self.update_status = UpdateStatus::Idle;
            match updater::open_release_page(&release) {
                Ok(()) => self.set_toast(format!(
                    "Download the v{} package from the release page",
                    release.version
                )),
                Err(message) => {
                    self.update_status = UpdateStatus::Error {
                        message,
                        retry_install: None,
                    }
                }
            }
            return;
        }
        self.persist_config();
        let version = release.version.clone();
        self.update_status = UpdateStatus::Downloading {
            version: version.clone(),
            stage: "Downloading update…".to_string(),
        };
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        std::thread::spawn(move || {
            let progress_handle = handle.clone();
            let progress_version = version.clone();
            let res = updater::install_update(&release, |stage| {
                let stage = stage.to_string();
                let ver = progress_version.clone();
                progress_handle.update(move |s, _| {
                    s.update_status = UpdateStatus::Downloading {
                        version: ver,
                        stage,
                    };
                });
            });
            match res {
                Ok(()) => {
                    let ver = version.clone();
                    handle.update(move |s, _| {
                        s.update_status = UpdateStatus::ReadyToRestart { version: ver };
                    });
                    if let Err(err) = updater::restart_self() {
                        handle.update(move |s, _| {
                            s.update_status = UpdateStatus::Error {
                                message: format!(
                                    "Update installed, but automatic restart failed: {err}"
                                ),
                                retry_install: None,
                            };
                        });
                    }
                }
                Err(message) => {
                    handle.update(move |s, _| {
                        s.update_status = UpdateStatus::Error {
                            message,
                            retry_install: Some(release),
                        };
                    });
                }
            }
        });
    }

    pub fn dismiss_update_banner(&mut self) {
        self.update_status = UpdateStatus::Idle;
    }

    pub fn current_tab(&self) -> &Tab {
        &self.tabs[self.active_tab_index()]
    }

    pub fn current_tab_mut(&mut self) -> &mut Tab {
        let idx = self.active_tab_index();
        &mut self.tabs[idx]
    }

    fn active_tab_index(&self) -> usize {
        self.active_tab.min(self.tabs.len().saturating_sub(1))
    }

    pub fn active_ref(&self) -> Ref {
        let tab = self.current_tab();
        tab.kind.at().or(tab.launch_ref).unwrap_or(Ref {
            book: self.config.book.max(1),
            chapter: self.config.chapter.max(1),
            verse: self.config.verse.max(1),
        })
    }

    pub fn references(&self) -> ReferenceLookup<'_> {
        ReferenceLookup {
            books: &self.books,
            verses: &self.verse_index,
        }
    }

    /// The pane whose passage the user is interacting with: the side pane when
    /// [`AppState::reading_guest`] is set and it shows a chapter, else the tab.
    pub fn reading_pane(&self) -> &Tab {
        let tab = self.current_tab();
        match tab.guest.as_deref() {
            Some(g) if self.reading_guest && g.chapter.is_some() => g,
            _ => tab,
        }
    }

    /// Reference of [`AppState::reading_pane`].
    pub fn reading_ref(&self) -> Ref {
        self.reading_pane().kind.at().unwrap_or_else(|| self.active_ref())
    }

    /// The reference displayed in a pane's pickers, including a mark's staged verse.
    pub fn picker_ref(&self, is_guest: bool) -> Ref {
        match self.pane(is_guest) {
            Some(tab) if matches!(tab.kind, TabKind::Bookmarks | TabKind::Notes) => tab
                .mark_ref
                .unwrap_or_else(|| self.clamp_ref(self.active_ref())),
            pane => pane
                .and_then(|tab| tab.kind.at())
                .unwrap_or_else(|| self.active_ref()),
        }
    }

    /// The launcher and marks lists stage a choice for their action buttons.
    /// Reading panes navigate as soon as a reference is picked.
    pub fn pick_ref(&mut self, is_guest: bool, at: Ref) {
        match self.pane(is_guest).map(|pane| &pane.kind) {
            Some(TabKind::Blank) if !is_guest => {
                let at = self.clamp_ref(at);
                self.current_tab_mut().launch_ref = Some(at);
            }
            Some(TabKind::Bookmarks | TabKind::Notes) => {
                let at = self.clamp_ref(at);
                self.pane_mut(is_guest).unwrap().mark_ref = Some(at);
            }
            _ => {
                self.navigate_pane_with_highlight(is_guest, at, true, false);
                return;
            }
        }
        self.close_overlay();
    }

    /// Open the blank tab's staged (or last-read) reference in this tab.
    pub fn open_launch_ref(&mut self) {
        let at = self.active_ref();
        self.current_tab_mut().launch_ref = None;
        self.navigate_pane_with_highlight(false, at, true, false);
    }

    pub fn persist_config(&mut self) {
        if let TabKind::Passage { at } = self.current_tab().kind {
            self.config.book = at.book;
            self.config.chapter = at.chapter;
            self.config.verse = at.verse;
        }
        if self.persist {
            config::save_state(&self.config);
        }
    }

    /// Open the Go To dialog with an empty, focused input (Ctrl+L and the launcher).
    pub fn open_goto(&mut self) {
        track("goto_opened");
        let mut input = TextEdit::new("");
        input.focused = true;
        self.overlay = Overlay::GotoDialog { input };
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some(msg.into());
    }

    pub fn close_overlay(&mut self) {
        // Dismissing the consent question without answering counts as no.
        if matches!(self.overlay, Overlay::AnalyticsConsent) {
            self.set_analytics(false);
        }
        self.overlay = Overlay::None;
        self.resource_menu = None;
        self.app_menu_library_open = false;
        self.popover_drag = [0.0, 0.0];
        self.popover_size = None;
    }

    pub fn reload_marks_lists(&mut self) {
        if let Some(udb) = &self.user_db {
            self.bookmarks_cache = user_db::list_bookmarks(udb).unwrap_or_default();
            self.notes_cache = user_db::list_notes(udb).unwrap_or_default();
        }
    }

    pub fn invalidate_chapter_caches(&mut self) {
        let user_db = self.user_db.clone();
        // Reel chapters keep their text and only refresh marks, so the reader's place holds.
        let refresh = |tab: &mut Tab| {
            tab.chapter = None;
            for c in &mut tab.reel {
                c.marks = user_db
                    .as_deref()
                    .and_then(|udb| user_db::chapter_marks(udb, c.book, c.chapter).ok())
                    .unwrap_or_default();
            }
        };
        for tab in &mut self.tabs {
            refresh(tab);
            if let Some(g) = &mut tab.guest {
                refresh(g);
            }
        }
    }

    pub fn ensure_active_loaded(&mut self) {
        self.load_tab_at(self.active_tab_index());
    }

    fn load_tab_at(&mut self, idx: usize) {
        let Some(db) = self.db.clone() else { return };
        let user_db = self.user_db.clone();
        let references = ReferenceLookup {
            books: &self.books,
            verses: &self.verse_index,
        };
        let opts = LayoutOpts {
            interlinear: self.config.interlinear,
            paragraphs: self.config.paragraphs,
        };
        let continuous = self.config.continuous;
        let default_module = self
            .dict_modules
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_default();

        if let Some(tab) = self.tabs.get_mut(idx) {
            load_single_tab(
                tab,
                &db,
                user_db.as_deref(),
                references,
                opts,
                continuous,
                &default_module,
            );
            if let Some(guest) = &mut tab.guest {
                load_single_tab(
                    guest,
                    &db,
                    user_db.as_deref(),
                    references,
                    opts,
                    continuous,
                    &default_module,
                );
            }
        }
    }

    pub fn pane(&self, is_guest: bool) -> Option<&Tab> {
        let tab = self.current_tab();
        if is_guest {
            tab.guest.as_deref()
        } else {
            Some(tab)
        }
    }

    pub fn pane_mut(&mut self, is_guest: bool) -> Option<&mut Tab> {
        self.current_tab_mut().pane_mut(is_guest)
    }

    pub fn update_verse_highlights(&mut self, now: f64, tx: &mut Tx) -> bool {
        let tab = self.current_tab_mut();
        let main_changed = tab.update_verse_highlight(now, tx);
        let guest_changed = tab
            .guest
            .as_deref_mut()
            .is_some_and(|guest| guest.update_verse_highlight(now, tx));
        main_changed || guest_changed
    }

    /// Continuous reading: add the chapter after the reel's last one (`forward`) or
    /// before its first, unless the reel already reaches that end of its book.
    /// Returns whether a chapter was added.
    pub fn extend_reel(&mut self, is_guest: bool, forward: bool) -> bool {
        let Some(db) = self.db.clone() else { return false };
        let user_db = self.user_db.clone();
        let references = ReferenceLookup {
            books: &self.books,
            verses: &self.verse_index,
        };
        let opts = LayoutOpts {
            interlinear: self.config.interlinear,
            paragraphs: self.config.paragraphs,
        };
        let idx = self.active_tab_index();
        let Some(tab) = self.tabs[idx].pane_mut(is_guest) else { return false };
        let end = if forward { tab.reel.last() } else { tab.reel.first() };
        let Some(end) = end else { return false };
        let end = Ref {
            book: end.book,
            chapter: end.chapter,
            verse: 1,
        };
        let step = if forward {
            nav::next_chapter(&db, references.books, end)
        } else {
            nav::prev_chapter(&db, references.books, end)
        };
        let Ok(to) = step else { return false };
        // The reel stays within one book.
        if to.book != end.book || to.chapter == end.chapter {
            return false;
        }
        let ch = load_chapter(&db, user_db.as_deref(), references, opts, to.book, to.chapter);
        if forward {
            tab.reel.push(ch);
        } else {
            tab.reel.insert(0, ch);
        }
        true
    }

    /// A reel chapter's section moved to `rect` (window points). When it now spans the
    /// reading line near the top of the viewport, that chapter becomes the pane's
    /// passage. Returns whether anything the view shows changed.
    pub fn reel_section_moved(&mut self, is_guest: bool, book: u8, chapter: u8, rect: [f32; 4]) -> bool {
        let Some(tab) = self.pane_mut(is_guest) else { return false };
        let [top, height] = tab.reel_view;
        if height <= 0.0 {
            return false;
        }
        let line = top + reading_line(height);
        if line < rect[1] || line >= rect[1] + rect[3] {
            return false;
        }
        tab.reel_spot = Some(ReelSpot { book, chapter, dy: rect[1] - top });
        self.enter_reel_chapter(is_guest, book, chapter)
    }

    /// Make a reel chapter the pane's passage without restarting the reel: the
    /// reference pickers, tab title, history entry, and following panes move with it.
    /// Returns false when it already was.
    pub fn enter_reel_chapter(&mut self, is_guest: bool, book: u8, chapter: u8) -> bool {
        let Some(tab) = self.pane_mut(is_guest) else { return false };
        let TabKind::Passage { at } = &mut tab.kind else { return false };
        if (at.book, at.chapter) == (book, chapter) {
            return false;
        }
        let Some(pos) = tab.reel.iter().position(|c| (c.book, c.chapter) == (book, chapter)) else {
            return false;
        };
        let new_at = Ref { book, chapter, verse: 1 };
        *at = new_at;
        tab.history.retarget(TabKind::Passage { at: new_at });
        tab.chapter = Some(tab.reel[pos].clone());
        tab.highlight_ranges.clear();
        let at_end = pos + 1 == tab.reel.len();
        // Popovers point into the chapter they opened from.
        if matches!(
            self.overlay,
            Overlay::WordLookup(_)
                | Overlay::TskPopover(_)
                | Overlay::TranslatorNote { .. }
                | Overlay::VerseMenu { .. }
                | Overlay::RefNumberPicker { .. }
        ) {
            self.close_overlay();
        }
        if at_end {
            self.extend_reel(is_guest, true);
        }
        if !is_guest {
            self.sync_followers(new_at);
            self.ensure_active_loaded();
        }
        // Either side of a Search split re-marks the chapter now in view.
        self.sync_search_highlights();
        self.persist_config();
        true
    }

    pub fn toggle_continuous(&mut self) {
        track_setting("continuous");
        self.config.continuous = !self.config.continuous;
        self.ensure_active_loaded();
        self.persist_config();
    }

    /// Point following side panes (Henry, Treasury, Word Study) at the passage's chapter.
    fn sync_followers(&mut self, at: Ref) {
        if let Some(guest) = &mut self.current_tab_mut().guest {
            match &mut guest.kind {
                TabKind::Mhc { at: g_at, follow } if *follow => *g_at = at,
                TabKind::Tsk { at: g_at, follow } if *follow => *g_at = at,
                TabKind::WordStudy { range, follow } if *follow => {
                    *range = VerseRange::chapter(at.book, at.chapter);
                }
                _ => {}
            }
        }
    }

    pub fn navigate_to(&mut self, at: Ref, push_history: bool) {
        self.navigate_pane(false, at, push_history);
    }

    pub fn navigate_pane(&mut self, is_guest: bool, at: Ref, push_history: bool) {
        self.navigate_pane_with_highlight(is_guest, at, push_history, true);
    }

    fn navigate_pane_with_highlight(
        &mut self,
        is_guest: bool,
        at: Ref,
        push_history: bool,
        highlight: bool,
    ) {
        let at = self.clamp_ref(at);
        if is_guest {
            if let Some(guest) = self.current_tab_mut().guest.as_deref_mut() {
                match &mut guest.kind {
                    TabKind::Passage { at: cur } => {
                        *cur = at;
                        if push_history {
                            guest.history.navigate(TabKind::Passage { at });
                        }
                        guest.highlight_ranges.clear();
                        guest.reel.clear();
                    }
                    TabKind::Mhc { at: cur, .. }
                    | TabKind::Tsk { at: cur, .. }
                    | TabKind::Structure { at: cur } => {
                        *cur = at;
                    }
                    _ => {
                        guest.kind = TabKind::Passage { at };
                        if push_history {
                            guest.history.navigate(TabKind::Passage { at });
                        }
                    }
                }
                if matches!(guest.kind, TabKind::Passage { .. }) {
                    guest.queue_verse_jump(at, highlight);
                }
            }
            self.overlay = Overlay::None;
            self.ensure_active_loaded();
            self.sync_search_highlights();
            self.persist_config();
            return;
        }
        let tab = self.current_tab_mut();
        match &mut tab.kind {
            TabKind::Passage { at: cur } => {
                *cur = at;
                if push_history {
                    tab.history.navigate(TabKind::Passage { at });
                }
                tab.highlight_ranges.clear();
                // A jump starts the continuous reel over at the new chapter.
                tab.reel.clear();
            }
            TabKind::Blank => {
                tab.kind = TabKind::Passage { at };
                tab.history.restart(TabKind::Passage { at });
            }
            TabKind::Mhc { at: cur, .. }
            | TabKind::Tsk { at: cur, .. }
            | TabKind::Structure { at: cur } => {
                *cur = at;
            }
            _ => {
                tab.kind = TabKind::Passage { at };
                if push_history {
                    tab.history.navigate(TabKind::Passage { at });
                }
            }
        }
        if matches!(tab.kind, TabKind::Passage { .. }) {
            tab.queue_verse_jump(at, highlight);
        }
        self.sync_followers(at);
        self.overlay = Overlay::None;
        self.ensure_active_loaded();
        self.sync_search_highlights();
        self.persist_config();
    }

    pub fn clamp_ref(&self, mut at: Ref) -> Ref {
        let Some(db) = &self.db else { return at };
        if at.book < 1 || at.book > 66 {
            at.book = 1;
        }
        let max_ch = db::max_chapter(db, at.book).unwrap_or(1).max(1);
        at.chapter = at.chapter.clamp(1, max_ch);
        let max_v = db::max_verse(db, at.book, at.chapter).unwrap_or(1).max(1);
        at.verse = at.verse.clamp(1, max_v);
        at
    }

    pub fn step_chapter(&mut self, forward: bool) {
        self.step_chapter_pane(false, forward);
    }

    pub fn step_chapter_pane(&mut self, is_guest: bool, forward: bool) {
        let Some(db) = self.db.clone() else { return };
        let at = if is_guest {
            match self.current_tab().guest.as_deref().map(|g| &g.kind) {
                Some(TabKind::Passage { at }) => *at,
                _ => self.active_ref(),
            }
        } else {
            self.active_ref()
        };
        let next = if forward {
            nav::next_chapter(&db, &self.books, at).ok()
        } else {
            nav::prev_chapter(&db, &self.books, at).ok()
        };
        if let Some(target) = next {
            self.navigate_pane_with_highlight(is_guest, target, true, false);
        }
    }

    pub fn history_back(&mut self) {
        self.history_back_pane(false);
    }

    pub fn history_back_pane(&mut self, is_guest: bool) {
        let target = if is_guest {
            self.current_tab_mut()
                .guest
                .as_deref_mut()
                .and_then(|g| g.history.back())
        } else {
            self.current_tab_mut().history.back()
        };
        if let Some(kind) = target {
            self.restore_history_kind(is_guest, kind);
        }
    }

    pub fn history_forward(&mut self) {
        self.history_forward_pane(false);
    }

    pub fn history_forward_pane(&mut self, is_guest: bool) {
        let target = if is_guest {
            self.current_tab_mut()
                .guest
                .as_deref_mut()
                .and_then(|g| g.history.forward())
        } else {
            self.current_tab_mut().history.forward()
        };
        if let Some(kind) = target {
            self.restore_history_kind(is_guest, kind);
        }
    }

    fn restore_history_kind(&mut self, is_guest: bool, kind: TabKind) {
        if let TabKind::Passage { at } = kind {
            self.navigate_pane_with_highlight(is_guest, at, false, false);
            return;
        }
        if is_guest {
            if let Some(guest) = self.current_tab_mut().guest.as_deref_mut() {
                guest.kind = kind;
                guest.highlight_ranges.clear();
            }
        } else {
            let tab = self.current_tab_mut();
            tab.kind = kind;
            tab.highlight_ranges.clear();
        }
        self.overlay = Overlay::None;
        self.ensure_active_loaded();
        self.sync_search_highlights();
        self.persist_config();
    }

    pub fn new_tab(&mut self, kind: TabKind) {
        self.tab_drag = None;
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        track_view(&kind, "tab");
        let mut tab = Tab::new(id, kind);
        if let Some(m) = self.dict_modules.first() {
            tab.library.module = m.id.clone();
        }
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.overlay = Overlay::None;
        self.ensure_active_loaded();
    }

    pub fn open_in_current_or_new_tab(&mut self, kind: TabKind) {
        self.tab_drag = None;
        if self.current_tab().kind.is_blank() {
            let id = self.current_tab().id;
            track_view(&kind, "tab");
            let mut tab = Tab::new(id, kind);
            if let Some(m) = self.dict_modules.first() {
                tab.library.module = m.id.clone();
            }
            let idx = self.active_tab;
            self.tabs[idx] = tab;
            self.overlay = Overlay::None;
            self.ensure_active_loaded();
        } else {
            self.new_tab(kind);
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        self.tab_drag = None;
        if self.tabs.len() <= 1 {
            // Reset last tab to Blank launcher
            let id = self.tabs[0].id;
            self.tabs[0] = Tab::new(id, TabKind::Blank);
            self.active_tab = 0;
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        self.overlay = Overlay::None;
        self.ensure_active_loaded();
    }

    pub fn close_tab_by_id(&mut self, id: u64) {
        if let Some(idx) = self.tabs.iter().position(|t| t.id == id) {
            self.close_tab(idx);
        }
    }

    pub fn switch_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.active_tab = idx;
            self.overlay = Overlay::None;
            self.ensure_active_loaded();
        }
    }

    pub fn switch_tab_by_id(&mut self, id: u64) {
        if let Some(idx) = self.tabs.iter().position(|t| t.id == id) {
            self.switch_tab(idx);
        }
    }

    /// Move the tab at `from` to `to`, preserving which tab is active.
    pub fn reorder_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let active_id = self.tabs.get(self.active_tab).map(|t| t.id);
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        if let Some(id) = active_id {
            if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
                self.active_tab = pos;
            }
        }
    }

    /// Start a pointer press on tab `idx`, selecting it right away so a drag
    /// carries the active tab. Returns whether visible state changed.
    pub fn begin_tab_drag(&mut self, idx: usize, mut rects: Vec<[f32; 2]>, fallback_w: f32) -> bool {
        if idx >= self.tabs.len() {
            return false;
        }
        let needs_rebuild = self.active_tab != idx || !matches!(self.overlay, Overlay::None);
        if needs_rebuild {
            self.switch_tab(idx);
        }
        if self.tabs.len() <= 1 {
            self.tab_drag = None;
            return needs_rebuild;
        }
        if rects.len() != self.tabs.len() || rects.iter().any(|r| r[1] <= 0.0) {
            let w = fallback_w.max(40.0);
            rects = (0..self.tabs.len())
                .map(|i| [i as f32 * (w + TAB_BAR_GAP), w])
                .collect();
        }
        self.tab_drag = Some(TabDrag::new(idx, rects));
        needs_rebuild
    }

    /// Update an in-flight tab drag with horizontal travel `dx`. Returns whether
    /// any rendered tab offset changed.
    pub fn update_tab_drag(&mut self, dx: f32) -> bool {
        let Some(td) = &mut self.tab_drag else {
            return false;
        };
        td.update(dx)
    }

    /// Complete or cancel an in-flight tab drag. Returns whether an active drag
    /// ended (so the view should animate tabs settling into place).
    pub fn finish_tab_drag(&mut self, cancelled: bool) -> bool {
        let Some(td) = self.tab_drag.take() else {
            return false;
        };
        if !td.active {
            return false;
        }
        if !cancelled && td.from != td.to {
            self.reorder_tab(td.from, td.to);
        }
        true
    }

    /// Too narrow for two panes side by side; "beside" opens a tab instead.
    pub fn is_narrow(&self) -> bool {
        self.window_width.get() < NARROW_WINDOW_PX
    }

    /// The view [`AppState::open_beside`] just opened: the side pane, or the
    /// new tab in a narrow window.
    fn opened_beside_mut(&mut self) -> &mut Tab {
        let tab = self.current_tab_mut();
        if tab.guest.is_some() {
            tab.guest.as_deref_mut().unwrap()
        } else {
            tab
        }
    }

    /// Open a study view (or passage) in the side-by-side right pane of the current
    /// tab, or in a new tab when the window is too narrow to split.
    pub fn open_beside(&mut self, kind: TabKind) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        track_view(&kind, "beside");
        let mut guest = Tab::new(id, kind);
        if !matches!(guest.kind, TabKind::Library { ref module, .. } if !module.is_empty()) {
            if let Some(m) = self.dict_modules.first() {
                guest.library.module = m.id.clone();
            }
        }
        guest.search.mode = match self.config.search_mode {
            1 => MatchMode::AllWords,
            2 => MatchMode::AnyWord,
            3 => MatchMode::ExactWord,
            _ => MatchMode::Phrase,
        };
        guest.search.match_case = self.config.search_match_case;
        if self.is_narrow() {
            self.tabs.push(guest);
            self.active_tab = self.tabs.len() - 1;
        } else {
            self.current_tab_mut().guest = Some(Box::new(guest));
        }
        self.overlay = Overlay::None;
        self.ensure_active_loaded();
        self.sync_search_highlights();
    }

    pub fn close_guest(&mut self) {
        self.current_tab_mut().guest = None;
        self.current_tab_mut().highlight_ranges.clear();
    }

    /// Promote the side-by-side right pane to its own top-level tab.
    pub fn move_guest_to_tab(&mut self) {
        let Some(guest) = self.current_tab_mut().guest.take() else {
            return;
        };
        track("move_to_tab");
        self.current_tab_mut().highlight_ranges.clear();
        self.tabs.push(*guest);
        self.active_tab = self.tabs.len() - 1;
        self.ensure_active_loaded();
    }

    pub fn open_search_with_query(&mut self, query: &str, beside: bool) {
        if beside
            && !self.is_narrow()
            && !self.current_tab().kind.is_blank()
            && !self.current_tab().kind.is_search()
        {
            let already_search = matches!(
                self.current_tab().guest.as_deref().map(|g| &g.kind),
                Some(TabKind::Search)
            );
            if already_search && query.is_empty() {
                if let Some(g) = self.current_tab_mut().guest.as_deref_mut() {
                    g.search.query.focused = true;
                }
                return;
            }
            self.open_beside(TabKind::Search);
            if let Some(g) = &mut self.current_tab_mut().guest {
                g.search.query = TextEdit::new(query);
                g.search.query.focused = true;
            }
            self.run_search(true);
        } else {
            if !self.current_tab().kind.is_search() {
                self.open_in_current_or_new_tab(TabKind::Search);
            }
            if !query.is_empty() || self.current_tab().search.query.text.is_empty() {
                self.current_tab_mut().search.query = TextEdit::new(query);
                self.run_search(false);
            }
            self.current_tab_mut().search.query.focused = true;
        }
    }

    /// The query was edited at window clock `now`: run it once typing pauses for
    /// [`SEARCH_DEBOUNCE`]. Clearing the box clears results right away.
    pub fn schedule_search(&mut self, for_guest: bool, now: f64) {
        let Some(tab) = self.pane_mut(for_guest) else { return };
        tab.search.book_chip = None;
        if tab.search.query.text.trim().is_empty() {
            tab.search.due = None;
            self.run_search(for_guest);
        } else {
            tab.search.due = Some(now + SEARCH_DEBOUNCE.as_secs_f64());
        }
    }

    /// Run any debounced search whose pause has elapsed by `now`. Returns whether a
    /// search ran, and the seconds until the next pending one is due.
    pub fn run_due_searches(&mut self, now: f64) -> (bool, Option<f64>) {
        let mut ran = false;
        let mut next: Option<f64> = None;
        for for_guest in [false, true] {
            let Some(due) = self.pane_mut(for_guest).and_then(|t| t.search.due) else {
                continue;
            };
            if due <= now {
                self.run_search(for_guest);
                ran = true;
            } else {
                let wait = due - now;
                next = Some(next.map_or(wait, |n| n.min(wait)));
            }
        }
        (ran, next)
    }

    pub fn run_search(&mut self, for_guest: bool) {
        if let Some(tab) = self.pane_mut(for_guest) {
            tab.search.due = None;
        }
        let Some(db) = self.db.clone() else { return };
        let user_db = self.user_db.clone();
        let references = ReferenceLookup {
            books: &self.books,
            verses: &self.verse_index,
        };
        let cur_ref = self.active_ref();

        let idx = self.active_tab_index();
        let Some(tab) = self.tabs[idx].pane_mut(for_guest) else { return };

        let raw = tab.search.query.text.trim().to_string();
        tab.search.goto_ref = nav::parse_ref(&raw, references, cur_ref);
        tab.search.hits.clear();
        tab.search.cursor = None;
        tab.search.highlight = HighlightQuery::default();
        tab.search.strongs_hits.clear();
        tab.search.strongs_code = None;
        tab.search.strongs_total = 0;
        tab.search.by_book.clear();
        tab.search.total = 0;
        tab.search.selected = 0;

        if raw.is_empty() {
            self.sync_search_highlights();
            return;
        }
        track_with(
            "search",
            vec![
                ("scope", tab.search.scope.label().into()),
                ("mode", tab.search.mode.label().into()),
            ],
        );

        // Check for book-scoped query like "John/light"
        let (query_text, forced_book) = scoped_search_query(&raw, references.books, cur_ref.book);

        // Check for Strong's code query like "H430" or "G2316" in KJV scope
        if tab.search.scope == SearchScope::Kjv {
            if let Some((num, lang)) = db::parse_strongs_code(query_text) {
                let code = format!("{lang}{num}");
                track("strongs_search");
                let window = strongs_window(forced_book, tab.search.book_chip, None);
                if let Ok((occs, listed, by_book)) = db::strongs_page(&db, &code, window) {
                    tab.search.total = by_book.iter().map(|b| b.count).sum();
                    tab.search.strongs_total = listed as usize;
                    tab.search.strongs_hits = occs;
                    tab.search.by_book = by_book;
                }
                tab.search.strongs_code = Some(code);
                self.sync_search_highlights();
                return;
            }
        }

        // Notes scope uses user_db
        if tab.search.scope == SearchScope::Notes {
            if let Some(udb) = &user_db {
                if let Some(compiled) =
                    db::compile_query_with_case(query_text, tab.search.mode, tab.search.match_case)
                {
                    let page = user_db::search_notes(
                        udb,
                        &compiled,
                        1,
                        66,
                        forced_book.or(tab.search.book_chip),
                        None,
                        0,
                        200,
                    )
                    .ok();
                    if let Some(page) = page {
                        tab.search.total = page.total;
                        tab.search.by_book = page
                            .by_book
                            .into_iter()
                            .map(|(book, count)| BookCount { book, count })
                            .collect();
                        tab.search.hits = page
                            .hits
                            .into_iter()
                            .map(|n| LibraryHit {
                                kind: db::LibraryKind::Note,
                                module: "Notes".into(),
                                title: nav::format_ref(
                                    references.books,
                                    Ref {
                                        book: n.book,
                                        chapter: n.chapter,
                                        verse: n.verse,
                                    },
                                ),
                                book: Some(n.book),
                                chapter: Some(n.chapter),
                                verse: Some(n.verse),
                                headword: None,
                                snippet: n.text,
                            })
                            .collect();
                    }
                }
            }
            return;
        }

        let Some(compiled) =
            db::compile_query_with_case(query_text, tab.search.mode, tab.search.match_case)
        else {
            return;
        };
        tab.search.highlight =
            HighlightQuery::new(query_text, tab.search.mode, tab.search.match_case);
        let mut filter = VerseFilter::default();
        if let Some(b) = forced_book {
            filter.book = Some(b);
        }
        let chip = forced_book.or(tab.search.book_chip);
        if let Ok(page) = db::search_filtered(
            &db,
            &compiled,
            tab.search.scope,
            filter,
            chip,
            None,
            80,
        ) {
            tab.search.hits = page.hits;
            tab.search.total = page.total;
            tab.search.by_book = page.by_book;
            tab.search.cursor = Some(page.next);
        }
        self.sync_search_highlights();
    }

    pub fn load_more_search(&mut self, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let current_book = self.active_ref().book;
        let idx = self.active_tab_index();
        let Some(tab) = self.tabs[idx].pane_mut(for_guest) else { return };
        let (query_text, forced_book) =
            scoped_search_query(tab.search.query.text.trim(), &self.books, current_book);
        if let Some(code) = tab.search.strongs_code.clone() {
            let Some(last) = tab.search.strongs_hits.last() else {
                return;
            };
            let after = Some((last.book, last.chapter, last.verse));
            let window = strongs_window(forced_book, tab.search.book_chip, after);
            if let Ok((occs, _, _)) = db::strongs_page(&db, &code, window) {
                tab.search.strongs_hits.extend(occs);
            }
            return;
        }
        let Some(cursor) = tab.search.cursor else {
            return;
        };
        let Some(compiled) =
            db::compile_query_with_case(query_text, tab.search.mode, tab.search.match_case)
        else {
            return;
        };
        let mut filter = VerseFilter::default();
        if let Some(b) = forced_book {
            filter.book = Some(b);
        }
        let chip = forced_book.or(tab.search.book_chip);
        if let Ok(page) = db::search_filtered(
            &db,
            &compiled,
            tab.search.scope,
            filter,
            chip,
            Some(cursor),
            80,
        ) {
            tab.search.hits.extend(page.hits);
            tab.search.cursor = Some(page.next);
        }
    }

    /// Highlight a split view's KJV Search matches (Strong's code or query tokens)
    /// in the passage beside it: the host passage of a side Search pane, or the
    /// side passage of a Search tab.
    pub fn sync_search_highlights(&mut self) {
        let tab = self.current_tab();
        let Some(guest) = tab.guest.as_deref() else { return };
        let (search, passage_is_guest) = match (&tab.kind, &guest.kind) {
            (_, TabKind::Search) => (guest, false),
            (TabKind::Search, TabKind::Passage { .. }) => (tab, true),
            _ => return,
        };
        if search.search.scope != SearchScope::Kjv {
            return;
        }
        let strongs_code = search.search.strongs_code.clone();
        let highlight = search.search.highlight.clone();
        let Some(pane) = self.pane_mut(passage_is_guest) else { return };
        if let Some(code) = strongs_code {
            let Some(ch) = &pane.chapter else { return };
            let ranges = ch
                .layout
                .words
                .iter()
                .filter(|w| w.codes.iter().any(|c| c.eq_ignore_ascii_case(&code)))
                .map(|w| (w.span.start, w.span.end))
                .collect();
            pane.highlight_ranges = ranges;
        } else {
            highlight_query_in_tab(pane, &highlight);
        }
    }

    /// Highlight search matches inside the current passage tab's chapter layout
    /// (char ranges, as the layout's spans use).
    pub fn highlight_query_in_passage(&mut self, highlight: &HighlightQuery) {
        highlight_query_in_tab(self.current_tab_mut(), highlight);
    }

    pub fn delete_note(&mut self, at: Ref) {
        let Some(udb) = &self.user_db else { return };
        let _ = user_db::delete_note(udb, at);
        self.reload_marks_lists();
        self.invalidate_chapter_caches();
        self.ensure_active_loaded();
        self.set_toast(format!("Deleted note for {}", nav::format_ref(&self.books, at)));
    }

    pub fn toggle_word_study_sort(&mut self, col: WordSortCol, for_guest: bool) {
        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        if tab.word_study.sort_col == col {
            tab.word_study.sort_desc = !tab.word_study.sort_desc;
        } else {
            tab.word_study.sort_col = col;
            tab.word_study.sort_desc = !matches!(col, WordSortCol::Word | WordSortCol::Strongs);
        }
    }

    pub fn select_word_study_row(&mut self, key: &str, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let (range, opts, row_opt) = {
            let tab = if for_guest {
                match self.current_tab().guest.as_deref() {
                    Some(g) => g,
                    None => return,
                }
            } else {
                self.current_tab()
            };
            let range = match tab.kind {
                TabKind::WordStudy { range, .. } => range,
                _ => return,
            };
            let row = tab
                .word_study
                .stats
                .rows
                .iter()
                .find(|r| r.key == key)
                .cloned();
            (range, tab.word_study.opts, row)
        };
        let Some(row) = row_opt else { return };

        let forms_vec: Vec<String> =
            db::row_forms(&db, &row.key, opts).unwrap_or_else(|_| vec![row.key.clone()]);
        let target = match opts.group {
            WordGroup::Strongs => WordTarget::Code(&row.key),
            WordGroup::Form | WordGroup::Family => WordTarget::Forms(&forms_vec),
        };
        let chapters = db::word_distribution(&db, range.words(), target, opts).unwrap_or_default();
        let mut codes = Vec::new();
        for (c, cnt) in row.codes.iter().take(8) {
            let gloss = if c.is_empty() || c == db::SUPPLIED {
                String::new()
            } else {
                db::lookup_strongs(&db, c)
                    .ok()
                    .flatten()
                    .map(|d| d.lemma)
                    .unwrap_or_default()
            };
            codes.push((c.clone(), gloss, *cnt));
        }
        let renderings = if opts.group == WordGroup::Strongs {
            db::code_renderings(&db, range.words(), &row.key, opts.match_case).unwrap_or_default()
        } else {
            Vec::new()
        };

        // Highlight matching forms in the passage beside it
        if for_guest {
            let hl_tokens: Vec<String> = if opts.group == WordGroup::Strongs {
                renderings.iter().map(|(w, _)| w.clone()).collect()
            } else {
                forms_vec.clone()
            };
            let hl_forms =
                db::highlight_forms(&db, &hl_tokens, opts.match_case).unwrap_or_else(|_| {
                    hl_tokens
                        .iter()
                        .map(|f| (f.clone(), db::FormAt::Anywhere))
                        .collect()
                });
            self.highlight_query_in_passage(&HighlightQuery::word_forms(&hl_forms));
        }

        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        tab.word_study.selected_key = Some(key.to_string());
        tab.word_study.detail = Some(WordDetail {
            row,
            chapters,
            codes,
            renderings,
        });
    }

    pub fn apply_ws_pick(&mut self, target: WsPickTarget, value: u8, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let cur_range = {
            let tab = if for_guest {
                s_guest_or_none(self)
            } else {
                Some(self.current_tab())
            };
            match tab.map(|t| &t.kind) {
                Some(TabKind::WordStudy { range, .. }) => *range,
                _ => return,
            }
        };
        let mut from = cur_range.from;
        let mut to = cur_range.to;
        match target {
            WsPickTarget::FromBook => {
                from = Ref {
                    book: value,
                    chapter: 1,
                    verse: 1,
                };
            }
            WsPickTarget::FromChapter => {
                from.chapter = value;
                from.verse = 1;
            }
            WsPickTarget::FromVerse => {
                from.verse = value;
            }
            WsPickTarget::ToBook => {
                let max_ch = db::max_chapter(&db, value).unwrap_or(1);
                to = Ref {
                    book: value,
                    chapter: max_ch,
                    verse: nav::END,
                };
            }
            WsPickTarget::ToChapter => {
                to.chapter = value;
                to.verse = nav::END;
            }
            WsPickTarget::ToVerse => {
                let max_v = db::max_verse(&db, to.book, to.chapter).unwrap_or(1);
                to.verse = if value >= max_v { nav::END } else { value };
            }
        }
        let key = |r: Ref| (r.book, r.chapter, r.verse);
        if key(from) > key(to) {
            if matches!(
                target,
                WsPickTarget::FromBook | WsPickTarget::FromChapter | WsPickTarget::FromVerse
            ) {
                to = Ref {
                    verse: nav::END,
                    ..from
                };
            } else {
                from = Ref { verse: 1, ..to };
            }
        }
        self.set_word_study_range(VerseRange { from, to }, for_guest);
        self.close_overlay();
    }

    pub fn open_strongs_beside(&mut self, code: &str) {
        self.open_beside(TabKind::Library {
            module: db::STRONGS_MODULE.to_string(),
            headword: Some(code.to_string()),
        });
    }

    pub fn open_strongs_in_library(&mut self, code: &str, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let hit = query_library_hits(&db, db::STRONGS_MODULE, code)
            .into_iter()
            .find(|h| h.headword.eq_ignore_ascii_case(code))
            .or_else(|| query_library_hits(&db, db::STRONGS_MODULE, code).into_iter().next());
        let Some(h) = hit else { return };
        self.open_library_entry(db::STRONGS_MODULE, h.i, for_guest);
    }

    pub fn lookup_strongs_in_popover(&mut self, code: &str) {
        let Some(db) = self.db.clone() else { return };
        let Ok(Some(def)) = db::lookup_strongs(&db, code) else {
            return;
        };
        let count = self.strongs_count(code);
        let defs = vec![def];
        let lexicons = db::lookup_lexicons_for_defs(&db, &defs).unwrap_or_default();

        let mut sources = vec![WordSourceTab {
            id: "strongs".into(),
            label: "Strong's".into(),
            kind: WordSourceKind::Strongs {
                defs,
                counts: vec![count],
            },
        }];
        let mut lex_by_mod: Vec<(String, Vec<DictEntry>)> = Vec::new();
        for entry in lexicons {
            if let Some((_, list)) = lex_by_mod.iter_mut().find(|(m, _)| *m == entry.module) {
                list.push(entry);
            } else {
                lex_by_mod.push((entry.module.clone(), vec![entry]));
            }
        }
        for (module, entries) in lex_by_mod {
            let label = match module.as_str() {
                "BDB" => "BDB Hebrew".into(),
                "THAYER" => "Thayer Greek".into(),
                other => other.to_string(),
            };
            sources.push(WordSourceTab {
                id: module,
                label,
                kind: WordSourceKind::Lexicon { entries },
            });
        }
        if let Overlay::WordLookup(wl) = &mut self.overlay {
            wl.word = code.to_string();
            wl.sources = sources;
            wl.active_source = 0;
        }
    }

    pub fn open_word_lookup(&mut self, word_idx: usize, rect: Option<[f32; 4]>) {
        track("word_lookup");
        let Some(db) = self.db.clone() else { return };
        let (word_text, codes) = {
            let Some(ch) = &self.reading_pane().chapter else {
                return;
            };
            let Some(w) = ch.layout.words.get(word_idx) else {
                return;
            };
            let surface = layout::word_surface(&ch.layout.text, w.span);
            (surface, w.codes.clone())
        };

        let mut defs = Vec::new();
        let mut counts = Vec::new();
        for code in &codes {
            if let Ok(Some(def)) = db::lookup_strongs(&db, code) {
                let count = self.strongs_count(code);
                defs.push(def);
                counts.push(count);
            }
        }

        let mut dict: ClickedDict = db::lookup_clicked_word(&db, &word_text).unwrap_or(ClickedDict {
            lexicons: Vec::new(),
            bible: Vec::new(),
            topics: Vec::new(),
            english: None,
        });
        if !defs.is_empty() {
            if let Ok(lex) = db::lookup_lexicons_for_defs(&db, &defs) {
                dict.lexicons = lex;
            }
        }

        let mut sources = Vec::new();
        if !defs.is_empty() {
            sources.push(WordSourceTab {
                id: "strongs".into(),
                label: "Strong's".into(),
                kind: WordSourceKind::Strongs { defs, counts },
            });
        }
        // Group lexicons by module
        let mut lex_by_mod: Vec<(String, Vec<DictEntry>)> = Vec::new();
        for entry in dict.lexicons {
            if let Some((_, list)) = lex_by_mod.iter_mut().find(|(m, _)| *m == entry.module) {
                list.push(entry);
            } else {
                lex_by_mod.push((entry.module.clone(), vec![entry]));
            }
        }
        for (module, entries) in lex_by_mod {
            let label = match module.as_str() {
                "BDB" => "BDB Hebrew".into(),
                "THAYER" => "Thayer Greek".into(),
                other => other.to_string(),
            };
            sources.push(WordSourceTab {
                id: module,
                label,
                kind: WordSourceKind::Lexicon { entries },
            });
        }
        let mut dict_by_mod: Vec<(String, String, Vec<DictEntry>)> = Vec::new();
        let mut push_dict = |entry: DictEntry| {
            if let Some((_, _, list)) = dict_by_mod.iter_mut().find(|(m, _, _)| *m == entry.module) {
                if !list.iter().any(|e| e.headword == entry.headword) {
                    list.push(entry);
                }
            } else {
                dict_by_mod.push((entry.module.clone(), entry.title.clone(), vec![entry]));
            }
        };
        for entry in dict.bible {
            push_dict(entry);
        }
        for entry in dict.topics {
            push_dict(entry);
        }
        if let Some(entry) = dict.english {
            push_dict(entry);
        }

        let sub_words = db::clicked_word_sub_words(&word_text);
        if sub_words.len() > 1 {
            for sub in &sub_words {
                if let Ok(sub_dict) = db::lookup_clicked_word(&db, sub) {
                    for entry in sub_dict.bible {
                        push_dict(entry);
                    }
                    for entry in sub_dict.topics {
                        push_dict(entry);
                    }
                    if let Some(entry) = sub_dict.english {
                        push_dict(entry);
                    }
                }
            }
        }

        for (module, title, entries) in dict_by_mod {
            sources.push(WordSourceTab {
                id: module,
                label: title,
                kind: WordSourceKind::Dict { entries, active: 0 },
            });
        }

        if sources.is_empty() {
            self.set_toast(format!("No dictionary entries found for \"{word_text}\""));
            return;
        }

        self.overlay = Overlay::WordLookup(WordLookupState {
            word: word_text,
            word_idx,
            sources,
            active_source: 0,
            rect,
        });
    }

    pub fn open_tsk_popover(&mut self, tsk_idx: usize, rect: Option<[f32; 4]>) {
        track("cross_reference");
        let Some(db) = self.db.clone() else { return };
        let (verse, letter, heading, dests) = {
            let Some(ch) = &self.reading_pane().chapter else {
                return;
            };
            let Some(t) = ch.layout.tsk.get(tsk_idx) else {
                return;
            };
            (t.verse, t.letter.clone(), t.heading.clone(), t.dests.clone())
        };
        let preview_ref = dests.first().copied();
        let preview_text = preview_ref
            .and_then(|r| db::get_verse(&db, r.book, r.chapter, r.verse).ok())
            .map(|v| layout::strip_supplied(&layout::split_notes(&v.text).0).0)
            .unwrap_or_default();
        self.overlay = Overlay::TskPopover(TskPopoverState {
            verse,
            letter,
            heading,
            dests,
            selected: 0,
            preview_ref,
            preview_text,
            rect,
        });
    }

    pub fn select_tsk_dest(&mut self, idx: usize) {
        let Some(db) = self.db.clone() else { return };
        if let Overlay::TskPopover(tsk) = &mut self.overlay {
            if let Some(&r) = tsk.dests.get(idx) {
                tsk.selected = idx;
                tsk.preview_ref = Some(r);
                tsk.preview_text = db::get_verse(&db, r.book, r.chapter, r.verse)
                    .ok()
                    .map(|v| layout::strip_supplied(&layout::split_notes(&v.text).0).0)
                    .unwrap_or_default();
            }
        }
    }

    pub fn open_verse_menu(
        &mut self,
        verse: u8,
        pos: [f32; 2],
        highlight_spans: Vec<(u8, i32, i32)>,
    ) {
        let at = Ref {
            verse,
            ..self.reading_ref()
        };
        let (has_mhc, has_tsk) = self
            .reading_pane()
            .chapter
            .as_ref()
            .map(|c| (c.mhc_verses.contains(&verse), c.tsk_verses.contains(&verse)))
            .unwrap_or((false, false));
        let (bookmarked, has_note, highlight, selection_highlighted) = self
            .user_db
            .as_ref()
            .map(|udb| {
                (
                    user_db::is_bookmarked(udb, at).unwrap_or(false),
                    user_db::get_note(udb, at).ok().flatten().is_some(),
                    user_db::get_highlight(udb, at).ok().flatten(),
                    user_db::spans_overlap_highlight(udb, at.book, at.chapter, &highlight_spans)
                        .unwrap_or(false),
                )
            })
            .unwrap_or((false, false, None, false));
        self.overlay = Overlay::VerseMenu {
            at,
            has_mhc,
            has_tsk,
            bookmarked,
            has_note,
            highlight,
            highlight_spans,
            selection_highlighted,
            pos,
        };
    }

    pub fn toggle_bookmark(&mut self, at: Ref) {
        let Some(udb) = &self.user_db else { return };
        if let Ok(added) = user_db::toggle_bookmark(udb, at) {
            self.bookmark_changed(at, added);
        }
    }

    pub fn add_bookmark(&mut self, at: Ref) {
        let Some(udb) = &self.user_db else { return };
        match user_db::add_bookmark(udb, at) {
            Ok(true) => self.bookmark_changed(at, true),
            Ok(false) => self.reload_marks_lists(),
            Err(_) => self.set_toast("Could not add bookmark"),
        }
    }

    fn bookmark_changed(&mut self, at: Ref, added: bool) {
        if added {
            track("bookmark_added");
        }
        let label = nav::format_ref(&self.books, at);
        self.reload_marks_lists();
        self.invalidate_chapter_caches();
        self.ensure_active_loaded();
        self.set_toast(if added {
            format!("Bookmarked {label}")
        } else {
            format!("Removed bookmark {label}")
        });
    }

    pub fn set_highlight(&mut self, at: Ref, color: Option<&str>) {
        let Some(udb) = &self.user_db else { return };
        let _ = user_db::set_highlight(udb, at, color);
        if color.is_some() {
            track_with("highlight", vec![("target", "verse".into())]);
        }
        self.invalidate_chapter_caches();
        self.ensure_active_loaded();
        let label = nav::format_ref(&self.books, at);
        self.set_toast(match color {
            Some(c) => format!("Highlighted {label} ({c})"),
            None => format!("Cleared highlight on {label}"),
        });
    }

    pub fn set_highlight_spans(
        &mut self,
        book: u8,
        chapter: u8,
        spans: &[(u8, i32, i32)],
        color: Option<&str>,
    ) {
        let Some(udb) = &self.user_db else { return };
        let _ = user_db::apply_highlights(udb, book, chapter, spans, color);
        if color.is_some() {
            track_with("highlight", vec![("target", "words".into())]);
        }
        self.invalidate_chapter_caches();
        self.ensure_active_loaded();
        let label = nav::format_chapter(&self.books, book, chapter);
        self.set_toast(match color {
            Some(c) => format!("Highlighted selection in {label} ({c})"),
            None => format!("Cleared highlight on selection in {label}"),
        });
    }

    pub fn open_note_for(&mut self, at: Ref) {
        let existing = self
            .user_db
            .as_ref()
            .and_then(|udb| user_db::get_note(udb, at).ok().flatten())
            .unwrap_or_default();
        self.open_beside(TabKind::Note { at });
        let note = self.opened_beside_mut();
        note.note_editor = TextEdit::new(existing);
        note.note_editor.focused = true;
    }

    pub fn save_active_note(&mut self, for_guest: bool) {
        let Some(udb) = self.user_db.clone() else { return };
        let tab = if for_guest {
            match self.current_tab().guest.as_deref() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab()
        };
        let TabKind::Note { at } = tab.kind else {
            return;
        };
        let text = tab.note_editor.text.clone();
        if text.trim().is_empty() {
            let _ = user_db::delete_note(&udb, at);
        } else {
            let _ = user_db::upsert_note(&udb, at, &text);
            track("note_saved");
        }
        self.reload_marks_lists();
        self.invalidate_chapter_caches();
        self.ensure_active_loaded();
    }

    pub fn copy_verse_citation(&self, at: Ref) -> Option<String> {
        let db = self.db.as_ref()?;
        let verse = db::get_verse(db, at.book, at.chapter, at.verse).ok()?;
        track("copy_citation");
        Some(layout::copy_verses(&self.books, &[verse]))
    }

    pub fn open_export_dialog(&mut self) {
        self.app_menu_library_open = false;
        self.popover_size = None;
        self.overlay = Overlay::ExportDialog {
            kinds: ExportKinds::ALL,
        };
    }

    /// Renders the selected marks as Markdown, then asks where to save them.
    pub fn export_marks_to_file(&mut self, kinds: ExportKinds) {
        self.close_overlay();
        let markdown = match (self.db.as_ref(), self.user_db.as_ref()) {
            (Some(db), Some(udb)) => user_db::export_markdown(udb, db, &self.books, kinds),
            _ => return self.set_toast("Export failed: marks are unavailable"),
        };
        let markdown = match markdown {
            Ok(md) => md,
            Err(err) => return self.set_toast(format!("Export failed: {err}")),
        };
        track("export_markdown");
        let dialog = rfd::FileDialog::new()
            .set_title("Export")
            .set_file_name("baruch-export.md")
            .add_filter("Markdown", &["md"]);
        // macOS file panels must run on the main thread; elsewhere a worker
        // thread keeps the window responsive while the dialog is open.
        if cfg!(target_os = "macos") {
            let outcome = save_export(dialog, &markdown);
            if let Some(msg) = outcome {
                self.set_toast(msg);
            }
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        std::thread::spawn(move || {
            if let Some(msg) = save_export(dialog, &markdown) {
                handle.update(move |s, _| s.set_toast(msg));
            }
        });
    }

    pub fn change_font_size(&mut self, larger: bool) {
        track_setting("font_size");
        self.config.font_size = if larger {
            layout::larger_font(self.config.font_size)
        } else {
            layout::smaller_font(self.config.font_size)
        };
        self.persist_config();
    }

    pub fn toggle_paragraphs(&mut self) {
        track_setting("paragraphs");
        self.config.paragraphs = !self.config.paragraphs;
        self.invalidate_chapter_caches();
        self.ensure_active_loaded();
        self.persist_config();
    }

    pub fn set_column_width(&mut self, px: i32) {
        track_setting("column_width");
        self.config.column_width = if px <= 0 {
            0
        } else {
            layout::clamp_column_px(px)
        };
        self.persist_config();
    }

    pub fn effective_column_width(&self) -> f32 {
        if self.config.column_width > 0 {
            layout::clamp_column_px(self.config.column_width) as f32
        } else {
            layout::column_width_px(self.config.font_size) as f32
        }
    }

    pub fn ui_scale(&self) -> f32 {
        self.config.font_size.clamp(layout::MIN_FONT, layout::MAX_FONT) as f32
            / layout::DEFAULT_FONT as f32
    }

    pub fn select_library_module(&mut self, module: &str, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        tab.library.module = module.to_string();
        tab.library.entry_index = None;
        tab.library.entry_headword = None;
        tab.library.entry_body = None;
        tab.library.entry_links.clear();
        if let TabKind::Library {
            module: m,
            headword,
        } = &mut tab.kind
        {
            *m = module.to_string();
            *headword = None;
        }
        let q = tab.library.filter.text.clone();
        tab.library.hits = query_library_hits(&db, module, &q);
    }

    pub fn refresh_library_hits(&mut self, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        let module = tab.library.module.clone();
        let q = tab.library.filter.text.clone();
        tab.library.hits = query_library_hits(&db, &module, &q);
    }

    pub fn open_library_entry(&mut self, module: &str, i: i32, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let Some((headword, body, links)) = load_library_entry(&db, module, i) else {
            return;
        };
        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        tab.library.module = module.to_string();
        tab.library.entry_index = Some(i);
        tab.library.entry_headword = Some(headword.clone());
        tab.library.entry_body = Some(body);
        tab.library.entry_links = links;
        tab.kind = TabKind::Library {
            module: module.to_string(),
            headword: Some(headword),
        };
    }

    pub fn step_library_entry(&mut self, forward: bool, for_guest: bool) {
        let Some(db) = self.db.clone() else { return };
        let (module, cur_i) = {
            let tab = if for_guest {
                match self.current_tab().guest.as_deref() {
                    Some(g) => g,
                    None => return,
                }
            } else {
                self.current_tab()
            };
            let Some(i) = tab.library.entry_index else {
                return;
            };
            (tab.library.module.clone(), i)
        };
        let next = if module == db::STRONGS_MODULE {
            db::adjacent_strongs(&db, cur_i, forward).ok().flatten()
        } else {
            db::adjacent_entry(&db, &module, cur_i, forward)
                .ok()
                .flatten()
        };
        if let Some(hit) = next {
            self.open_library_entry(&module, hit.i, for_guest);
        }
    }

    pub fn update_word_study_opts(
        &mut self,
        for_guest: bool,
        f: impl FnOnce(&mut WordOpts),
    ) {
        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        f(&mut tab.word_study.opts);
        tab.word_study.loaded_range = None;
        self.ensure_active_loaded();
    }

    pub fn set_word_study_range(&mut self, range: VerseRange, for_guest: bool) {
        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        if let TabKind::WordStudy {
            range: r,
            follow,
        } = &mut tab.kind
        {
            *r = range;
            *follow = false;
        }
        tab.word_study.loaded_range = None;
        self.ensure_active_loaded();
    }

    pub fn toggle_follow(&mut self, for_guest: bool) {
        let cur_ref = self.active_ref();
        let tab = if for_guest {
            match self.current_tab_mut().guest.as_deref_mut() {
                Some(g) => g,
                None => return,
            }
        } else {
            self.current_tab_mut()
        };
        match &mut tab.kind {
            TabKind::Mhc { at, follow } | TabKind::Tsk { at, follow } => {
                *follow = !*follow;
                if *follow {
                    *at = cur_ref;
                }
            }
            TabKind::WordStudy { range, follow } => {
                *follow = !*follow;
                if *follow {
                    *range = VerseRange::chapter(cur_ref.book, cur_ref.chapter);
                }
            }
            _ => {}
        }
        self.ensure_active_loaded();
    }
}

/// How far below the top of a passage viewport `height` tall the verse being read sits.
/// Count a view being opened, by kind and where it opened. A library view also
/// reports which reference work (a module id such as `EASTON`).
fn track_view(kind: &TabKind, placement: &'static str) {
    let view = match kind {
        TabKind::Passage { .. } => "passage",
        TabKind::Mhc { .. } => "commentary",
        TabKind::Tsk { .. } => "treasury",
        TabKind::Library { .. } => "library",
        TabKind::Bookmarks => "bookmarks",
        TabKind::Notes => "notes",
        TabKind::Note { .. } => "note",
        TabKind::Search => "search",
        TabKind::WordStudy { .. } => "word_study",
        TabKind::Structure { .. } => "structure",
        TabKind::Blank => "blank",
    };
    let mut props: analytics::Props = vec![("view", view.into()), ("placement", placement.into())];
    if let TabKind::Library { module, .. } = kind {
        props.push(("module", module.clone().into()));
    }
    track_with("view_opened", props);
}

pub fn track_setting(setting: &'static str) {
    track_with("setting_changed", vec![("setting", setting.into())]);
}

pub fn reading_line(height: f32) -> f32 {
    (height * 0.25).min(160.0)
}

/// An entry's headword, display body, and links to the entries it cites with "See".
fn load_library_entry(
    db: &Connection,
    module: &str,
    i: i32,
) -> Option<(String, String, Vec<SeeLink>)> {
    if module == db::STRONGS_MODULE {
        let (headword, body) = db::get_strongs_entry(db, i).ok().flatten()?;
        return Some((headword, body, Vec::new()));
    }
    let (headword, body) = db::get_entry(db, module, i).ok().flatten()?;
    let mut known: HashMap<String, Option<i32>> = HashMap::new();
    let (body, mut links) = see_refs::link_see_refs(&body, |name| {
        *known
            .entry(name.to_lowercase())
            .or_insert_with(|| db::find_entry_index(db, module, name).ok().flatten())
    });
    links.retain(|l| l.entry != i);
    Some((headword, body, links))
}

fn query_library_hits(db: &Connection, module: &str, q: &str) -> Vec<DictHit> {
    if module == db::STRONGS_MODULE {
        db::search_strongs(db, q, 120).unwrap_or_default()
    } else if !module.is_empty() {
        db::search_entries(db, module, q, 120)
            .unwrap_or_default()
            .into_iter()
            .filter(|h| !h.headword.contains("&nbsp;") && !h.headword.contains("No results found."))
            .collect()
    } else {
        Vec::new()
    }
}

/// Mark `highlight`'s matches in `tab`'s chapter as char ranges, as the layout's
/// spans use. An empty query clears them.
/// Verses per page of a Strong's code search.
pub const STRONGS_PAGE: usize = 200;

/// A Strong's search page: `John/G3962` limits the whole search to John, while
/// a book chip only narrows the list (the chip row still counts every book).
fn strongs_window(
    forced_book: Option<u8>,
    chip: Option<u8>,
    after: Option<(u8, u8, u8)>,
) -> db::StrongsWindow {
    let (book_min, book_max) = forced_book.map_or((1, 66), |b| (b, b));
    db::StrongsWindow {
        book_min,
        book_max,
        book: chip.filter(|b| (book_min..=book_max).contains(b)),
        chapter: None,
        after,
        limit: STRONGS_PAGE,
        match_case: false,
    }
}

fn scoped_search_query<'a>(
    raw: &'a str,
    books: &[Book],
    current_book: u8,
) -> (&'a str, Option<u8>) {
    if let Some((book, query)) = raw.split_once('/') {
        let book = if book.trim().is_empty() {
            Some(current_book)
        } else {
            nav::match_book(book, books)
        };
        if let Some(book) = book {
            return (query.trim(), Some(book));
        }
    }
    (raw, None)
}

fn highlight_query_in_tab(tab: &mut Tab, highlight: &HighlightQuery) {
    let Some(ch) = &tab.chapter else { return };
    let text = &ch.layout.text;
    let ignore: Vec<std::ops::Range<usize>> = ch
        .layout
        .tsk
        .iter()
        .map(|t| t.span.start.max(0) as usize..t.span.end.max(0) as usize)
        .chain(
            ch.layout
                .words
                .iter()
                .filter_map(|w| w.lemma_span.map(|s| s.start.max(0) as usize..s.end.max(0) as usize)),
        )
        .collect();
    let ranges = highlight
        .find_ignoring(text, &ignore)
        .into_iter()
        .map(|r| {
            let start_c = text[..r.start].chars().count() as i32;
            let end_c = start_c + text[r].chars().count() as i32;
            (start_c, end_c)
        })
        .collect();
    tab.highlight_ranges = ranges;
}

fn load_chapter(
    db: &Connection,
    user_db: Option<&Connection>,
    references: ReferenceLookup<'_>,
    opts: LayoutOpts,
    book: u8,
    chapter: u8,
) -> ChapterCache {
    let verses = db::chapter(db, book, chapter).unwrap_or_default();
    let words = db::chapter_words(db, book, chapter).unwrap_or_default();
    let tsk_raw = db::chapter_resources(db, TSK_MODULE, book, chapter).unwrap_or_default();
    let tsk_refs: Vec<(u8, &str)> = tsk_raw.iter().map(|r| (r.verse, r.text.as_str())).collect();
    let tsk_verses: Vec<u8> = tsk_raw.iter().map(|r| r.verse).collect();
    let mhc_verses =
        db::chapter_resource_verses(db, MHC_MODULE, book, chapter).unwrap_or_default();
    let mut ch_layout =
        layout::layout_chapter(&verses, references, &tsk_refs, &mhc_verses, &words, &[], opts);
    populate_word_entries(db, &mut ch_layout);
    let marks = user_db
        .and_then(|udb| user_db::chapter_marks(udb, book, chapter).ok())
        .unwrap_or_default();
    ChapterCache {
        book,
        chapter,
        paragraphs: opts.paragraphs,
        interlinear: opts.interlinear,
        verses,
        layout: ch_layout,
        marks,
        mhc_verses,
        tsk_verses,
    }
}

fn populate_word_entries(db: &Connection, layout: &mut ChapterLayout) {
    let modules = db::clicked_word_modules(db).unwrap_or_default();
    let mut cache: HashMap<String, bool> = HashMap::new();
    for word in &mut layout.words {
        if word.codes.iter().any(|c| db::parse_strongs_code(c).is_some()) {
            word.has_entries = true;
            continue;
        }
        let surface = layout::word_surface(&layout.text, word.span);
        let key = surface.to_ascii_lowercase();
        let has = *cache.entry(key).or_insert_with(|| {
            db::has_clicked_word_entry(db, &modules, &surface).unwrap_or(false)
        });
        word.has_entries = has;
    }
}

fn load_single_tab(
    tab: &mut Tab,
    db: &Connection,
    user_db: Option<&Connection>,
    references: ReferenceLookup<'_>,
    opts: LayoutOpts,
    continuous: bool,
    default_module: &str,
) {
    let books = references.books;
    match &tab.kind {
        TabKind::Passage { at } => {
            let at = *at;
            let fits = |c: &ChapterCache| {
                (c.book, c.chapter) == (at.book, at.chapter) && c.has_opts(opts)
            };
            if !continuous {
                tab.reel.clear();
                tab.reel_spot = None;
                if !tab.chapter.as_ref().is_some_and(fits) {
                    tab.chapter =
                        Some(load_chapter(db, user_db, references, opts, at.book, at.chapter));
                }
                return;
            }
            for c in &mut tab.reel {
                if !c.has_opts(opts) {
                    *c = load_chapter(db, user_db, references, opts, c.book, c.chapter);
                }
            }
            if let Some(c) = tab.reel.iter().find(|c| fits(c)) {
                if !tab.chapter.as_ref().is_some_and(fits) {
                    tab.chapter = Some(c.clone());
                }
            } else {
                let c = match tab.chapter.take() {
                    Some(c) if fits(&c) => c,
                    _ => load_chapter(db, user_db, references, opts, at.book, at.chapter),
                };
                tab.reel = vec![c.clone()];
                tab.reel_gen += 1;
                tab.reel_spot = None;
                tab.chapter = Some(c);
            }
        }
        TabKind::Mhc { at, .. } => {
            if tab.mhc.at.map(|r| (r.book, r.chapter)) != Some((at.book, at.chapter)) {
                let raw =
                    db::chapter_resources(db, MHC_MODULE, at.book, at.chapter).unwrap_or_default();
                let sections = raw
                    .into_iter()
                    .map(|r| {
                        let v = r.verse;
                        let body = r.text;
                        let heading = if v == 0 {
                            format!(
                                "{} — Introduction",
                                nav::format_chapter(books, at.book, at.chapter)
                            )
                        } else {
                            nav::format_ref(
                                books,
                                Ref {
                                    book: at.book,
                                    chapter: at.chapter,
                                    verse: v,
                                },
                            )
                        };
                        (v, heading, body)
                    })
                    .collect();
                tab.mhc = StudyCache {
                    at: Some(*at),
                    title: format!(
                        "Matthew Henry · {}",
                        nav::format_chapter(books, at.book, at.chapter)
                    ),
                    sections,
                };
            }
        }
        TabKind::Tsk { at, .. } => {
            if tab.tsk.at.map(|r| (r.book, r.chapter)) != Some((at.book, at.chapter)) {
                let raw =
                    db::chapter_resources(db, TSK_MODULE, at.book, at.chapter).unwrap_or_default();
                let sections = raw
                    .into_iter()
                    .map(|r| {
                        let v = r.verse;
                        let body = r.text;
                        let heading = nav::format_ref(
                            books,
                            Ref {
                                book: at.book,
                                chapter: at.chapter,
                                verse: v,
                            },
                        );
                        (v, heading, body)
                    })
                    .collect();
                tab.tsk = StudyCache {
                    at: Some(*at),
                    title: format!(
                        "Treasury of Scripture Knowledge · {}",
                        nav::format_chapter(books, at.book, at.chapter)
                    ),
                    sections,
                };
            }
        }
        TabKind::Library { module, headword } => {
            let m = if module.is_empty() {
                if tab.library.module.is_empty() {
                    default_module.to_string()
                } else {
                    tab.library.module.clone()
                }
            } else {
                module.clone()
            };
            if tab.library.module != m || tab.library.hits.is_empty() {
                tab.library.module = m.clone();
                tab.library.hits = query_library_hits(db, &m, &tab.library.filter.text);
            }
            let target_hit = if let Some(hw) = headword {
                if tab.library.entry_headword.as_deref() != Some(hw.as_str()) {
                    query_library_hits(db, &m, hw)
                        .into_iter()
                        .find(|h| h.headword.eq_ignore_ascii_case(hw))
                        .or_else(|| query_library_hits(db, &m, hw).into_iter().next())
                } else {
                    None
                }
            } else if tab.library.entry_index.is_none() {
                tab.library.hits.first().cloned()
            } else {
                None
            };
            if let Some(h) = target_hit {
                if let Some((ehw, body, links)) = load_library_entry(db, &m, h.i) {
                    tab.library.entry_index = Some(h.i);
                    tab.library.entry_headword = Some(ehw);
                    tab.library.entry_body = Some(body);
                    tab.library.entry_links = links;
                }
            }
        }
        TabKind::WordStudy { range, .. } => {
            if tab.word_study.loaded_range != Some(*range) {
                tab.word_study.stats =
                    db::word_stats(db, range.words(), tab.word_study.opts).unwrap_or_default();
                tab.word_study.loaded_range = Some(*range);
            }
        }
        TabKind::Note { at } => {
            if tab.note_editor.text.is_empty() {
                if let Some(udb) = user_db {
                    if let Ok(Some(existing)) = user_db::get_note(udb, *at) {
                        tab.note_editor = TextEdit::new(existing);
                    }
                }
            }
        }
        TabKind::Structure { at } => tab.structure.load(db, user_db, *at),
        TabKind::Bookmarks | TabKind::Notes | TabKind::Search | TabKind::Blank => {}
    }
}

fn s_guest_or_none(s: &AppState) -> Option<&Tab> {
    s.current_tab().guest.as_deref()
}

pub fn word_group_label(g: WordGroup) -> &'static str {
    match g {
        WordGroup::Form => "Word",
        WordGroup::Family => "Word family",
        WordGroup::Strongs => "Strong’s number",
    }
}

pub fn baseline_label(b: Baseline) -> &'static str {
    match b {
        Baseline::Book => "Book",
        Baseline::Bible => "Bible",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn populate_word_entries_marks_only_words_with_strongs_or_dict_entries() {
        let conn = db::open_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO books (id, abbrev, name) VALUES (1, 'Gen', 'Genesis');
             INSERT INTO verses (book, chapter, verse, text) VALUES
                (1, 1, 1, 'In burnt-offering xyzzy commandest');
             INSERT INTO verse_words (book, chapter, verse, i, start, end_pos, strongs) VALUES
                (1, 1, 1, 0, 24, 34, 'H6680');
             INSERT INTO modules (id, kind, title, license) VALUES
                ('Webster', 'dictionary', 'Webster 1828', 'PD');
             INSERT INTO entries (module, i, headword, text) VALUES
                ('Webster', 1, 'In', 'preposition'),
                ('Webster', 2, 'Offering', 'a gift');",
        )
        .unwrap();
        let books = db::books(&conn).unwrap();
        let verses = db::verse_index(&conn).unwrap();
        let refs = ReferenceLookup {
            books: &books,
            verses: &verses,
        };
        let cache = load_chapter(&conn, None, refs, LayoutOpts::default(), 1, 1);

        let flags: Vec<(String, bool)> = cache
            .layout
            .words
            .iter()
            .map(|w| (layout::word_surface(&cache.layout.text, w.span), w.has_entries))
            .collect();
        assert_eq!(
            flags,
            vec![
                ("In".into(), true),
                ("burnt-offering".into(), true),
                ("xyzzy".into(), false),
                ("commandest".into(), true),
            ]
        );
    }
}
