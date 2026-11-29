//! Word Study: English word counts for a range of verses, with where each
//! word falls in the book and the Strong's numbers behind it.
use crate::nav::{Ref, VerseRange, END};
use crate::picker;
use crate::shell;
use crate::workspace::TabId;
use adw::prelude::*;
use bible_app_db::{Baseline, Book, ChapterCount, WordGroup, WordOpts, WordRow, WordStats};
use gtk::{gio, glib};
use relm4::{adw, gtk};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

type Tx = relm4::Sender<crate::app::Msg>;

const GROUPS: [(WordGroup, &str); 3] = [
    (WordGroup::Form, "Word"),
    (WordGroup::Family, "Word family"),
    (WordGroup::Strongs, "Strong’s number"),
];

const BASELINES: [(Baseline, &str); 2] = [
    (Baseline::Book, "Compare with book"),
    (Baseline::Bible, "Compare with Bible"),
];

/// Above this, a log-likelihood score is unlikely to be chance (p < 0.05).
const NOTABLE: f64 = 3.84;

/// Breakdown chips shown before the rest are summed into one.
const CHIPS: usize = 8;

/// Which of the six passage menus changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    FromBook,
    FromChapter,
    FromVerse,
    ToBook,
    ToChapter,
    ToVerse,
}

impl Pick {
    fn is_from(self) -> bool {
        matches!(self, Self::FromBook | Self::FromChapter | Self::FromVerse)
    }
}

/// What the passage menus show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picked {
    pub from: Ref,
    pub to: Ref,
    /// The end verse menu is on the chapter's last verse.
    pub to_last: bool,
}

/// The range after one menu changed. A new book starts at its first chapter;
/// a new chapter runs from its first verse (start) or to its end (end). If the
/// start passes the end, the other side moves to the same chapter.
pub fn apply_pick(pick: Pick, picked: Picked) -> VerseRange {
    let Picked { from, to, to_last } = picked;
    let mut from = match pick {
        Pick::FromBook => Ref {
            book: from.book,
            chapter: 1,
            verse: 1,
        },
        Pick::FromChapter => Ref { verse: 1, ..from },
        _ => from,
    };
    let mut to = match pick {
        Pick::ToBook => Ref {
            book: to.book,
            chapter: 1,
            verse: END,
        },
        Pick::ToChapter => Ref { verse: END, ..to },
        _ if to_last => Ref { verse: END, ..to },
        _ => to,
    };
    let key = |r: Ref| (r.book, r.chapter, r.verse);
    if key(from) > key(to) {
        if pick.is_from() {
            to = Ref { verse: END, ..from };
        } else {
            from = Ref { verse: 1, ..to };
        }
    }
    VerseRange { from, to }
}

/// Book, chapter, and verse menus for one end of the range.
struct PlacePicker {
    book: gtk::DropDown,
    chapter: gtk::DropDown,
    verse: gtk::DropDown,
}

impl PlacePicker {
    fn new(books: &[Book], side: &str) -> Self {
        let book = picker::book_dropdown();
        let chapter = picker::chapter_dropdown();
        let verse = picker::chapter_dropdown();
        picker::prepare(&book, gtk::StringFilterMatchMode::Substring);
        picker::prepare(&chapter, gtk::StringFilterMatchMode::Prefix);
        picker::prepare(&verse, gtk::StringFilterMatchMode::Prefix);
        picker::fill_books(&book, books);
        for (dd, what) in [(&book, "book"), (&chapter, "chapter"), (&verse, "verse")] {
            let label = format!("{side} {what}");
            dd.set_tooltip_text(Some(&label));
            dd.update_property(&[gtk::accessible::Property::Label(&label)]);
        }
        Self {
            book,
            chapter,
            verse,
        }
    }

    /// "From" or "To", then the book, chapter, and verse menus.
    fn group(&self, label: &str) -> gtk::Box {
        let text = gtk::Label::new(Some(label));
        text.add_css_class("dim-label");
        text.set_width_chars(4);
        text.set_xalign(0.0);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&text);
        self.book.set_hexpand(true);
        row.append(&self.book);
        row.append(&self.chapter);
        row.append(&self.verse);
        row
    }

    fn picked(&self, books: &[Book]) -> Option<(Ref, bool)> {
        let book = picker::book_id_at(books, self.book.selected())?;
        let chapter = picker::chapter_from_index(self.chapter.selected())?;
        let verse = picker::chapter_from_index(self.verse.selected())?;
        let verses = self.verse.model().map(|m| m.n_items()).unwrap_or(0);
        Some((
            Ref {
                book,
                chapter,
                verse,
            },
            u32::from(verse) >= verses,
        ))
    }

    /// `at` may use [`END`] for its chapter or verse: the last one is selected.
    fn show(&self, books: &[Book], at: Ref, chapters: u8, verses: u8) {
        picker::select_book(&self.book, books, at.book);
        picker::sync_chapters(&self.chapter, chapters, at.chapter.min(chapters));
        picker::sync_chapters(&self.verse, verses, at.verse.min(verses));
    }
}

pub struct Pane {
    pub root: gtk::Widget,
    pub follow: gtk::ToggleButton,
    pub follow_syncing: Rc<Cell<bool>>,
    group: gtk::DropDown,
    baseline: gtk::DropDown,
    common: gtk::CheckButton,
    supplied: gtk::CheckButton,
    titles: gtk::CheckButton,
    from: PlacePicker,
    to: PlacePicker,
    books: Vec<Book>,
    status: gtk::Label,
    stack: gtk::Stack,
    empty: adw::StatusPage,
    store: gio::ListStore,
    selection: gtk::SingleSelection,
    view: gtk::ColumnView,
    codes_col: gtk::ColumnViewColumn,
    detail: Detail,
    /// Bumped for each count request; stale results are dropped.
    pub gen: Rc<Cell<u64>>,
    /// Range and options of the rows on screen.
    pub shown: Cell<Option<(VerseRange, WordOpts)>>,
    pub stats: RefCell<WordStats>,
    /// Key of the selected row, kept across recounts.
    pub selected: RefCell<Option<String>>,
    /// Range label, e.g. "John 15", for summaries.
    pub label: RefCell<String>,
    /// Quiet the option and selection handlers while code changes them.
    pub syncing: Rc<Cell<bool>>,
    tx: Tx,
}

struct Detail {
    root: gtk::Box,
    hint: gtk::Label,
    body: gtk::Box,
    title: gtk::Label,
    summary: gtk::Label,
    strip: gtk::DrawingArea,
    strip_data: Rc<RefCell<Strip>>,
    strip_caption: gtk::Label,
    breakdown_title: gtk::Label,
    breakdown: gtk::FlowBox,
    forms: gtk::Label,
}

#[derive(Default)]
struct Strip {
    chapters: Vec<ChapterCount>,
    range: Option<VerseRange>,
    books: Vec<Book>,
}

/// One Strong's code (or untagged/supplied) behind a row, with its lemma.
pub struct Code {
    pub code: String,
    pub gloss: String,
    pub count: i64,
}

/// Everything the detail area shows for the selected row.
pub struct DetailData {
    pub row: WordRow,
    pub group: WordGroup,
    pub chapters: Vec<ChapterCount>,
    pub codes: Vec<Code>,
    pub renderings: Vec<(String, i64)>,
}

pub fn build(id: TabId, tx: Tx, books: &[Book]) -> Pane {
    let from = PlacePicker::new(books, "Start");
    let to = PlacePicker::new(books, "End");
    let follow = shell::follow_pin();
    follow.set_valign(gtk::Align::Center);

    // From and To share a line when the pane is wide enough, else stack.
    let bar = wrapping_row(2, 18);
    bar.set_margin_top(6);
    bar.set_margin_bottom(6);
    bar.set_margin_start(12);
    bar.set_margin_end(12);
    bar.append(&from.group("From"));
    bar.append(&to.group("To"));
    unfocus_children(&bar);

    let group = dropdown(&GROUPS.map(|(_, l)| l), "Count by");
    group.set_tooltip_text(Some(
        "Word counts each spelling. Word family joins forms such as love, loveth, and loved. \
         Strong’s number counts the Hebrew or Greek word behind the English.",
    ));
    let baseline = dropdown(&BASELINES.map(|(_, l)| l), "Compare with");
    baseline.set_tooltip_text(Some(
        "Distinctive words are measured against the rest of this book, or against the whole Bible.",
    ));
    let defaults = WordOpts::default();
    let common = check("Hide common words", defaults.hide_common);
    common.set_tooltip_text(Some("Hide words such as the, and, unto, and thou"));
    let supplied = check("Supplied words", defaults.supplied);
    supplied.set_tooltip_text(Some(
        "Count words the translators supplied, printed in italics and not in the Hebrew or Greek",
    ));
    let titles = check("Titles", defaults.titles);
    titles.set_tooltip_text(Some("Count Psalm titles and other verse headings"));

    let selects = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    group.set_hexpand(true);
    baseline.set_hexpand(true);
    selects.append(&group);
    selects.append(&baseline);
    // The switches wrap too, so a narrow pane can still stack From and To.
    let checks = wrapping_row(4, 12);
    checks.append(&common);
    checks.append(&supplied);
    checks.append(&titles);
    checks.append(&follow);
    unfocus_children(&checks);

    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.add_css_class("dim-label");

    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let view = gtk::ColumnView::new(None::<gtk::SelectionModel>);
    view.set_show_row_separators(false);
    view.set_reorderable(false);
    view.add_css_class("word-study-table");
    view.update_property(&[gtk::accessible::Property::Label("Words in this passage")]);
    let word_col = column("Word", true, row_label, |a, b| {
        a.key.to_lowercase().cmp(&b.key.to_lowercase())
    });
    let count_col = column(
        "Count",
        false,
        |row| row.count.to_string(),
        |a, b| a.count.cmp(&b.count),
    );
    count_col.set_fixed_width(72);
    let rate_col = column(
        "Per 1,000",
        false,
        |row| format!("{:.1}", row.per_k),
        |a, b| a.per_k.partial_cmp(&b.per_k).unwrap_or(Ordering::Equal),
    );
    rate_col.set_fixed_width(88);
    let key_col = column(
        "Distinctive",
        false,
        |row| format_keyness(row.keyness),
        |a, b| a.keyness.partial_cmp(&b.keyness).unwrap_or(Ordering::Equal),
    );
    key_col.set_fixed_width(100);
    let codes_col = column("Strong’s", true, top_codes, |a, b| {
        top_codes(a).cmp(&top_codes(b))
    });
    codes_col.set_fixed_width(120);
    word_col.set_expand(true);
    for col in [&word_col, &count_col, &rate_col, &key_col, &codes_col] {
        view.append_column(col);
    }
    view.sort_by_column(Some(&count_col), gtk::SortType::Descending);
    let sorted = gtk::SortListModel::new(Some(store.clone()), view.sorter());
    let selection = gtk::SingleSelection::new(Some(sorted));
    selection.set_autoselect(false);
    selection.set_can_unselect(true);
    view.set_model(Some(&selection));
    set_header_tooltips(&view);

    let table_scroll = gtk::ScrolledWindow::new();
    table_scroll.set_hexpand(true);
    table_scroll.set_vexpand(true);
    table_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    table_scroll.set_child(Some(&view));
    table_scroll.add_css_class("card");

    let empty = adw::StatusPage::new();
    empty.set_icon_name(Some("text-x-generic-symbolic"));
    empty.add_css_class("compact");
    let stack = gtk::Stack::new();
    stack.set_vexpand(true);
    stack.add_named(&table_scroll, Some("table"));
    stack.add_named(&empty, Some("empty"));

    let detail = build_detail(id, tx.clone(), books);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.set_margin_top(10);
    content.set_margin_bottom(12);
    content.append(&selects);
    content.append(&checks);
    content.append(&status);
    content.append(&stack);
    content.append(&detail.root);

    let page = shell::bar_page(&bar, &content);
    page.add_css_class("word-study-pane");

    let pane = Pane {
        root: page.upcast(),
        follow,
        follow_syncing: Rc::new(Cell::new(false)),
        group,
        baseline,
        common,
        supplied,
        titles,
        from,
        to,
        books: books.to_vec(),
        status,
        stack,
        empty,
        store,
        selection,
        view,
        codes_col,
        detail,
        gen: Rc::new(Cell::new(0)),
        shown: Cell::new(None),
        stats: RefCell::new(WordStats::default()),
        selected: RefCell::new(None),
        label: RefCell::new(String::new()),
        syncing: Rc::new(Cell::new(false)),
        tx: tx.clone(),
    };
    pane.wire(id, tx);
    pane
}

impl Pane {
    fn wire(&self, id: TabId, tx: Tx) {
        use crate::app::Msg;
        let menus = [
            (&self.from.book, Pick::FromBook),
            (&self.from.chapter, Pick::FromChapter),
            (&self.from.verse, Pick::FromVerse),
            (&self.to.book, Pick::ToBook),
            (&self.to.chapter, Pick::ToChapter),
            (&self.to.verse, Pick::ToVerse),
        ];
        for (dd, pick) in menus {
            let t = tx.clone();
            let syncing = self.syncing.clone();
            dd.connect_selected_notify(move |dd| {
                if !syncing.get() && dd.selected() != gtk::INVALID_LIST_POSITION {
                    t.emit(Msg::WordStudyPick(id, pick));
                }
            });
        }
        let t = tx.clone();
        let syncing = self.follow_syncing.clone();
        self.follow.connect_toggled(move |btn| {
            if !syncing.get() {
                t.emit(Msg::SetFollow(id, btn.is_active()));
            }
        });
        for dd in [&self.group, &self.baseline] {
            let t = tx.clone();
            let syncing = self.syncing.clone();
            dd.connect_selected_notify(move |_| {
                if !syncing.get() {
                    t.emit(Msg::WordStudyOptions(id));
                }
            });
        }
        for check in [&self.common, &self.supplied, &self.titles] {
            let t = tx.clone();
            let syncing = self.syncing.clone();
            check.connect_toggled(move |_| {
                if !syncing.get() {
                    t.emit(Msg::WordStudyOptions(id));
                }
            });
        }
        let t = tx.clone();
        let syncing = self.syncing.clone();
        self.selection.connect_selection_changed(move |_, _, _| {
            if !syncing.get() {
                t.emit(Msg::WordStudySelect(id));
            }
        });
        let t = tx;
        self.view.connect_activate(move |_, _| {
            t.emit(Msg::WordStudySearch(id));
        });
    }

    pub fn opts(&self) -> WordOpts {
        let group = GROUPS
            .get(self.group.selected() as usize)
            .map(|(g, _)| *g)
            .unwrap_or_default();
        let baseline = BASELINES
            .get(self.baseline.selected() as usize)
            .map(|(b, _)| *b)
            .unwrap_or_default();
        WordOpts {
            group,
            hide_common: self.common.is_active(),
            supplied: self.supplied.is_active(),
            titles: self.titles.is_active(),
            baseline,
        }
    }

    /// The six passage menus, or `None` while one has no selection.
    pub fn picked(&self) -> Option<Picked> {
        let (from, _) = self.from.picked(&self.books)?;
        let (to, to_last) = self.to.picked(&self.books)?;
        Some(Picked { from, to, to_last })
    }

    /// Point the menus at `range`. `counts` holds the chapters in the start
    /// book, verses in the start chapter, then the same for the end.
    pub fn show_range(&self, range: VerseRange, counts: [u8; 4]) {
        self.syncing.set(true);
        self.from
            .show(&self.books, range.from, counts[0], counts[1]);
        self.to.show(&self.books, range.to, counts[2], counts[3]);
        self.syncing.set(false);
    }

    pub fn show_counting(&self, label: &str) {
        self.status.set_label(&format!("Counting {label}…"));
    }

    /// Fill the table. The previous selection stays selected when it is
    /// still in the list.
    pub fn show_stats(&self, range: VerseRange, opts: WordOpts, label: &str, stats: WordStats) {
        self.syncing.set(true);
        let keep = self.selected.borrow().clone();
        self.store.remove_all();
        let objects: Vec<glib::BoxedAnyObject> = stats
            .rows
            .iter()
            .cloned()
            .map(glib::BoxedAnyObject::new)
            .collect();
        self.store.extend_from_slice(&objects);
        self.codes_col.set_visible(opts.group != WordGroup::Strongs);
        self.status.set_label(&summary_line(label, &stats, opts));
        if stats.rows.is_empty() {
            self.empty.set_title(if stats.words == 0 {
                "No words to count"
            } else {
                "Only common words"
            });
            self.empty.set_description(Some(if stats.words == 0 {
                "This passage has no verses. Check the range above."
            } else {
                "Every word here is on the common-word list. Turn off Hide common words to count them."
            }));
            self.stack.set_visible_child_name("empty");
        } else {
            self.stack.set_visible_child_name("table");
        }
        *self.label.borrow_mut() = label.to_string();
        *self.stats.borrow_mut() = stats;
        self.shown.set(Some((range, opts)));
        let mut found = false;
        if let Some(key) = keep {
            for i in 0..self.selection.n_items() {
                if self.row_at(i).is_some_and(|row| row.key == key) {
                    self.selection.set_selected(i);
                    self.view
                        .scroll_to(i, None, gtk::ListScrollFlags::NONE, None);
                    found = true;
                    break;
                }
            }
        }
        if !found {
            self.selection.set_selected(gtk::INVALID_LIST_POSITION);
            *self.selected.borrow_mut() = None;
        }
        self.syncing.set(false);
        if !found {
            self.clear_detail();
        }
    }

    fn row_at(&self, i: u32) -> Option<WordRow> {
        let obj = self
            .selection
            .item(i)?
            .downcast::<glib::BoxedAnyObject>()
            .ok()?;
        let row = obj.borrow::<WordRow>().clone();
        Some(row)
    }

    pub fn selected_row(&self) -> Option<WordRow> {
        let i = self.selection.selected();
        if i == gtk::INVALID_LIST_POSITION {
            return None;
        }
        self.row_at(i)
    }

    pub fn clear_detail(&self) {
        self.detail.body.set_visible(false);
        self.detail.hint.set_visible(true);
        self.detail.strip_data.borrow_mut().chapters.clear();
        self.detail.strip.queue_draw();
    }

    pub fn show_detail(&self, data: DetailData, range: VerseRange, books: &[Book]) {
        let d = &self.detail;
        let stats = self.stats.borrow();
        let label = self.label.borrow();
        d.hint.set_visible(false);
        d.body.set_visible(true);
        d.title.set_label(&detail_title(&data.row, data.group));
        d.summary.set_label(&detail_summary(
            &data.row,
            &stats,
            &label,
            self.opts().baseline,
            books,
            range,
        ));

        let total: i64 = data.chapters.iter().map(|c| c.count).sum();
        let with: usize = data.chapters.iter().filter(|c| c.count > 0).count();
        let across = books_label(books, range);
        d.strip_caption.set_label(&format!(
            "Across {across}: {} in {with} of {} chapters",
            times(total),
            data.chapters.len()
        ));
        {
            let mut strip = d.strip_data.borrow_mut();
            strip.chapters = data.chapters;
            strip.range = Some(range);
        }
        d.strip.queue_draw();

        clear_flow(&d.breakdown);
        if data.group == WordGroup::Strongs {
            d.breakdown_title.set_label("English renderings");
            for (text, n) in data.renderings.iter().take(24) {
                d.breakdown
                    .append(&chip_label(&format!("{text} ×{n}"), None));
            }
            if data.renderings.is_empty() {
                d.breakdown
                    .append(&chip_label("No tagged words in this passage", None));
            }
        } else {
            d.breakdown_title.set_label("Strong’s numbers behind it");
            for code in data.codes.iter().take(CHIPS) {
                d.breakdown.append(&code_chip(code, &self.tx));
            }
            if data.codes.len() > CHIPS {
                let rest: i64 = data.codes[CHIPS..].iter().map(|c| c.count).sum();
                d.breakdown.append(&chip_label(
                    &format!("{} more ×{rest}", data.codes.len() - CHIPS),
                    Some("Less frequent numbers, often from words tagged together in a phrase"),
                ));
            }
        }
        if data.group == WordGroup::Family && data.row.forms.len() > 1 {
            let forms: Vec<String> = data
                .row
                .forms
                .iter()
                .map(|(form, n)| format!("{form} {n}"))
                .collect();
            d.forms.set_label(&format!("Forms: {}", forms.join(" · ")));
            d.forms.set_visible(true);
        } else {
            d.forms.set_visible(false);
        }
    }
}

/// Children sit side by side up to `max` per line and wrap when the row is
/// too narrow for them.
fn wrapping_row(max: u32, spacing: u32) -> gtk::FlowBox {
    let row = gtk::FlowBox::new();
    row.set_selection_mode(gtk::SelectionMode::None);
    row.set_homogeneous(false);
    row.set_min_children_per_line(1);
    row.set_max_children_per_line(max);
    row.set_column_spacing(spacing);
    row.set_row_spacing(6);
    row
}

/// Flow box children are focus stops of their own; let focus go straight to
/// the controls inside them.
fn unfocus_children(row: &gtk::FlowBox) {
    let mut child = row.first_child();
    while let Some(widget) = child {
        widget.set_focusable(false);
        child = widget.next_sibling();
    }
}

fn dropdown(labels: &[&str], name: &str) -> gtk::DropDown {
    let dd = gtk::DropDown::from_strings(labels);
    dd.set_enable_search(false);
    dd.update_property(&[gtk::accessible::Property::Label(name)]);
    dd
}

fn check(label: &str, active: bool) -> gtk::CheckButton {
    let check = gtk::CheckButton::with_label(label);
    check.set_active(active);
    check
}

fn column(
    title: &str,
    text_column: bool,
    text: impl Fn(&WordRow) -> String + 'static,
    cmp: impl Fn(&WordRow, &WordRow) -> Ordering + 'static,
) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let label = gtk::Label::new(None);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        if text_column {
            label.set_xalign(0.0);
        } else {
            label.set_xalign(1.0);
            label.add_css_class("numeric");
        }
        item.set_child(Some(&label));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(label), Some(obj)) = (
            item.child().and_downcast::<gtk::Label>(),
            item.item().and_downcast::<glib::BoxedAnyObject>(),
        ) else {
            return;
        };
        let row = obj.borrow::<WordRow>();
        label.set_label(&text(&row));
    });
    let col = gtk::ColumnViewColumn::new(Some(title), Some(factory));
    col.set_resizable(true);
    let sorter = gtk::CustomSorter::new(move |a, b| {
        let (Some(a), Some(b)) = (
            a.downcast_ref::<glib::BoxedAnyObject>(),
            b.downcast_ref::<glib::BoxedAnyObject>(),
        ) else {
            return gtk::Ordering::Equal;
        };
        cmp(&a.borrow::<WordRow>(), &b.borrow::<WordRow>()).into()
    });
    col.set_sorter(Some(&sorter));
    col
}

/// Column headers do not take tooltips directly. Find each header button by
/// its label and explain the measure there.
fn set_header_tooltips(view: &gtk::ColumnView) {
    let tips = [
        ("Count", "Times the word appears in this passage"),
        ("Per 1,000", "Times per 1,000 words of this passage"),
        (
            "Distinctive",
            "How much more often the word appears here than in the rest of the book or Bible \
             (log-likelihood). Above 3.8 is unlikely to be chance; above 10.8 is strong. \
             Negative means rarer here than elsewhere.",
        ),
        (
            "Strong’s",
            "The Hebrew or Greek words most often behind this English word here",
        ),
    ];
    fn walk(widget: &gtk::Widget, tips: &[(&str, &str)]) {
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            if let Some((_, tip)) = tips.iter().find(|(t, _)| label.label() == *t) {
                if let Some(parent) = label.parent() {
                    parent.set_tooltip_text(Some(tip));
                }
            }
        }
        let mut child = widget.first_child();
        while let Some(w) = child {
            walk(&w, tips);
            child = w.next_sibling();
        }
    }
    walk(view.upcast_ref(), &tips);
}

fn row_label(row: &WordRow) -> String {
    if row.gloss.is_empty() {
        row.key.clone()
    } else {
        format!("{} {}", row.key, row.gloss)
    }
}

pub fn format_keyness(score: f64) -> String {
    if score == 0.0 {
        return "—".into();
    }
    let text = format!("{:.1}", score.abs());
    if score < 0.0 {
        format!("−{text}")
    } else {
        format!("+{text}")
    }
}

fn top_codes(row: &WordRow) -> String {
    let codes: Vec<&str> = row
        .codes
        .iter()
        .filter(|(c, _)| c != bible_app_db::UNTAGGED && c != bible_app_db::SUPPLIED)
        .take(2)
        .map(|(c, _)| c.as_str())
        .collect();
    codes.join(", ")
}

fn times(n: i64) -> String {
    if n == 1 {
        "once".into()
    } else {
        format!("{n} times")
    }
}

fn thousands(n: i64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn summary_line(label: &str, stats: &WordStats, opts: WordOpts) -> String {
    let verses = if stats.verses == 1 {
        "1 verse".to_string()
    } else {
        format!("{} verses", thousands(stats.verses))
    };
    let noun = match opts.group {
        WordGroup::Form => "different words",
        WordGroup::Family => "word families",
        WordGroup::Strongs => "Strong’s numbers",
    };
    format!(
        "{label} · {verses} · {} words · {} {noun}{}",
        thousands(stats.words),
        thousands(stats.rows.len() as i64),
        if opts.hide_common {
            " (common words hidden)"
        } else {
            ""
        }
    )
}

fn detail_title(row: &WordRow, group: WordGroup) -> String {
    match group {
        WordGroup::Strongs if !row.gloss.is_empty() => format!("{} · {}", row.key, row.gloss),
        WordGroup::Family => format!("{} (family)", row.key),
        _ => row.key.clone(),
    }
}

pub fn books_label(books: &[Book], range: VerseRange) -> String {
    let name = |id: u8| {
        books
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| "Book".into())
    };
    if range.from.book == range.to.book {
        name(range.from.book)
    } else {
        format!("{}–{}", name(range.from.book), name(range.to.book))
    }
}

fn detail_summary(
    row: &WordRow,
    stats: &WordStats,
    label: &str,
    baseline: Baseline,
    books: &[Book],
    range: VerseRange,
) -> String {
    let mut text = format!(
        "{} in {label} · {:.1} per 1,000 words",
        times(row.count),
        row.per_k
    );
    let rest_words = stats.baseline_words - stats.words;
    let rest_count = row.baseline - row.count;
    let place = match baseline {
        Baseline::Book => books_label(books, range),
        Baseline::Bible => "the Bible".into(),
    };
    let rest = format!("the rest of {place}");
    if rest_words <= 0 {
        return text;
    }
    if rest_count <= 0 {
        text.push_str(&format!(" · nowhere else in {place}"));
        return text;
    }
    let here = row.count as f64 / stats.words.max(1) as f64;
    let there = rest_count as f64 / rest_words as f64;
    let ratio = here / there;
    if ratio >= 1.05 {
        text.push_str(&format!(" · {ratio:.1}× its rate in {rest}"));
    } else if ratio <= 0.95 {
        text.push_str(&format!(" · {:.1}× rarer than in {rest}", 1.0 / ratio));
    } else {
        text.push_str(&format!(" · about its rate in {rest}"));
    }
    if row.keyness.abs() >= NOTABLE {
        text.push_str(if row.keyness > 0.0 {
            " (distinctive)"
        } else {
            " (notably rare here)"
        });
    }
    text
}

fn build_detail(id: TabId, tx: Tx, books: &[Book]) -> Detail {
    let hint = gtk::Label::new(Some(
        "Select a word to see where it falls in the book and the Hebrew or Greek behind it. \
         Its uses are marked in the chapter beside this pane.",
    ));
    hint.set_wrap(true);
    hint.set_xalign(0.0);
    hint.add_css_class("dim-label");

    let title = gtk::Label::new(None);
    title.set_xalign(0.0);
    title.set_wrap(true);
    title.add_css_class("title-4");
    title.set_selectable(true);
    let summary = gtk::Label::new(None);
    summary.set_xalign(0.0);
    summary.set_wrap(true);
    summary.add_css_class("dim-label");

    let strip_data = Rc::new(RefCell::new(Strip {
        books: books.to_vec(),
        ..Strip::default()
    }));
    let strip = gtk::DrawingArea::new();
    strip.set_content_height(44);
    strip.set_hexpand(true);
    strip.set_has_tooltip(true);
    strip.set_focusable(false);
    strip.set_cursor_from_name(Some("pointer"));
    strip.update_property(&[gtk::accessible::Property::Label(
        "Uses per chapter. Click a chapter to read it.",
    )]);
    let data = strip_data.clone();
    strip.set_draw_func(move |area, cr, width, height| {
        draw_strip(area, cr, width, height, &data.borrow());
    });
    let data = strip_data.clone();
    strip.connect_query_tooltip(move |area, x, _, _, tooltip| {
        let data = data.borrow();
        let Some(ch) = strip_chapter_at(&data.chapters, area.width(), x) else {
            return false;
        };
        let name = data
            .books
            .iter()
            .find(|b| b.id == ch.book)
            .map(|b| b.name.as_str())
            .unwrap_or("Chapter");
        tooltip.set_text(Some(&format!(
            "{name} {}: {}",
            ch.chapter,
            if ch.count == 0 {
                "none".to_string()
            } else {
                times(ch.count)
            }
        )));
        true
    });
    let click = gtk::GestureClick::new();
    let data = strip_data.clone();
    let area = strip.clone();
    let t = tx.clone();
    click.connect_released(move |_, _, x, _| {
        let target = strip_chapter_at(&data.borrow().chapters, area.width(), x as i32)
            .map(|ch| (ch.book, ch.chapter));
        if let Some((book, chapter)) = target {
            t.emit(crate::app::Msg::WordStudyChapter(id, book, chapter));
        }
    });
    strip.add_controller(click);
    let strip_caption = gtk::Label::new(None);
    strip_caption.set_xalign(0.0);
    strip_caption.set_wrap(true);
    strip_caption.add_css_class("caption");
    strip_caption.add_css_class("dim-label");

    let breakdown_title = gtk::Label::new(None);
    breakdown_title.set_xalign(0.0);
    breakdown_title.add_css_class("heading");
    let breakdown = gtk::FlowBox::new();
    breakdown.set_selection_mode(gtk::SelectionMode::None);
    breakdown.set_column_spacing(6);
    breakdown.set_row_spacing(6);
    breakdown.set_max_children_per_line(12);
    breakdown.set_homogeneous(false);
    let forms = gtk::Label::new(None);
    forms.set_xalign(0.0);
    forms.set_wrap(true);
    forms.add_css_class("dim-label");
    forms.set_selectable(true);

    let search = gtk::Button::with_label("Find in Search");
    search.set_tooltip_text(Some(
        "List every verse in this book with this word or Strong’s number (Enter on a row)",
    ));
    search.set_halign(gtk::Align::Start);
    let t = tx;
    search.connect_clicked(move |_| t.emit(crate::app::Msg::WordStudySearch(id)));

    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    body.append(&title);
    body.append(&summary);
    body.append(&strip);
    body.append(&strip_caption);
    body.append(&breakdown_title);
    body.append(&breakdown);
    body.append(&forms);
    body.append(&search);
    body.set_visible(false);

    let inner = gtk::Box::new(gtk::Orientation::Vertical, 6);
    inner.append(&hint);
    inner.append(&body);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_height(320);
    scroll.set_child(Some(&inner));
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    inner.set_margin_top(10);
    root.append(&scroll);

    Detail {
        root,
        hint,
        body,
        title,
        summary,
        strip,
        strip_data,
        strip_caption,
        breakdown_title,
        breakdown,
        forms,
    }
}

fn strip_chapter_at(chapters: &[ChapterCount], width: i32, x: i32) -> Option<ChapterCount> {
    if chapters.is_empty() || width <= 0 || x < 0 {
        return None;
    }
    let i = (x as usize * chapters.len()) / width as usize;
    chapters.get(i.min(chapters.len() - 1)).copied()
}

fn draw_strip(
    area: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
    width: i32,
    height: i32,
    strip: &Strip,
) {
    let n = strip.chapters.len();
    if n == 0 || width <= 0 {
        return;
    }
    let fg = area.color();
    let accent = accent_color().unwrap_or(fg);
    let w = width as f64;
    let h = height as f64;
    let max = strip
        .chapters
        .iter()
        .map(|c| c.count)
        .max()
        .unwrap_or(0)
        .max(1) as f64;
    let slot = w / n as f64;
    let gap = if slot > 4.0 { 1.0 } else { 0.0 };
    let base = h - 3.0;
    // Chapters in the studied range sit on a tinted band.
    for (i, ch) in strip.chapters.iter().enumerate() {
        let x = i as f64 * slot;
        let in_range = strip
            .range
            .is_some_and(|r| r.touches_chapter(ch.book, ch.chapter));
        if in_range {
            cr.set_source_rgba(
                accent.red() as f64,
                accent.green() as f64,
                accent.blue() as f64,
                0.14,
            );
            cr.rectangle(x, 0.0, slot, h);
            let _ = cr.fill();
        }
        if ch.count > 0 {
            let bar = ((ch.count as f64 / max) * (base - 2.0)).max(2.0);
            let color = if in_range { accent } else { fg };
            cr.set_source_rgba(
                color.red() as f64,
                color.green() as f64,
                color.blue() as f64,
                if in_range { 0.95 } else { 0.55 },
            );
            cr.rectangle(x + gap / 2.0, base - bar, (slot - gap).max(1.0), bar);
            let _ = cr.fill();
        }
    }
    cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, 0.25);
    cr.rectangle(0.0, base, w, 1.0);
    let _ = cr.fill();
}

fn accent_color() -> Option<gtk::gdk::RGBA> {
    let hex = crate::theme::current().accent;
    gtk::gdk::RGBA::parse(hex.as_str()).ok()
}

fn clear_flow(flow: &gtk::FlowBox) {
    while let Some(child) = flow.first_child() {
        flow.remove(&child);
    }
}

fn chip_label(text: &str, tip: Option<&str>) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("word-chip");
    label.set_tooltip_text(tip);
    label.set_selectable(false);
    label
}

fn code_chip(code: &Code, tx: &Tx) -> gtk::Widget {
    if code.code == bible_app_db::UNTAGGED {
        return chip_label(
            &format!("untagged ×{}", code.count),
            Some("Words with no Strong’s number in this passage"),
        )
        .upcast();
    }
    if code.code == bible_app_db::SUPPLIED {
        return chip_label(
            &format!("supplied ×{}", code.count),
            Some("Printed in italics: supplied by the translators"),
        )
        .upcast();
    }
    let text = if code.gloss.is_empty() {
        format!("{} ×{}", code.code, code.count)
    } else {
        format!("{} {} ×{}", code.code, code.gloss, code.count)
    };
    let btn = gtk::Button::with_label(&text);
    btn.add_css_class("pill");
    btn.add_css_class("small");
    btn.set_tooltip_text(Some("Open this number in the lexicon, in a new tab"));
    let code = code.code.clone();
    let tx = tx.clone();
    btn.connect_clicked(move |_| {
        tx.emit(crate::app::Msg::OpenStrongsCodeTab(code.clone()));
    });
    btn.upcast()
}

pub fn install_css() {
    let css = gtk::CssProvider::new();
    css.load_from_string(
        ".word-study-pane .word-chip { padding: 2px 8px; border-radius: 999px; \
         background: alpha(currentColor, 0.08); }\n\
         .word-study-pane button.pill.small { padding: 2px 10px; min-height: 24px; }\n\
         .word-study-table { background: transparent; }\n\
         .word-study-pane dropdown.passage-picker { min-width: 8em; }",
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Words to search for: a Strong's code, one form, or a family's forms, with
/// a "Book/" or "Book N/" prefix when the passage is in one book or chapter.
pub fn search_query(row: &WordRow, group: WordGroup, books: &[Book], range: VerseRange) -> String {
    let words = match group {
        WordGroup::Strongs => row.key.clone(),
        WordGroup::Form => row.key.clone(),
        WordGroup::Family => {
            let forms: Vec<&str> = row.forms.iter().map(|(f, _)| f.as_str()).collect();
            if forms.is_empty() {
                row.key.clone()
            } else {
                forms.join(" ")
            }
        }
    };
    if range.from.book != range.to.book {
        return words;
    }
    let name = books
        .iter()
        .find(|b| b.id == range.from.book)
        .map(|b| b.name.as_str())
        .unwrap_or("");
    if name.is_empty() {
        return words;
    }
    if range.from.chapter == range.to.chapter {
        format!("{name} {}/{words}", range.from.chapter)
    } else {
        format!("{name}/{words}")
    }
}

/// Tab and pane title, e.g. "Words · John 15".
pub fn title(label: &str) -> String {
    if label.is_empty() {
        "Word Study".into()
    } else {
        format!("Words · {label}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, count: i64) -> WordRow {
        WordRow {
            key: key.into(),
            gloss: String::new(),
            count,
            baseline: count * 3,
            per_k: count as f64,
            keyness: 0.0,
            forms: vec![(key.into(), count), (format!("{key}eth"), 1)],
            codes: vec![
                ("G3306".into(), count),
                (bible_app_db::UNTAGGED.into(), 1),
                ("G1".into(), 1),
                ("G2".into(), 1),
            ],
            common: false,
        }
    }

    fn books() -> Vec<Book> {
        vec![Book {
            id: 43,
            abbrev: "Joh".into(),
            name: "John".into(),
        }]
    }

    #[test]
    fn keyness_text_is_signed() {
        assert_eq!(format_keyness(12.345), "+12.3");
        assert_eq!(format_keyness(-4.0), "−4.0");
        assert_eq!(format_keyness(0.0), "—");
    }

    #[test]
    fn strongs_column_skips_untagged_and_keeps_two() {
        assert_eq!(top_codes(&row("abide", 3)), "G3306, G1");
    }

    #[test]
    fn search_query_scopes_to_book_or_chapter() {
        let b = books();
        let r = |from: (u8, u8), to: (u8, u8)| VerseRange {
            from: Ref {
                book: 43,
                chapter: from.0,
                verse: from.1,
            },
            to: Ref {
                book: 43,
                chapter: to.0,
                verse: to.1,
            },
        };
        let abide = row("abide", 3);
        assert_eq!(
            search_query(&abide, WordGroup::Form, &b, r((15, 1), (15, 8))),
            "John 15/abide"
        );
        assert_eq!(
            search_query(&abide, WordGroup::Family, &b, r((13, 1), (17, 26))),
            "John/abide abideeth"
        );
        let code = WordRow {
            key: "G3306".into(),
            ..abide
        };
        assert_eq!(
            search_query(&code, WordGroup::Strongs, &b, r((13, 1), (17, 26))),
            "John/G3306"
        );
    }

    #[test]
    fn summary_counts_verses_and_words() {
        let stats = WordStats {
            words: 1234,
            verses: 27,
            baseline_words: 19_000,
            rows: vec![row("abide", 3)],
        };
        assert_eq!(
            summary_line("John 15", &stats, WordOpts::default()),
            "John 15 · 27 verses · 1,234 words · 1 different words (common words hidden)"
        );
    }

    #[test]
    fn detail_summary_compares_with_the_rest() {
        let stats = WordStats {
            words: 1000,
            verses: 27,
            baseline_words: 11_000,
            rows: Vec::new(),
        };
        let mut abide = row("abide", 10);
        abide.baseline = 20;
        abide.keyness = 9.0;
        let range = VerseRange::chapter(43, 15);
        let text = detail_summary(&abide, &stats, "John 15", Baseline::Book, &books(), range);
        assert_eq!(
            text,
            "10 times in John 15 · 10.0 per 1,000 words · 10.0× its rate in the rest of John (distinctive)"
        );
        abide.baseline = 10;
        let text = detail_summary(&abide, &stats, "John 15", Baseline::Bible, &books(), range);
        assert!(text.ends_with("nowhere else in the Bible"), "{text}");
    }

    #[test]
    fn strip_maps_x_to_chapters() {
        let chapters: Vec<ChapterCount> = (1..=4)
            .map(|c| ChapterCount {
                book: 43,
                chapter: c,
                count: 0,
                words: 10,
            })
            .collect();
        assert_eq!(strip_chapter_at(&chapters, 400, 0).unwrap().chapter, 1);
        assert_eq!(strip_chapter_at(&chapters, 400, 399).unwrap().chapter, 4);
        assert_eq!(strip_chapter_at(&chapters, 400, 150).unwrap().chapter, 2);
        assert!(strip_chapter_at(&[], 400, 10).is_none());
    }

    fn at(book: u8, chapter: u8, verse: u8) -> Ref {
        Ref {
            book,
            chapter,
            verse,
        }
    }

    fn picked(from: Ref, to: Ref, to_last: bool) -> Picked {
        Picked { from, to, to_last }
    }

    #[test]
    fn picking_a_book_or_chapter_resets_the_rest_of_that_end() {
        let r = apply_pick(Pick::FromBook, picked(at(45, 4, 9), at(45, 8, 39), true));
        assert_eq!((r.from, r.to), (at(45, 1, 1), at(45, 8, END)));
        let r = apply_pick(
            Pick::FromChapter,
            picked(at(43, 14, 9), at(43, 17, 26), true),
        );
        assert_eq!(r.from, at(43, 14, 1));
        let r = apply_pick(Pick::ToChapter, picked(at(43, 13, 1), at(43, 16, 5), false));
        assert_eq!(r.to, at(43, 16, END));
        let r = apply_pick(Pick::ToVerse, picked(at(43, 15, 1), at(43, 15, 8), false));
        assert_eq!(r.to, at(43, 15, 8));
        let r = apply_pick(Pick::ToBook, picked(at(1, 50, 1), at(2, 3, 9), false));
        assert_eq!(r.to, at(2, 1, END));
    }

    #[test]
    fn a_start_past_the_end_moves_the_other_side() {
        let r = apply_pick(
            Pick::FromChapter,
            picked(at(43, 18, 1), at(43, 17, 26), true),
        );
        assert_eq!((r.from, r.to), (at(43, 18, 1), at(43, 18, END)));
        let r = apply_pick(
            Pick::ToChapter,
            picked(at(43, 15, 1), at(43, 12, 50), false),
        );
        assert_eq!((r.from, r.to), (at(43, 12, 1), at(43, 12, END)));
        let r = apply_pick(Pick::FromVerse, picked(at(43, 15, 9), at(43, 15, 8), false));
        assert_eq!((r.from, r.to), (at(43, 15, 9), at(43, 15, END)));
    }
}
