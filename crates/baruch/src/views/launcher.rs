//! New-tab launcher: Book and Chapter dropdowns with an Open button that fills this
//! tab with the passage, a card of study tools, then grouped library cards.

use crate::icons;
use crate::nav::VerseRange;
use crate::rich_text;
use crate::shortcuts;
use crate::state::AppState;
use crate::theme::Palette;
use crate::views::passage::book_chapter_pickers;
use crate::views::{eyebrow, ui_text};
use crate::workspace::TabKind;
use rune::{El, ScrollSpec, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

/// Widest the launcher column grows; it stays centered in wider windows.
const LAUNCHER_MAX_W: f32 = 660.0;
/// Flex basis for library list cells: two per row at full width, one when narrow.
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
        desc: "Word counts, distinctiveness, and Strong’s breakdown for any range",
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
        key: "launch-structure",
        title: "Passage Structure",
        desc: "Lay out a chapter clause by clause: indent, label, and export",
        glyph: &icons::MENU,
        action: |s| {
            let at = s.active_ref();
            s.open_in_current_or_new_tab(TabKind::Structure { at });
        },
    },
    Tool {
        key: "launch-bookmarks",
        title: "Bookmarks",
        desc: "Saved verses, exportable to Markdown",
        glyph: &icons::BOOKMARK,
        action: |s| s.open_in_current_or_new_tab(TabKind::Bookmarks),
    },
    Tool {
        key: "launch-notes",
        title: "Notes",
        desc: "Verse study notes, exportable to Markdown",
        glyph: &icons::NOTE,
        action: |s| s.open_in_current_or_new_tab(TabKind::Notes),
    },
];

/// Library groups in display order: (label, module kind, icon).
const LIBRARY_GROUPS: &[(&str, &str, &rune::Icon)] = &[
    ("Lexicons", "lexicon", &icons::WORD_STUDY),
    ("Dictionaries", "dictionary", &icons::BOOK),
    ("Topics & Devotionals", "topic", &icons::LIBRARY),
];

pub fn render_blank_launcher(s: &AppState, palette: &Palette, kit: &Kit) -> El {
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
            text("Open a passage, study tool, or reference work.")
                .font(ui_text(s, 13.5, 400.0))
                .color(palette.muted_color()),
        );

    let tools = launcher_card(
        s,
        palette,
        TOOLS.iter().map(|tool| {
            let action = tool.action;
            card_item(s, palette, tool.key, tool.glyph, tool.title.to_owned())
                .help(tool.desc)
                .on_press(move |s: &mut AppState| action(s))
        }),
    );

    let mut inner = col()
        .w_full()
        .max_w(px(LAUNCHER_MAX_W))
        .gap(px(28.0))
        .child(header)
        .child(section(s, "Read", read_pickers(s, kit), palette))
        .child(section(s, "Study", tools, palette));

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

/// Book and chapter pickers (seeded with the last passage) plus an Open button that
/// fills this tab with the chosen chapter.
fn read_pickers(s: &AppState, kit: &Kit) -> El {
    let at = s.active_ref();
    let book_name = s
        .books
        .iter()
        .find(|b| b.id == at.book)
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "Genesis".into());
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .child(book_chapter_pickers(s, &book_name, at, false, ControlSize::Large, kit))
        .child(
            Button::new("Open")
                .icon(&icons::ARROW_RIGHT)
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Large)
                .help(format!("Read {book_name} {}", at.chapter))
                .on_press(|s: &mut AppState| s.open_launch_ref())
                .build(kit)
                .key("launch-open"),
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

/// One panel listing every library module of `kind`.
fn library_group(s: &AppState, kind: &str, glyph: &'static rune::Icon, palette: &Palette) -> Option<El> {
    let mods: Vec<_> = s.dict_modules.iter().filter(|m| m.kind == kind).collect();
    if mods.is_empty() {
        return None;
    }
    Some(launcher_card(
        s,
        palette,
        mods.into_iter().map(|m| {
            let mod_id = m.id.clone();
            card_item(s, palette, &format!("launch-lib-{mod_id}"), glyph, m.title.clone()).on_press(
                move |s: &mut AppState| {
                    s.open_in_current_or_new_tab(TabKind::Library {
                        module: mod_id.clone(),
                        headword: None,
                    });
                },
            )
        }),
    ))
}

/// Bordered panel of launcher items, two columns when there is room.
fn launcher_card(s: &AppState, palette: &Palette, items: impl IntoIterator<Item = El>) -> El {
    let px = |v: f32| (v * s.ui_scale()).round();
    let mut list = row().w_full().gap(px(2.0)).flex_wrap();
    for item in items {
        list = list.child(item);
    }
    col()
        .w_full()
        .padding(px(6.0))
        .radius(px(12.0))
        .fill(palette.elevated_color())
        .border(1.0, palette.border_color())
        .child(list)
}

/// One clickable icon + title cell inside a [`launcher_card`]; callers attach the action.
fn card_item(s: &AppState, palette: &Palette, key: &str, glyph: &'static rune::Icon, title: String) -> El {
    let px = |v: f32| (v * s.ui_scale()).round();
    row()
        .key(key.to_owned())
        .w(px(CELL_BASIS))
        .grow(1.0)
        .min_w(px(CELL_BASIS))
        .px(px(10.0))
        .py(px(8.0))
        .gap(px(10.0))
        .center_y()
        .radius(px(8.0))
        .hover_fill(palette.hover_color())
        .child(icon(glyph, px(15.0)).color(palette.muted_color()))
        .child(
            text(title)
                .font(ui_text(s, 13.0, 500.0))
                .color(palette.fg())
                .truncate(),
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
