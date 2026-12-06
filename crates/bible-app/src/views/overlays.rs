//! Overlays, anchored movable callout popovers, dialogs, menus, and blank launcher.

use crate::icons;
use crate::nav::{self, Ref, VerseRange};
use crate::rich_text;
use crate::shortcuts;
use crate::state::{
    AppState, Overlay, TskPopoverState, WordLookupState, WordSourceKind, WsPickTarget,
};
use crate::theme::Palette;
use crate::user_db;
use crate::views::{h_rule, v_rule};
use crate::workspace::TabKind;
use bible_app_db as db;
use rune::tok::TextStyle;
use rune::{Color, El, PointerPress, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, TextInput};

pub fn render_blank_launcher(_s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let card = |key: &str,
                title: &str,
                desc: &str,
                icon: &'static rune::Icon,
                action: fn(&mut AppState)| {
        row()
            .key(key.to_owned())
            .w_full()
            .padding(14.0)
            .gap(12.0)
            .center_y()
            .radius(10.0)
            .fill(palette.elevated_color())
            .border(1.0, palette.border_color())
            .on_press(action)
            .child(
                el().size(28.0, 28.0).center().child(
                    IconButton::new(icon)
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .build(kit),
                ),
            )
            .child(
                col()
                    .gap(2.0)
                    .child(
                        text(title.to_owned())
                            .font(TextStyle::new(14.0, 600.0))
                            .color(palette.fg()),
                    )
                    .child(
                        text(desc.to_owned())
                            .font(TextStyle::new(12.5, 400.0))
                            .color(palette.muted_color()),
                    ),
            )
    };

    col()
        .key("blank-launcher")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .padding(32.0)
        .child(
            col()
                .w_full()
                .max_w(520.0)
                .gap(10.0)
                .child(
                    text("Open in this tab")
                        .font(TextStyle::new(22.0, 600.0).family(rich_text::SERIF_FAMILY))
                        .color(palette.fg()),
                )
                .child(
                    text("Choose a passage or study tool to get started.")
                        .font(TextStyle::new(13.5, 400.0))
                        .color(palette.muted_color()),
                )
                .child(el().h(6.0))
                .child(card(
                    "launch-bible",
                    "King James Bible",
                    "Read Scripture with Strong’s, Treasury, and commentary",
                    &icons::BOOK,
                    |s| {
                        let at = s.active_ref();
                        s.open_in_current_or_new_tab(TabKind::Passage { at });
                    },
                ))
                .child(card(
                    "launch-search",
                    "Search the Library",
                    "Full-text, Strong’s codes (H430), NEAR/N, and references",
                    &icons::SEARCH,
                    |s| s.open_in_current_or_new_tab(TabKind::Search),
                ))
                .child(card(
                    "launch-library",
                    "Dictionaries & Topics",
                    "BDB, Thayer, Webster 1828, Easton, Smith, Nave, Spurgeon",
                    &icons::LIBRARY,
                    |s| {
                        let m = s
                            .dict_modules
                            .first()
                            .map(|m| m.id.clone())
                            .unwrap_or_default();
                        s.open_in_current_or_new_tab(TabKind::Library {
                            module: m,
                            headword: None,
                        });
                    },
                ))
                .child(card(
                    "launch-mhc",
                    "Matthew Henry’s Commentary",
                    "Whole-Bible commentary linked to every verse",
                    &icons::BOOK,
                    |s| {
                        let at = s.active_ref();
                        s.open_in_current_or_new_tab(TabKind::Mhc { at, follow: false });
                    },
                ))
                .child(card(
                    "launch-word-study",
                    "Word Study",
                    "Frequency, keyness, and Strong’s breakdown for any range",
                    &icons::WORD_STUDY,
                    |s| {
                        let at = s.active_ref();
                        s.open_in_current_or_new_tab(TabKind::WordStudy {
                            range: VerseRange::chapter(at.book, at.chapter),
                            follow: false,
                        });
                    },
                ))
                .child(card(
                    "launch-bookmarks",
                    "Bookmarks & Notes",
                    "Review saved verses, notes, and export to Markdown",
                    &icons::BOOKMARK,
                    |s| s.open_in_current_or_new_tab(TabKind::Bookmarks),
                )),
        )
}

/// Compute clamped `(x, y)` for a floating callout anchored to `rect` + user drag offset.
fn anchored_pos(
    s: &AppState,
    rect: Option<[f32; 4]>,
    card_w: f32,
    card_h: f32,
) -> (f32, f32) {
    let win_w = s.window_width.max(800.0);
    let win_h = s.window_height.max(600.0);
    let (base_x, base_y) = if let Some([rx, ry, _rw, rh]) = rect {
        let below = ry + rh + 8.0;
        let y = if below + card_h <= win_h - 12.0 {
            below
        } else {
            (ry - card_h - 8.0).max(52.0)
        };
        (rx, y)
    } else {
        ((win_w - card_w) * 0.5, 110.0)
    };
    let x = (base_x + s.popover_drag[0]).clamp(12.0, (win_w - card_w - 12.0).max(12.0));
    let y = (base_y + s.popover_drag[1]).clamp(48.0, (win_h - card_h - 12.0).max(48.0));
    (x, y)
}

pub fn render_overlay(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    // Non-modal floating callouts & menus: transparent click-outside backdrop so the chapter
    // remains clearly readable behind them, and positioned near their trigger/anchor.
    let (content, is_modal) = match &s.overlay {
        Overlay::None => return el(),
        Overlay::WordLookup(wl) => {
            let (x, y) = anchored_pos(s, wl.rect, 620.0, 420.0);
            (
                render_word_lookup(s, wl, palette, kit).absolute(x, y),
                false,
            )
        }
        Overlay::TskPopover(tsk) => {
            let (x, y) = anchored_pos(s, tsk.rect, 560.0, 360.0);
            (render_tsk_popover(s, tsk, palette, kit).absolute(x, y), false)
        }
        Overlay::TranslatorNote {
            verse,
            text: body,
            rect,
        } => {
            let (x, y) = anchored_pos(s, *rect, 400.0, 180.0);
            (
                render_translator_note(*verse, body, palette, kit).absolute(x, y),
                false,
            )
        }
        Overlay::VerseMenu {
            at,
            has_mhc,
            has_tsk,
            bookmarked,
            has_note,
            highlight,
            pos,
        } => {
            let (x, y) = anchored_pos(s, Some([pos[0], pos[1], 1.0, 1.0]), 300.0, 380.0);
            (
                render_verse_menu(
                    s,
                    *at,
                    *has_mhc,
                    *has_tsk,
                    *bookmarked,
                    *has_note,
                    highlight.as_deref(),
                    palette,
                    kit,
                )
                .absolute(x, y),
                false,
            )
        }
        Overlay::CiteMenu { at, pos } => {
            let (x, y) = anchored_pos(s, Some([pos[0], pos[1], 1.0, 1.0]), 240.0, 190.0);
            (render_cite_menu(s, *at, palette, kit).absolute(x, y), false)
        }
        Overlay::AppMenu => {
            let x = (s.window_width - 310.0).max(16.0);
            (render_app_menu(s, palette, kit).absolute(x, 48.0), false)
        }
        Overlay::StudyMenu => {
            let x = (s.window_width - 310.0).max(16.0);
            (render_app_menu(s, palette, kit).absolute(x, 48.0), false)
        }
        Overlay::BookPicker { filter, for_guest } => (
            render_book_picker(s, filter, *for_guest, palette, kit),
            true,
        ),
        Overlay::ChapterPicker { book, for_guest } => {
            (render_chapter_picker(s, *book, *for_guest, palette, kit), true)
        }
        Overlay::GotoDialog { input } => (render_goto_dialog(s, input, palette, kit), true),
        Overlay::ShortcutsDialog => (render_shortcuts_dialog(palette, kit), true),
        Overlay::WordStudyRangePicker { target, for_guest } => (
            render_ws_range_picker(s, *target, *for_guest, palette, kit),
            true,
        ),
        Overlay::LibraryModulePicker { for_guest } => {
            (render_library_module_picker(s, *for_guest, palette, kit), true)
        }
    };

    let backdrop_alpha = if is_modal {
        if palette.dark { 0.45 } else { 0.22 }
    } else {
        0.0
    };

    let backdrop = el()
        .key("overlay-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: backdrop_alpha,
        })
        .on_press(|s: &mut AppState| s.close_overlay());

    let mut layer = col()
        .key("overlay-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full();
    if is_modal {
        layer = layer.center();
    }
    layer.child(backdrop).child(content)
}

fn dialog_card(key: &str, width: f32, max_h: f32, palette: &Palette) -> El {
    col()
        .key(key.to_owned())
        .w(width)
        .max_h(max_h)
        .radius(12.0)
        .fill(palette.elevated_color())
        .border(1.0, palette.border_color())
        .on_press(|_: &mut AppState| {})
}

fn draggable_header(title: String, palette: &Palette, kit: &Kit) -> El {
    row()
        .w_full()
        .px(14.0)
        .py(9.0)
        .justify_between()
        .center_y()
        .fill(palette.header_color())
        .on_drag(|s: &mut AppState, drag, _: &mut Tx| {
            s.popover_drag[0] += drag.dx;
            s.popover_drag[1] += drag.dy;
        })
        .child(
            text(title)
                .font(TextStyle::new(13.5, 600.0))
                .color(palette.fg())
                .truncate(),
        )
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Mini)
                .on_press(|s: &mut AppState| s.close_overlay())
                .build(kit),
        )
}

fn render_book_picker(
    s: &AppState,
    filter: &TextEdit,
    for_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let q = filter.text.trim().to_lowercase();
    let input = TextInput::new(filter)
        .placeholder("Filter books…")
        .width(None)
        .on_edit(|s: &mut AppState| match &mut s.overlay {
            Overlay::BookPicker { filter, .. } => filter,
            _ => unreachable!(),
        })
        .build(kit)
        .key("book-filter");

    let mut list = col()
        .key("book-picker-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .padding(8.0)
        .scroll(ScrollSpec::default());

    for b in &s.books {
        if !q.is_empty()
            && !b.name.to_lowercase().contains(&q)
            && !b.abbrev.to_lowercase().contains(&q)
        {
            continue;
        }
        let book_id = b.id;
        list = list.child(
            row()
                .key(format!("pick-book-{book_id}"))
                .w_full()
                .px(10.0)
                .py(7.0)
                .radius(6.0)
                .justify_between()
                .on_press(move |s: &mut AppState| {
                    s.overlay = Overlay::ChapterPicker {
                        book: book_id,
                        for_guest,
                    };
                })
                .child(
                    text(b.name.clone())
                        .font(TextStyle::new(13.5, 500.0))
                        .color(palette.fg()),
                )
                .child(
                    text(b.abbrev.clone())
                        .font(TextStyle::new(12.0, 400.0))
                        .color(palette.muted_color()),
                ),
        );
    }

    dialog_card("book-picker-dialog", 340.0, 480.0, palette)
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .child(
                    text("Choose a Book")
                        .font(TextStyle::new(14.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(h_rule(palette))
        .child(col().w_full().px(12.0).pt(10.0).child(input))
        .child(list)
}

fn render_chapter_picker(
    s: &AppState,
    book: u8,
    _for_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let book_name = s
        .books
        .iter()
        .find(|b| b.id == book)
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "Book".into());
    let max_ch = s
        .db
        .as_deref()
        .and_then(|conn| db::max_chapter(conn, book).ok())
        .unwrap_or(1)
        .max(1);

    let mut grid = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .padding(12.0)
        .scroll(ScrollSpec::default());

    let mut ch = 1u8;
    while ch <= max_ch {
        let mut r = row().gap(6.0);
        for _ in 0..7 {
            if ch > max_ch {
                break;
            }
            let c = ch;
            r = r.child(
                Button::new(c.to_string())
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut AppState| {
                        s.navigate_to(
                            Ref {
                                book,
                                chapter: c,
                                verse: 1,
                            },
                            true,
                        );
                    })
                    .build(kit)
                    .key(format!("pick-ch-{book}-{c}")),
            );
            ch = ch.saturating_add(1);
            if ch == 0 {
                break;
            }
        }
        grid = grid.child(r);
    }

    dialog_card("chapter-picker-dialog", 360.0, 440.0, palette)
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .child(
                    text(format!("{book_name} — Chapters"))
                        .font(TextStyle::new(14.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(h_rule(palette))
        .child(grid)
}

fn render_goto_dialog(
    s: &AppState,
    input: &TextEdit,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let parsed = nav::parse_ref(input.text.trim(), &s.books, s.active_ref());
    let hint = match parsed {
        Some(r) => format!("Jump to {}", nav::format_ref(&s.books, r)),
        None => "Type a reference like John 3:16, Ps 23, or 1 Cor 13:4".into(),
    };

    let field = TextInput::new(input)
        .placeholder("John 3:16")
        .width(None)
        .on_edit(|s: &mut AppState| match &mut s.overlay {
            Overlay::GotoDialog { input } => input,
            _ => unreachable!(),
        })
        .on_submit(|s: &mut AppState, _: &mut Tx| {
            let q = match &s.overlay {
                Overlay::GotoDialog { input } => input.text.trim().to_string(),
                _ => return,
            };
            if let Some(r) = nav::parse_ref(&q, &s.books, s.active_ref()) {
                s.navigate_to(r, true);
            }
        })
        .build(kit)
        .key("goto-input");

    dialog_card("goto-dialog", 420.0, 220.0, palette)
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Go to Reference")
                        .font(TextStyle::new(15.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(field)
        .child(
            text(hint)
                .font(TextStyle::new(12.5, 400.0))
                .color(palette.muted_color()),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    Button::new("Open beside")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .disabled(parsed.is_none())
                        .on_press(move |s: &mut AppState| {
                            if let Some(r) = parsed {
                                s.open_beside(TabKind::Passage { at: r });
                            }
                        })
                        .build(kit),
                )
                .child(
                    Button::new("Go")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .disabled(parsed.is_none())
                        .on_press(move |s: &mut AppState| {
                            if let Some(r) = parsed {
                                s.navigate_to(r, true);
                            }
                        })
                        .build(kit),
                ),
        )
}

fn render_shortcuts_dialog(palette: &Palette, kit: &Kit) -> El {
    let mut body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .padding(16.0)
        .scroll(ScrollSpec::default());

    for section in shortcuts::SECTIONS {
        let mut sec = col().w_full().gap(6.0).child(
            text(section.title)
                .font(TextStyle::new(12.0, 600.0))
                .color(palette.muted_color()),
        );
        for sc in section.shortcuts {
            let mut caps = row().gap(4.0).center_y();
            for k in sc.keys {
                caps = caps.child(
                    el().px(6.0)
                        .py(2.0)
                        .radius(4.0)
                        .fill(palette.header_color())
                        .border(1.0, palette.border_color())
                        .child(
                            text(*k)
                                .font(TextStyle::new(11.5, 600.0))
                                .color(palette.fg()),
                        ),
                );
            }
            sec = sec.child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .py(3.0)
                    .child(
                        text(sc.what)
                            .font(TextStyle::new(13.0, 400.0))
                            .color(palette.fg()),
                    )
                    .child(caps),
            );
        }
        body = body.child(sec);
    }

    dialog_card("shortcuts-dialog", 520.0, 560.0, palette)
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(12.0)
                .justify_between()
                .center_y()
                .child(
                    text("Keyboard Shortcuts")
                        .font(TextStyle::new(15.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(h_rule(palette))
        .child(body)
}

/// Complete main menu matching the original app: Text Size, Paragraphs, Study panes,
/// Marks, Export Markdown, Theme, and Keyboard Shortcuts.
fn render_app_menu(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let at = s.active_ref();
    let font_size = s.config.font_size;
    let paragraphs = s.config.paragraphs;
    let is_dark = palette.dark;

    dialog_card("app-menu-dialog", 290.0, 560.0, palette)
        .padding(12.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .px(6.0)
                .py(4.0)
                .justify_between()
                .center_y()
                .child(
                    text(format!("Text Size ({font_size} pt)"))
                        .font(TextStyle::new(13.0, 500.0))
                        .color(palette.fg()),
                )
                .child(
                    row()
                        .gap(4.0)
                        .child(
                            Button::new("−")
                                .variant(ButtonVariant::Neutral)
                                .control_size(ControlSize::Mini)
                                .on_press(|s: &mut AppState| s.change_font_size(false))
                                .build(kit)
                                .key("menu-font-dec"),
                        )
                        .child(
                            Button::new("+")
                                .variant(ButtonVariant::Neutral)
                                .control_size(ControlSize::Mini)
                                .on_press(|s: &mut AppState| s.change_font_size(true))
                                .build(kit)
                                .key("menu-font-inc"),
                        ),
                ),
        )
        .child(
            Button::new(if paragraphs {
                "✓ Paragraphs"
            } else {
                "Paragraphs (off · verse per block)"
            })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut AppState| s.toggle_paragraphs())
            .build(kit)
            .key("menu-toggle-para"),
        )
        .child(h_rule(palette))
        .child(
            Button::new("Matthew Henry’s Commentary")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| s.open_beside(TabKind::Mhc { at, follow: true }))
                .build(kit)
                .key("study-mhc"),
        )
        .child(
            Button::new("Treasury of Scripture Knowledge")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| s.open_beside(TabKind::Tsk { at, follow: true }))
                .build(kit)
                .key("study-tsk"),
        )
        .child(
            Button::new("Word Study")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    s.open_beside(TabKind::WordStudy {
                        range: VerseRange::chapter(at.book, at.chapter),
                        follow: true,
                    });
                })
                .build(kit)
                .key("study-word-study"),
        )
        .child(
            Button::new("Library (Dictionaries & Topics)")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    let m = s
                        .dict_modules
                        .first()
                        .map(|m| m.id.clone())
                        .unwrap_or_default();
                    s.open_beside(TabKind::Library {
                        module: m,
                        headword: None,
                    });
                })
                .build(kit)
                .key("study-library"),
        )
        .child(h_rule(palette))
        .child(
            Button::new("Bookmarks")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| s.new_tab(TabKind::Bookmarks))
                .build(kit)
                .key("study-bookmarks"),
        )
        .child(
            Button::new("Notes")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| s.new_tab(TabKind::Notes))
                .build(kit)
                .key("study-notes"),
        )
        .child(
            Button::new("Export Marks as Markdown")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                    if let Some(md) = s.export_marks_markdown() {
                        tx.copy(md);
                        s.set_toast("Copied Markdown export to clipboard");
                    } else {
                        s.set_toast("No marks to export");
                    }
                    s.close_overlay();
                })
                .build(kit),
        )
        .child(h_rule(palette))
        .child(
            Button::new(if is_dark {
                "Light Theme"
            } else {
                "Dark Theme"
            })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut AppState| {
                s.theme_override = Some(!is_dark);
            })
            .build(kit)
            .key("menu-toggle-theme"),
        )
        .child(
            Button::new("Reset Column Width")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    s.set_column_width(0);
                    s.close_overlay();
                })
                .build(kit),
        )
        .child(
            Button::new("Keyboard Shortcuts")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    s.overlay = Overlay::ShortcutsDialog;
                })
                .build(kit)
                .key("menu-shortcuts"),
        )
}

fn render_word_lookup(
    s: &AppState,
    wl: &WordLookupState,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let mut sidebar = col()
        .w(156.0)
        .h_full()
        .gap(4.0)
        .padding(8.0)
        .fill(palette.header_color());

    for (idx, src) in wl.sources.iter().enumerate() {
        let active = idx == wl.active_source;
        sidebar = sidebar.child(
            row()
                .key(format!("wl-src-{idx}"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(6.0)
                .fill(if active {
                    palette.elevated_color()
                } else {
                    palette.header_color()
                })
                .on_press(move |s: &mut AppState| {
                    if let Overlay::WordLookup(w) = &mut s.overlay {
                        w.active_source = idx;
                    }
                })
                .child(
                    text(src.label.clone())
                        .font(TextStyle::new(12.5, if active { 600.0 } else { 400.0 }))
                        .color(if active {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        })
                        .truncate(),
                ),
        );
    }

    let mut article = col()
        .key("wl-article")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .padding(14.0)
        .gap(12.0)
        .scroll(ScrollSpec::default());

    if let Some(src) = wl.sources.get(wl.active_source) {
        match &src.kind {
            WordSourceKind::Strongs { defs, counts } => {
                for (i, def) in defs.iter().enumerate() {
                    let code = db::strongs_code(def);
                    let count = counts.get(i).copied().unwrap_or(0);
                    let code_for_btn = code.clone();
                    article = article.child(
                        col()
                            .w_full()
                            .gap(6.0)
                            .pb(10.0)
                            .child(
                                row()
                                    .w_full()
                                    .justify_between()
                                    .center_y()
                                    .child(
                                        row()
                                            .gap(8.0)
                                            .center_y()
                                            .child(
                                                text(code)
                                                    .font(TextStyle::new(14.0, 700.0))
                                                    .color(palette.accent_color()),
                                            )
                                            .child(
                                                text(def.lemma.clone())
                                                    .font(TextStyle::new(15.0, 600.0))
                                                    .color(palette.fg()),
                                            )
                                            .child(
                                                text(def.pronunciation.clone())
                                                    .font(TextStyle::new(12.5, 400.0).italic())
                                                    .color(palette.muted_color()),
                                            ),
                                    )
                                    .child(
                                        Button::new(format!("See all ({count})"))
                                            .variant(ButtonVariant::Neutral)
                                            .control_size(ControlSize::Mini)
                                            .on_press(move |s: &mut AppState| {
                                                s.open_search_with_query(&code_for_btn, true);
                                            })
                                            .build(kit)
                                            .key(format!("wl-see-all-{i}")),
                                    ),
                            )
                            .child(rich_text::render_cited_text(
                                &format!("wl-strongs-def-{i}"),
                                &def.definition,
                                &s.books,
                                s.config.font_size,
                                palette,
                                false,
                                handle_cite_click,
                                handle_cite_secondary,
                            ))
                            .child(h_rule(palette)),
                    );
                }
            }
            WordSourceKind::Lexicon { entries } => {
                for (i, entry) in entries.iter().enumerate() {
                    article = article.child(
                        col()
                            .w_full()
                            .gap(6.0)
                            .child(
                                text(entry.headword.clone())
                                    .font(TextStyle::new(14.5, 600.0))
                                    .color(palette.fg()),
                            )
                            .child(rich_text::render_cited_text(
                                &format!("wl-lex-{i}"),
                                &entry.text,
                                &s.books,
                                s.config.font_size,
                                palette,
                                false,
                                handle_cite_click,
                                handle_cite_secondary,
                            )),
                    );
                }
            }
            WordSourceKind::Dict { entry } => {
                article = article
                    .child(
                        text(entry.headword.clone())
                            .font(TextStyle::new(15.0, 600.0))
                            .color(palette.fg()),
                    )
                    .child(rich_text::render_cited_text(
                        "wl-dict-body",
                        &entry.text,
                        &s.books,
                        s.config.font_size,
                        palette,
                        true,
                        handle_cite_click,
                        handle_cite_secondary,
                    ));
            }
        }
    }

    dialog_card("word-lookup-popover", 620.0, 420.0, palette)
        .child(draggable_header(format!("Word Lookup · {}", wl.word), palette, kit))
        .child(h_rule(palette))
        .child(
            row()
                .w_full()
                .h(365.0)
                .child(sidebar)
                .child(v_rule(palette))
                .child(article),
        )
}

fn render_tsk_popover(
    s: &AppState,
    tsk: &TskPopoverState,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let mut refs_col = col()
        .w(170.0)
        .h_full()
        .gap(2.0)
        .padding(8.0)
        .fill(palette.header_color())
        .scroll(ScrollSpec::default());

    for (idx, r) in tsk.dests.iter().enumerate() {
        let active = idx == tsk.selected;
        let label = nav::format_ref(&s.books, *r);
        refs_col = refs_col.child(
            row()
                .key(format!("tsk-ref-{idx}"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(6.0)
                .fill(if active {
                    palette.elevated_color()
                } else {
                    palette.header_color()
                })
                .on_press(move |s: &mut AppState| s.select_tsk_dest(idx))
                .child(
                    text(label)
                        .font(TextStyle::new(12.5, if active { 600.0 } else { 400.0 }))
                        .color(if active {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        }),
                ),
        );
    }

    let preview_ref = tsk.preview_ref;
    let preview_title = preview_ref
        .map(|r| nav::format_ref(&s.books, r))
        .unwrap_or_default();

    let preview_col = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .padding(14.0)
        .gap(12.0)
        .child(
            text(preview_title)
                .font(TextStyle::new(14.5, 600.0))
                .color(palette.accent_color()),
        )
        .child(
            text(tsk.preview_text.clone())
                .w_full()
                .wrap()
                .font(rich_text::serif_style(s.config.font_size))
                .color(palette.fg())
                .selectable(true),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Go to verse")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .disabled(preview_ref.is_none())
                        .on_press(move |s: &mut AppState| {
                            if let Some(r) = preview_ref {
                                s.navigate_to(r, true);
                            }
                        })
                        .build(kit),
                )
                .child(
                    Button::new("Open beside")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .disabled(preview_ref.is_none())
                        .on_press(move |s: &mut AppState| {
                            if let Some(r) = preview_ref {
                                s.open_beside(TabKind::Passage { at: r });
                            }
                        })
                        .build(kit),
                ),
        );

    dialog_card("tsk-popover", 560.0, 360.0, palette)
        .child(draggable_header(
            format!("Treasury ({}) · {}", tsk.letter, tsk.heading),
            palette,
            kit,
        ))
        .child(h_rule(palette))
        .child(
            row()
                .w_full()
                .h(305.0)
                .child(refs_col)
                .child(v_rule(palette))
                .child(preview_col),
        )
}

fn render_translator_note(verse: u8, body: &str, palette: &Palette, kit: &Kit) -> El {
    dialog_card("translator-note-popover", 400.0, 220.0, palette)
        .child(draggable_header(format!("Translator Note · v. {verse}"), palette, kit))
        .child(h_rule(palette))
        .child(
            col().padding(14.0).child(
                text(body.to_owned())
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(13.5, 400.0).lh(20.0))
                    .color(palette.fg())
                    .selectable(true),
            ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_verse_menu(
    s: &AppState,
    at: Ref,
    has_mhc: bool,
    has_tsk: bool,
    bookmarked: bool,
    has_note: bool,
    highlight: Option<&str>,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let title = nav::format_ref(&s.books, at);
    let mut swatches = row().gap(6.0).center_y();
    for &color in user_db::HIGHLIGHT_COLORS {
        let active = highlight == Some(color);
        let c_str = color.to_string();
        swatches = swatches.child(
            Button::new(color)
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Neutral
                })
                .control_size(ControlSize::Mini)
                .on_press(move |s: &mut AppState| {
                    s.set_highlight(at, Some(&c_str));
                    s.close_overlay();
                })
                .build(kit),
        );
    }
    if highlight.is_some() {
        swatches = swatches.child(
            Button::new("Clear")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Mini)
                .on_press(move |s: &mut AppState| {
                    s.set_highlight(at, None);
                    s.close_overlay();
                })
                .build(kit),
        );
    }

    let mut body = col()
        .padding(12.0)
        .gap(6.0)
        .child(
            Button::new("Copy verse with citation")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(&icons::COPY)
                .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                    if let Some(txt) = s.copy_verse_citation(at) {
                        tx.copy(txt);
                        s.set_toast(format!("Copied {}", nav::format_ref(&s.books, at)));
                    }
                    s.close_overlay();
                })
                .build(kit),
        )
        .child(
            Button::new(if bookmarked {
                "Remove bookmark"
            } else {
                "Bookmark verse"
            })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(&icons::BOOKMARK)
            .on_press(move |s: &mut AppState| {
                s.toggle_bookmark(at);
                s.close_overlay();
            })
            .build(kit),
        )
        .child(
            Button::new(if has_note { "Edit note" } else { "Add note" })
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(&icons::NOTE)
                .on_press(move |s: &mut AppState| {
                    s.open_note_for(at);
                })
                .build(kit),
        )
        .child(h_rule(palette))
        .child(
            col()
                .gap(4.0)
                .px(4.0)
                .child(
                    text("Highlight")
                        .font(TextStyle::new(11.5, 600.0))
                        .color(palette.muted_color()),
                )
                .child(swatches),
        )
        .child(h_rule(palette));

    if has_mhc {
        body = body.child(
            Button::new("Matthew Henry’s Commentary")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    s.open_beside(TabKind::Mhc { at, follow: true });
                })
                .build(kit),
        );
    }
    if has_tsk {
        body = body.child(
            Button::new("Treasury of Scripture Knowledge")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    s.open_beside(TabKind::Tsk { at, follow: true });
                })
                .build(kit),
        );
    }
    body = body.child(
        Button::new("Word Study (this chapter)")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut AppState| {
                s.open_beside(TabKind::WordStudy {
                    range: VerseRange::chapter(at.book, at.chapter),
                    follow: true,
                });
            })
            .build(kit),
    );

    dialog_card("verse-menu", 300.0, 420.0, palette)
        .child(draggable_header(title, palette, kit))
        .child(h_rule(palette))
        .child(body)
}

fn render_cite_menu(s: &AppState, at: Ref, palette: &Palette, kit: &Kit) -> El {
    let title = nav::format_ref(&s.books, at);
    dialog_card("cite-menu", 240.0, 210.0, palette)
        .child(draggable_header(title, palette, kit))
        .child(h_rule(palette))
        .child(
            col()
                .padding(10.0)
                .gap(6.0)
                .child(
                    Button::new("Open here")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| s.navigate_to(at, true))
                        .build(kit),
                )
                .child(
                    Button::new("Open beside")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| s.open_beside(TabKind::Passage { at }))
                        .build(kit),
                )
                .child(
                    Button::new("Open in new tab")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| s.new_tab(TabKind::Passage { at }))
                        .build(kit),
                ),
        )
}

fn render_ws_range_picker(
    s: &AppState,
    target: WsPickTarget,
    for_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let cur_range = {
        let tab = if for_guest {
            s.current_tab().guest.as_deref()
        } else {
            Some(s.current_tab())
        };
        match tab.map(|t| &t.kind) {
            Some(TabKind::WordStudy { range, .. }) => *range,
            _ => VerseRange::chapter(1, 1),
        }
    };

    let title = match target {
        WsPickTarget::FromBook => "From — Book",
        WsPickTarget::FromChapter => "From — Chapter",
        WsPickTarget::FromVerse => "From — Verse",
        WsPickTarget::ToBook => "To — Book",
        WsPickTarget::ToChapter => "To — Chapter",
        WsPickTarget::ToVerse => "To — Verse",
    };

    let mut body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(4.0)
        .padding(10.0)
        .scroll(ScrollSpec::default());

    match target {
        WsPickTarget::FromBook | WsPickTarget::ToBook => {
            for b in &s.books {
                let id = b.id;
                body = body.child(
                    row()
                        .key(format!("ws-book-{id}"))
                        .w_full()
                        .px(10.0)
                        .py(6.0)
                        .radius(6.0)
                        .on_press(move |s: &mut AppState| {
                            s.apply_ws_pick(target, id, for_guest);
                        })
                        .child(
                            text(b.name.clone())
                                .font(TextStyle::new(13.0, 500.0))
                                .color(palette.fg()),
                        ),
                );
            }
        }
        WsPickTarget::FromChapter | WsPickTarget::ToChapter => {
            let book = if target == WsPickTarget::FromChapter {
                cur_range.from.book
            } else {
                cur_range.to.book
            };
            let max_ch = s
                .db
                .as_deref()
                .and_then(|c| db::max_chapter(c, book).ok())
                .unwrap_or(1)
                .max(1);
            let mut n = 1u8;
            while n <= max_ch {
                let mut r = row().gap(6.0);
                for _ in 0..7 {
                    if n > max_ch {
                        break;
                    }
                    let val = n;
                    r = r.child(
                        Button::new(val.to_string())
                            .variant(ButtonVariant::Neutral)
                            .control_size(ControlSize::Small)
                            .on_press(move |s: &mut AppState| {
                                s.apply_ws_pick(target, val, for_guest);
                            })
                            .build(kit),
                    );
                    n = n.saturating_add(1);
                    if n == 0 {
                        break;
                    }
                }
                body = body.child(r);
            }
        }
        WsPickTarget::FromVerse | WsPickTarget::ToVerse => {
            let (book, ch) = if target == WsPickTarget::FromVerse {
                (cur_range.from.book, cur_range.from.chapter)
            } else {
                (cur_range.to.book, cur_range.to.chapter)
            };
            let max_v = s
                .db
                .as_deref()
                .and_then(|c| db::max_verse(c, book, ch).ok())
                .unwrap_or(1)
                .max(1);
            let mut n = 1u8;
            while n <= max_v {
                let mut r = row().gap(6.0);
                for _ in 0..7 {
                    if n > max_v {
                        break;
                    }
                    let val = n;
                    r = r.child(
                        Button::new(val.to_string())
                            .variant(ButtonVariant::Neutral)
                            .control_size(ControlSize::Small)
                            .on_press(move |s: &mut AppState| {
                                s.apply_ws_pick(target, val, for_guest);
                            })
                            .build(kit),
                    );
                    n = n.saturating_add(1);
                    if n == 0 {
                        break;
                    }
                }
                body = body.child(r);
            }
        }
    }

    dialog_card("ws-range-picker", 350.0, 440.0, palette)
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .child(
                    text(title)
                        .font(TextStyle::new(14.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(h_rule(palette))
        .child(body)
}

fn render_library_module_picker(
    s: &AppState,
    for_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let mut list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .padding(8.0)
        .scroll(ScrollSpec::default());

    for m in &s.dict_modules {
        let mod_id = m.id.clone();
        list = list.child(
            row()
                .key(format!("pick-lib-mod-{mod_id}"))
                .w_full()
                .px(10.0)
                .py(8.0)
                .radius(6.0)
                .on_press(move |s: &mut AppState| {
                    s.select_library_module(&mod_id, for_guest);
                    s.close_overlay();
                })
                .child(
                    text(m.title.clone())
                        .font(TextStyle::new(13.5, 500.0))
                        .color(palette.fg()),
                ),
        );
    }

    dialog_card("lib-mod-picker", 340.0, 460.0, palette)
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .child(
                    text("Choose Library Work")
                        .font(TextStyle::new(14.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(h_rule(palette))
        .child(list)
}

pub fn parse_cite_id(id: &str) -> Option<Ref> {
    let rest = id.strip_prefix("cite:")?;
    let mut parts = rest.split(':');
    let book: u8 = parts.next()?.parse().ok()?;
    let chapter: u8 = parts.next()?.parse().ok()?;
    let verse: u8 = parts.next()?.parse().ok()?;
    Some(Ref {
        book,
        chapter,
        verse,
    })
}

pub fn handle_cite_click(s: &mut AppState, id: &str, _tx: &mut Tx) {
    if let Some(at) = parse_cite_id(id) {
        if s.current_tab().kind.is_passage() {
            s.navigate_to(at, true);
        } else {
            s.open_beside(TabKind::Passage { at });
        }
    }
}

pub fn handle_cite_secondary(s: &mut AppState, id: &str, press: PointerPress, _tx: &mut Tx) {
    if let Some(at) = parse_cite_id(id) {
        s.popover_drag = [0.0, 0.0];
        s.overlay = Overlay::CiteMenu {
            at,
            pos: [press.x, press.y],
        };
    }
}
