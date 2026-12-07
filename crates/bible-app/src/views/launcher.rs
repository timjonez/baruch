//! New-tab launcher: a "Continue reading" hero with the current verse set in the book
//! face, a wrapping grid of study tools, and grouped library lists.

use crate::icons;
use crate::nav::{self, VerseRange};
use crate::rich_text;
use crate::shortcuts;
use crate::state::AppState;
use crate::theme::Palette;
use crate::user_db;
use crate::views::{eyebrow, ui_text};
use crate::workspace::TabKind;
use rune::{El, ScrollSpec, col, el, icon, row, text};

/// Widest the launcher column grows; it stays centered in wider windows.
const LAUNCHER_MAX_W: f32 = 660.0;
/// Flex basis for wrapping grid cells: two per row at full width, one when narrow.
const CELL_BASIS: f32 = 260.0;

struct Tool {
    key: &'static str,
    title: &'static str,
    desc: &'static str,
    glyph: &'static rune::Icon,
    action: fn(&mut AppState),
}

const TOOLS: &[Tool] = &[
    Tool {
        key: "launch-search",
        title: "Search the Library",
        desc: "Full-text, Strong’s codes (H430), NEAR/N, and references",
        glyph: &icons::SEARCH,
        action: |s| s.open_in_current_or_new_tab(TabKind::Search),
    },
    Tool {
        key: "launch-mhc",
        title: "Matthew Henry",
        desc: "Whole-Bible commentary linked to every verse",
        glyph: &icons::LIBRARY,
        action: |s| {
            let at = s.active_ref();
            s.open_in_current_or_new_tab(TabKind::Mhc { at, follow: false });
        },
    },
    Tool {
        key: "launch-word-study",
        title: "Word Study",
        desc: "Frequency, keyness, and Strong’s breakdown for any range",
        glyph: &icons::WORD_STUDY,
        action: |s| {
            let at = s.active_ref();
            s.open_in_current_or_new_tab(TabKind::WordStudy {
                range: VerseRange::chapter(at.book, at.chapter),
                follow: false,
            });
        },
    },
    Tool {
        key: "launch-bookmarks",
        title: "Bookmarks & Notes",
        desc: "Saved verses and notes, exportable to Markdown",
        glyph: &icons::BOOKMARK,
        action: |s| s.open_in_current_or_new_tab(TabKind::Bookmarks),
    },
];

/// Library groups in display order: (label, module kind, icon).
const LIBRARY_GROUPS: &[(&str, &str, &rune::Icon)] = &[
    ("Lexicons", "lexicon", &icons::WORD_STUDY),
    ("Dictionaries", "dictionary", &icons::BOOK),
    ("Topics & Devotionals", "topic", &icons::LIBRARY),
];

pub fn render_blank_launcher(s: &AppState, palette: &Palette) -> El {
    let sc = s.ui_scale();
    let px = |v: f32| (v * sc).round();

    let header = col()
        .w_full()
        .gap(px(6.0))
        .child(
            text("New tab")
                .font(rich_text::serif_display(s.config.font_size, 1.55, 500.0))
                .color(palette.fg()),
        )
        .child(
            text("Pick up where you left off, or open a study tool.")
                .font(ui_text(s, 13.5, 400.0))
                .color(palette.muted_color()),
        );

    let mut tools = row().w_full().gap(px(10.0)).flex_wrap();
    for tool in TOOLS {
        tools = tools.child(tool_card(s, tool, palette));
    }

    let mut inner = col()
        .w_full()
        .max_w(px(LAUNCHER_MAX_W))
        .gap(px(28.0))
        .child(header)
        .child(continue_card(s, palette))
        .child(section(s, "Study tools", tools, palette));

    for &(label, kind, glyph) in LIBRARY_GROUPS {
        if let Some(list) = library_group(s, kind, glyph, palette) {
            inner = inner.child(section(s, label, list, palette));
        }
    }

    inner = inner.child(shortcut_hint(s, palette));

    col()
        .key("blank-launcher")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .w_full()
                .justify_center()
                .px(px(24.0))
                .pt(px(40.0))
                .pb(px(56.0))
                .child(inner),
        )
}

/// Eyebrow label over a block of launcher content.
fn section(s: &AppState, label: &str, body: El, palette: &Palette) -> El {
    col()
        .w_full()
        .gap((10.0 * s.ui_scale()).round())
        .child(eyebrow(s, label, palette))
        .child(body)
}

/// Hero card that reopens the last-read passage, quoting the verse in the book face.
fn continue_card(s: &AppState, palette: &Palette) -> El {
    let sc = s.ui_scale();
    let px = |v: f32| (v * sc).round();
    let at = s.active_ref();
    let reference = nav::format_ref(&s.books, at);
    let chapter = nav::format_chapter(&s.books, at.book, at.chapter);
    let quote = s
        .db
        .as_deref()
        .map(|c| user_db::verse_quote(c, at.book, at.chapter, at.verse))
        .unwrap_or_default();

    let mut body = col()
        .w_full()
        .gap(px(12.0))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(px(12.0))
                .child(eyebrow(s, "Continue reading", palette))
                .child(
                    text(reference)
                        .font(ui_text(s, 12.5, 600.0))
                        .color(palette.accent_color()),
                ),
        );
    if !quote.is_empty() {
        let size = (rich_text::reading_px(s.config.font_size) * 1.08).round();
        body = body.child(
            text(format!("“{}”", quote.trim()))
                .w_full()
                .wrap()
                .max_lines(3)
                .font(
                    rune::tok::TextStyle::new(size, 400.0)
                        .family(rich_text::SERIF_FAMILY)
                        .features(rich_text::PROSE_FEATURES)
                        .italic()
                        .lh((size * 1.5).round()),
                )
                .color(palette.fg()),
        );
    }
    body = body.child(
        row()
            .gap(px(8.0))
            .center_y()
            .pt(px(4.0))
            .child(icon(&icons::BOOK, px(16.0)).color(palette.accent_color()))
            .child(
                text(format!("Open {chapter}"))
                    .font(ui_text(s, 13.5, 600.0))
                    .color(palette.accent_color()),
            )
            .child(icon(&icons::CHEVRON_RIGHT, px(14.0)).color(palette.accent_color())),
    );

    row()
        .key("launch-bible")
        .w_full()
        .radius(px(14.0))
        .fill(palette.elevated_color())
        .border(1.0, palette.border_color())
        .shadow(px(2.0), px(12.0), palette.shadow_color())
        .hover_fill(palette.hover_color())
        .on_press(|s: &mut AppState| {
            let at = s.active_ref();
            s.open_in_current_or_new_tab(TabKind::Passage { at });
        })
        .child(col().grow(1.0).min_w(0.0).px(px(24.0)).py(px(22.0)).child(body))
}

/// Wrapping card for one study tool: icon tile over title and one-line description.
fn tool_card(s: &AppState, tool: &Tool, palette: &Palette) -> El {
    let sc = s.ui_scale();
    let px = |v: f32| (v * sc).round();
    let action = tool.action;
    col()
        .key(tool.key)
        .w(px(CELL_BASIS))
        .grow(1.0)
        .min_w(px(CELL_BASIS))
        .padding(px(16.0))
        .gap(px(10.0))
        .radius(px(12.0))
        .fill(palette.elevated_color())
        .border(1.0, palette.border_color())
        .hover_fill(palette.hover_color())
        .on_press(action)
        .child(
            el().size(px(34.0), px(34.0))
                .center()
                .radius(px(9.0))
                .fill(palette.word_study_bg())
                .child(icon(tool.glyph, px(18.0)).color(palette.accent_color())),
        )
        .child(
            col()
                .w_full()
                .gap(px(3.0))
                .child(
                    text(tool.title)
                        .font(ui_text(s, 14.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    text(tool.desc)
                        .w_full()
                        .wrap()
                        .font(ui_text(s, 12.5, 400.0).lh(px(18.0)))
                        .color(palette.muted_color()),
                ),
        )
}

/// One panel listing every library module of `kind`, two columns when there is room.
fn library_group(s: &AppState, kind: &str, glyph: &'static rune::Icon, palette: &Palette) -> Option<El> {
    let sc = s.ui_scale();
    let px = |v: f32| (v * sc).round();
    let mods: Vec<_> = s.dict_modules.iter().filter(|m| m.kind == kind).collect();
    if mods.is_empty() {
        return None;
    }
    let mut list = row().w_full().gap(px(2.0)).flex_wrap();
    for m in mods {
        let mod_id = m.id.clone();
        list = list.child(
            row()
                .key(format!("launch-lib-{mod_id}"))
                .w(px(CELL_BASIS))
                .grow(1.0)
                .min_w(px(CELL_BASIS))
                .px(px(10.0))
                .py(px(8.0))
                .gap(px(10.0))
                .center_y()
                .radius(px(8.0))
                .hover_fill(palette.hover_color())
                .on_press(move |s: &mut AppState| {
                    s.open_in_current_or_new_tab(TabKind::Library {
                        module: mod_id.clone(),
                        headword: None,
                    });
                })
                .child(icon(glyph, px(15.0)).color(palette.muted_color()))
                .child(
                    text(m.title.clone())
                        .font(ui_text(s, 13.0, 500.0))
                        .color(palette.fg())
                        .truncate(),
                ),
        );
    }
    Some(
        col()
            .w_full()
            .padding(px(6.0))
            .radius(px(12.0))
            .fill(palette.elevated_color())
            .border(1.0, palette.border_color())
            .child(list),
    )
}

/// Quiet footer pointing at the keyboard routes into the same places.
fn shortcut_hint(s: &AppState, palette: &Palette) -> El {
    let sc = s.ui_scale();
    let px = |v: f32| (v * sc).round();
    let kbd = |label: &str| {
        el().px(px(6.0))
            .py(px(2.0))
            .radius(px(5.0))
            .border(1.0, palette.border_color())
            .child(
                text(label.to_owned())
                    .font(ui_text(s, 11.5, 600.0))
                    .color(palette.muted_color()),
            )
    };
    let label = |t: &str| {
        text(t.to_owned())
            .font(ui_text(s, 12.5, 400.0))
            .color(palette.dim_color())
    };
    row()
        .w_full()
        .justify_center()
        .center_y()
        .flex_wrap()
        .gap(px(6.0))
        .child(kbd(&shortcuts::primary_chord("L")))
        .child(label("go to a reference"))
        .child(el().w(px(10.0)))
        .child(kbd(&shortcuts::primary_chord("?")))
        .child(label("all shortcuts"))
}
