//! Overlays, anchored movable callout popovers, dialogs, menus, and blank launcher.

use crate::analytics;
use crate::docs::{self, DocBlock};
use crate::icons;
use crate::nav::{self, Ref, VerseRange};
use crate::rich_text::{self, ThemedSelect};
use crate::shortcuts;
use crate::state::{
    self, AppState, Overlay, RefPart, ResourceMenu, TskPopoverState, WordLookupState,
    WordSourceKind, WordSourceTab, WsPickTarget,
};
use crate::theme::Palette;
use crate::updater::{self, UpdateStatus};
use crate::user_db::{self, ExportKinds};
use crate::views::{eyebrow, h_rule, ui_text, v_rule};
use crate::workspace::TabKind;
use baruch_db as db;
use rune::{Color, Cursor, El, Phase, PointerPress, ScrollSpec, TextEdit, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, Checkbox, ControlSize, IconButton, IconButtonVariant, Kit, TextInput,
};

/// Compute clamped `(x, y)` for a floating callout anchored to `rect` + user drag offset.
fn anchored_pos(
    s: &AppState,
    win_size: (f32, f32),
    rect: Option<[f32; 4]>,
    card_w: f32,
    card_h: f32,
) -> (f32, f32) {
    let (win_w, win_h) = win_size;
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

fn popup_size(
    s: &AppState,
    default_w: f32,
    default_h: f32,
    min_w: f32,
    min_h: f32,
    win_size: (f32, f32),
) -> (f32, f32) {
    let max_w = (win_size.0 - 24.0).max(min_w);
    let max_h = (win_size.1 - 60.0).max(min_h);
    let [w, h] = s.popover_size.unwrap_or([default_w, default_h]);
    (w.clamp(min_w, max_w), h.clamp(min_h, max_h))
}

fn resizable_popup(
    card: El,
    w: f32,
    h: f32,
    min_w: f32,
    min_h: f32,
    win_size: (f32, f32),
    shift_left_on_west: bool,
) -> El {
    let max_w = (win_size.0 - 24.0).max(min_w);
    let max_h = (win_size.1 - 60.0).max(min_h);
    let edge_h = (h - 14.0).max(8.0);
    let edge_w = (w - 14.0).max(8.0);

    let east = el()
        .key("popup-resize-e")
        .absolute(w - 6.0, 4.0)
        .w(6.0)
        .h(edge_h)
        .hit()
        .cursor(Cursor::ResizeEw)
        .on_drag(move |s: &mut AppState, drag, _: &mut Tx| match drag.phase {
            Phase::Down => s.drag_start_popover_size = [w, h],
            Phase::Move | Phase::Up => {
                let nw = (s.drag_start_popover_size[0] + drag.dx).clamp(min_w, max_w);
                let ch = s.popover_size.map_or(h, |p| p[1]);
                s.popover_size = Some([nw, ch]);
            }
        });

    let west = el()
        .key("popup-resize-w")
        .absolute(0.0, 4.0)
        .w(6.0)
        .h(edge_h)
        .hit()
        .cursor(Cursor::ResizeEw)
        .on_drag(move |s: &mut AppState, drag, _: &mut Tx| match drag.phase {
            Phase::Down => {
                s.drag_start_popover_size = [w, h];
                s.drag_start_popover = s.popover_drag;
            }
            Phase::Move | Phase::Up => {
                let start_w = s.drag_start_popover_size[0];
                let nw = (start_w - drag.dx).clamp(min_w, max_w);
                let ch = s.popover_size.map_or(h, |p| p[1]);
                s.popover_size = Some([nw, ch]);
                if shift_left_on_west {
                    s.popover_drag[0] = s.drag_start_popover[0] + (start_w - nw);
                }
            }
        });

    let south = el()
        .key("popup-resize-s")
        .absolute(6.0, h - 6.0)
        .w(edge_w)
        .h(6.0)
        .hit()
        .cursor(Cursor::ResizeNs)
        .on_drag(move |s: &mut AppState, drag, _: &mut Tx| match drag.phase {
            Phase::Down => s.drag_start_popover_size = [w, h],
            Phase::Move | Phase::Up => {
                let cw = s.popover_size.map_or(w, |p| p[0]);
                let nh = (s.drag_start_popover_size[1] + drag.dy).clamp(min_h, max_h);
                s.popover_size = Some([cw, nh]);
            }
        });

    let se = el()
        .key("popup-resize-se")
        .absolute(w - 12.0, h - 12.0)
        .w(12.0)
        .h(12.0)
        .hit()
        .cursor(Cursor::ResizeNwse)
        .on_drag(move |s: &mut AppState, drag, _: &mut Tx| match drag.phase {
            Phase::Down => s.drag_start_popover_size = [w, h],
            Phase::Move | Phase::Up => {
                let nw = (s.drag_start_popover_size[0] + drag.dx).clamp(min_w, max_w);
                let nh = (s.drag_start_popover_size[1] + drag.dy).clamp(min_h, max_h);
                s.popover_size = Some([nw, nh]);
            }
        });

    card.child(east).child(west).child(south).child(se)
}

pub fn render_overlay(
    s: &AppState,
    palette: &Palette,
    kit: &Kit,
    win_size: (f32, f32),
    picker_anchor: Option<[f32; 4]>,
) -> El {
    // Non-modal floating callouts & menus: transparent click-outside backdrop so the chapter
    // remains clearly readable behind them, and positioned near their trigger/anchor.
    let (content, is_modal) = match &s.overlay {
        Overlay::None => return el(),
        Overlay::WordLookup(wl) => {
            let (w, h) = popup_size(s, 620.0, 420.0, 380.0, 240.0, win_size);
            let (x, y) = anchored_pos(s, win_size, wl.rect, w, h);
            let card = render_word_lookup(s, wl, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 380.0, 240.0, win_size, true).absolute(x, y),
                false,
            )
        }
        Overlay::TskPopover(tsk) => {
            let (w, h) = popup_size(s, 560.0, 360.0, 340.0, 220.0, win_size);
            let (x, y) = anchored_pos(s, win_size, tsk.rect, w, h);
            let card = render_tsk_popover(s, tsk, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 340.0, 220.0, win_size, true).absolute(x, y),
                false,
            )
        }
        Overlay::TranslatorNote {
            verse,
            text: body,
            rect,
        } => {
            let (w, h) = popup_size(s, 400.0, 220.0, 260.0, 140.0, win_size);
            let (x, y) = anchored_pos(s, win_size, *rect, w, h);
            let card = render_translator_note(s, *verse, body, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 260.0, 140.0, win_size, true).absolute(x, y),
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
            highlight_spans,
            selection_highlighted,
            pos,
        } => {
            let vm_w = (300.0 * s.ui_scale()).max(300.0);
            let (w, h) = popup_size(s, vm_w, 400.0, 240.0, 200.0, win_size);
            let (x, y) = anchored_pos(s, win_size, Some([pos[0], pos[1], 1.0, 1.0]), w, h);
            let card = render_verse_menu(
                s,
                *at,
                *has_mhc,
                *has_tsk,
                *bookmarked,
                *has_note,
                highlight.as_deref(),
                highlight_spans,
                *selection_highlighted,
                w,
                h,
                palette,
                kit,
            );
            (
                resizable_popup(card, w, h, 240.0, 200.0, win_size, true).absolute(x, y),
                false,
            )
        }
        Overlay::CiteMenu { at, pos } => {
            let (w, h) = popup_size(s, 240.0, 190.0, 200.0, 140.0, win_size);
            let (x, y) = anchored_pos(s, win_size, Some([pos[0], pos[1], 1.0, 1.0]), w, h);
            let card = render_cite_menu(s, *at, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 200.0, 140.0, win_size, true).absolute(x, y),
                false,
            )
        }
        Overlay::AppMenu | Overlay::StudyMenu => {
            let menu_w = (290.0 * s.ui_scale()).max(290.0);
            let (w, h) = popup_size(s, menu_w, 562.0, 240.0, 200.0, win_size);
            let x = (win_size.0 - w - 10.0 + s.popover_drag[0])
                .clamp(12.0, (win_size.0 - w - 12.0).max(12.0));
            let y = (46.0 + s.popover_drag[1]).clamp(46.0, (win_size.1 - h - 12.0).max(46.0));
            let card = render_app_menu(s, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 240.0, 200.0, win_size, true).absolute(x, y),
                false,
            )
        }
        Overlay::BookPicker { filter, for_guest } => {
            let def_w = (240.0 * s.ui_scale()).max(240.0);
            let (w, h) = popup_size(s, def_w, 380.0, 180.0, 200.0, win_size);
            let (x, y) = anchored_pos(s, win_size, picker_anchor, w, h);
            let card = render_book_picker(s, filter, *for_guest, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 180.0, 200.0, win_size, true).absolute(x, y),
                false,
            )
        }
        Overlay::RefNumberPicker { part, at, for_guest } => (
            render_ref_number_picker(s, *part, *at, *for_guest, palette, kit, win_size, picker_anchor),
            false,
        ),
        Overlay::GotoDialog { input } => {
            let (w, h) = popup_size(s, 420.0, 200.0, 320.0, 180.0, win_size);
            let card = render_goto_dialog(s, input, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 320.0, 180.0, win_size, false),
                true,
            )
        }
        Overlay::ShortcutsDialog => {
            let (w, h) = popup_size(s, 520.0, 560.0, 360.0, 260.0, win_size);
            let card = render_shortcuts_dialog(s, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 360.0, 260.0, win_size, false),
                true,
            )
        }
        Overlay::AnalyticsConsent => {
            let def_w = (440.0 * s.ui_scale()).min(win_size.0 - 32.0).max(340.0);
            let card = render_analytics_consent(s, def_w, palette, kit);
            (card, true)
        }
        Overlay::ExportDialog { kinds } => {
            let (w, h) = popup_size(s, 380.0, 260.0, 300.0, 240.0, win_size);
            let card = render_export_dialog(s, *kinds, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 300.0, 240.0, win_size, false),
                true,
            )
        }
        Overlay::AboutDialog { section } => {
            let def_w = (760.0 * s.ui_scale()).min(win_size.0 - 32.0).max(480.0);
            let def_h = (580.0 * s.ui_scale()).min(win_size.1 - 64.0).max(320.0);
            let (w, h) = popup_size(s, def_w, def_h, 480.0, 320.0, win_size);
            let card = render_about_dialog(s, *section, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 480.0, 320.0, win_size, false),
                true,
            )
        }
        Overlay::WordStudyRangePicker { target, for_guest } => {
            let (def_w, def_h, min_w) = match target {
                WsPickTarget::FromBook | WsPickTarget::ToBook => {
                    ((220.0 * s.ui_scale()).max(220.0), 340.0, 160.0)
                }
                _ => ((120.0 * s.ui_scale()).max(120.0), 300.0, 100.0),
            };
            let (w, h) = popup_size(s, def_w, def_h, min_w, 160.0, win_size);
            let (x, y) = anchored_pos(s, win_size, picker_anchor, w, h);
            let card = render_ws_range_picker(s, *target, *for_guest, w, h, palette, kit);
            (
                resizable_popup(card, w, h, min_w, 160.0, win_size, true).absolute(x, y),
                false,
            )
        }
        Overlay::LibraryModulePicker { for_guest } => {
            let (w, h) = popup_size(s, 340.0, 460.0, 260.0, 240.0, win_size);
            let card = render_library_module_picker(s, *for_guest, w, h, palette, kit);
            (
                resizable_popup(card, w, h, 260.0, 240.0, win_size, false),
                true,
            )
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
    layer = layer.child(backdrop).child(content);
    if matches!(s.overlay, Overlay::AppMenu | Overlay::StudyMenu) && s.app_menu_library_open {
        let menu_w = (290.0 * s.ui_scale()).max(290.0);
        let (w, _) = popup_size(s, menu_w, 460.0, 240.0, 200.0, win_size);
        let menu_x = (win_size.0 - w - 10.0 + s.popover_drag[0])
            .clamp(12.0, (win_size.0 - w - 12.0).max(12.0));
        let menu_y = (46.0 + s.popover_drag[1]).clamp(46.0, (win_size.1 - 200.0 - 12.0).max(46.0));
        let sub_w = (290.0 * s.ui_scale()).max(290.0);
        let sub_h = (win_size.1 - 120.0).clamp(240.0, 440.0);
        let sub_x = (menu_x - sub_w - 6.0).max(12.0);
        let sub_y = (menu_y + 135.0).clamp(46.0, (win_size.1 - sub_h - 12.0).max(46.0));
        layer = layer.child(render_library_submenu(s, sub_w, sub_h, palette, kit).absolute(sub_x, sub_y));
    }
    if let Some(menu) = &s.resource_menu {
        layer = layer.child(render_resource_menu_layer(s, menu, palette, kit, win_size));
    }
    layer
}

/// A resource menu over the popover that opened it. Clicking outside closes only
/// the menu; the popover stays open.
fn render_resource_menu_layer(
    s: &AppState,
    menu: &ResourceMenu,
    palette: &Palette,
    kit: &Kit,
    win_size: (f32, f32),
) -> El {
    let w = (220.0 * s.ui_scale()).max(220.0);
    let h = (112.0 * s.ui_scale()).max(112.0);
    let x = menu.pos[0].clamp(12.0, (win_size.0 - w - 12.0).max(12.0));
    let y = menu.pos[1].clamp(12.0, (win_size.1 - h - 12.0).max(12.0));
    let backdrop = el()
        .key("resource-menu-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_press(|s: &mut AppState| s.resource_menu = None)
        .on_secondary_press(|s: &mut AppState, _: PointerPress, _: &mut Tx| s.resource_menu = None);
    col()
        .key("resource-menu-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(backdrop)
        .child(render_resource_menu(s, menu, w, h, palette, kit).absolute(x, y))
}

fn dialog_card(key: &str, width: f32, max_h: f32, palette: &Palette, kit: &Kit) -> El {
    let card = col()
        .key(key.to_owned())
        .w(width)
        .max_h(max_h)
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(palette.elevated_color())
        .border(1.0, palette.border_color())
        .on_press(|_: &mut AppState| {});
    kit.elevate(card, &kit.elevation.floating)
}

fn draggable_header(s: &AppState, title: String, palette: &Palette, kit: &Kit) -> El {
    row()
        .w_full()
        .px(14.0)
        .py(9.0)
        .justify_between()
        .center_y()
        .fill(palette.header_color())
        .on_drag(|s: &mut AppState, drag, _: &mut Tx| match drag.phase {
            Phase::Down => s.drag_start_popover = s.popover_drag,
            Phase::Move | Phase::Up => {
                s.popover_drag = [
                    s.drag_start_popover[0] + drag.dx,
                    s.drag_start_popover[1] + drag.dy,
                ];
            }
        })
        .child(
            text(title)
                .font(ui_text(s, 13.5, 600.0))
                .color(palette.fg())
                .truncate(),
        )
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Mini)
                .help("Close")
                .on_press(|s: &mut AppState| s.close_overlay())
                .build(kit),
        )
}

fn render_book_picker(
    s: &AppState,
    filter: &TextEdit,
    for_guest: bool,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let cur_book = s.picker_ref(for_guest).book;
    let q = filter.text.trim().to_lowercase();
    let input = TextInput::new(filter)
        .placeholder("Filter books…")
        .width(None)
        .on_edit(|s: &mut AppState| match &mut s.overlay {
            Overlay::BookPicker { filter, .. } => filter,
            _ => unreachable!(),
        })
        .on_submit(move |s: &mut AppState, _: &mut Tx| {
            let q = match &s.overlay {
                Overlay::BookPicker { filter, .. } => filter.text.trim().to_lowercase(),
                _ => return,
            };
            if let Some(b) = s.books.iter().find(|b| {
                q.is_empty()
                    || b.name.to_lowercase().contains(&q)
                    || b.abbrev.to_lowercase().contains(&q)
            }) {
                let book_id = b.id;
                s.pick_ref(
                    for_guest,
                    Ref {
                        book: book_id,
                        chapter: 1,
                        verse: 1,
                    },
                );
            }
        })
        .build(kit)
        .key("book-filter");

    let mut list = col()
        .key("book-picker-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .padding(6.0)
        .scroll(ScrollSpec::default());

    for b in &s.books {
        if !q.is_empty()
            && !b.name.to_lowercase().contains(&q)
            && !b.abbrev.to_lowercase().contains(&q)
        {
            continue;
        }
        let book_id = b.id;
        let active = book_id == cur_book;
        list = list.child(
            row()
                .key(format!("pick-book-{book_id}"))
                .w_full()
                .px(8.0)
                .py(5.0)
                .radius(6.0)
                .justify_between()
                .center_y()
                .fill(if active {
                    palette.header_color()
                } else {
                    palette.elevated_color()
                })
                .hover_fill(palette.border_color())
                .on_press(move |s: &mut AppState| {
                    s.pick_ref(
                        for_guest,
                        Ref {
                            book: book_id,
                            chapter: 1,
                            verse: 1,
                        },
                    );
                })
                .child(
                    text(b.name.clone())
                        .font(ui_text(s, 13.0, if active { 600.0 } else { 450.0 }))
                        .color(if active {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        }),
                ),
        );
    }

    dialog_card("book-picker-dialog", width, height, palette, kit)
        .h(height)
        .child(col().w_full().px(8.0).pt(8.0).pb(4.0).child(input))
        .child(h_rule(palette))
        .child(list)
}

fn render_ref_number_picker(
    s: &AppState,
    part: RefPart,
    at: Ref,
    for_guest: bool,
    palette: &Palette,
    kit: &Kit,
    win_size: (f32, f32),
    anchor: Option<[f32; 4]>,
) -> El {
    let (dialog_key, list_key, current) = match part {
        RefPart::Chapter => ("chapter-picker-dialog", "chapter-picker-list", at.chapter),
        RefPart::Verse => ("verse-picker-dialog", "verse-picker-list", at.verse),
    };
    let max = s
        .db
        .as_deref()
        .and_then(|conn| match part {
            RefPart::Chapter => db::max_chapter(conn, at.book).ok(),
            RefPart::Verse => db::max_verse(conn, at.book, at.chapter).ok(),
        })
        .unwrap_or(1)
        .max(1);
    let def_w = (120.0 * s.ui_scale()).max(120.0);
    let row_h = (28.0 * s.ui_scale()).round();
    let def_h = (f32::from(max) * row_h + 16.0).clamp(140.0, 340.0);
    let (w, h) = popup_size(s, def_w, def_h, 100.0, 140.0, win_size);
    let (x, y) = anchored_pos(s, win_size, anchor, w, h);

    let mut list = col()
        .key(list_key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .padding(6.0)
        .scroll(ScrollSpec::default());

    for number in 1..=max {
        let active = number == current;
        let (key, next) = match part {
            RefPart::Chapter => (
                format!("pick-ch-{}-{number}", at.book),
                Ref { chapter: number, verse: 1, ..at },
            ),
            RefPart::Verse => (
                format!("pick-v-{}-{}-{number}", at.book, at.chapter),
                Ref { verse: number, ..at },
            ),
        };
        list = list.child(
            row()
                .key(key)
                .w_full()
                .px(10.0)
                .py(5.0)
                .radius(6.0)
                .justify_between()
                .center_y()
                .fill(if active {
                    palette.header_color()
                } else {
                    palette.elevated_color()
                })
                .hover_fill(palette.border_color())
                .on_press(move |s: &mut AppState| s.pick_ref(for_guest, next))
                .child(
                    text(number.to_string())
                        .font(ui_text(s, 13.0, if active { 600.0 } else { 450.0 }))
                        .color(if active {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        }),
                ),
        );
    }

    let card = dialog_card(dialog_key, w, h, palette, kit).h(h).child(list);
    resizable_popup(card, w, h, 100.0, 140.0, win_size, true).absolute(x, y)
}

fn render_goto_dialog(
    s: &AppState,
    input: &TextEdit,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let parsed = nav::parse_ref(&input.text, s.references(), s.active_ref());
    let hint = match parsed {
        Some(r) => format!("Jump to {}", nav::format_ref(&s.books, r)),
        None => "Try John 3:16, Ps 23, or 1 Cor 13:4".into(),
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
            if let Some(r) = nav::parse_ref(&q, s.references(), s.active_ref()) {
                s.navigate_to(r, true);
            }
        })
        .build(kit)
        .key("goto-input");

    dialog_card("goto-dialog", width, height, palette, kit)
        .h(height)
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Go to Reference")
                        .font(ui_text(s, 15.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .help("Close")
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(field)
        .child(
            text(hint)
                .font(ui_text(s, 12.5, 400.0))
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

fn render_analytics_consent(s: &AppState, width: f32, palette: &Palette, kit: &Kit) -> El {
    let body = |t: &'static str, color: Color| {
        text(t)
            .w_full()
            .wrap()
            .font(ui_text(s, 13.0, 400.0).lh((19.0 * s.ui_scale()).round()))
            .color(color)
    };
    dialog_card("analytics-consent-dialog", width, 480.0, palette, kit)
        .padding(18.0)
        .gap(12.0)
        .child(
            text("Help Improve Baruch?")
                .font(ui_text(s, 15.0, 600.0))
                .color(palette.fg()),
        )
        .child(body(
            "Baruch can send anonymous usage stats: the app version, your operating system, \
             and which features get used, such as search or word lookup.",
            palette.fg(),
        ))
        .child(body(
            "It never sends what you read, search for, or write, and nothing identifies you. \
             You can change this anytime from the menu.",
            palette.muted_color(),
        ))
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    Button::new("No Thanks")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| s.set_analytics(false))
                        .build(kit)
                        .key("analytics-decline"),
                )
                .child(
                    Button::new("Share Stats")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| s.set_analytics(true))
                        .build(kit)
                        .key("analytics-accept"),
                ),
        )
}

fn render_export_dialog(
    s: &AppState,
    kinds: ExportKinds,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    fn kinds_mut(s: &mut AppState) -> Option<&mut ExportKinds> {
        match &mut s.overlay {
            Overlay::ExportDialog { kinds } => Some(kinds),
            _ => None,
        }
    }
    let option = |label: &str, checked: bool, toggle: fn(&mut ExportKinds)| {
        Checkbox::new(checked)
            .label(label)
            .on_toggle(move |s: &mut AppState| {
                if let Some(k) = kinds_mut(s) {
                    toggle(k);
                }
            })
            .build(kit)
    };

    dialog_card("export-dialog", width, height, palette, kit)
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Export")
                        .font(ui_text(s, 15.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .help("Close")
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(
            text("Choose what to include. You’ll pick where to save the Markdown file next.")
                .w_full()
                .wrap()
                .font(ui_text(s, 12.5, 400.0))
                .color(palette.muted_color()),
        )
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(option("Bookmarks", kinds.bookmarks, |k| k.bookmarks = !k.bookmarks))
                .child(option("Notes", kinds.notes, |k| k.notes = !k.notes))
                .child(option("Highlights", kinds.highlights, |k| {
                    k.highlights = !k.highlights;
                })),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                )
                .child(
                    Button::new("Save…")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .disabled(!kinds.any())
                        .on_press(move |s: &mut AppState| s.export_marks_to_file(kinds))
                        .build(kit),
                ),
        )
}

fn render_shortcuts_dialog(s: &AppState, width: f32, height: f32, palette: &Palette, kit: &Kit) -> El {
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
                .font(ui_text(s, 12.0, 600.0))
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
                                .font(ui_text(s, 11.5, 600.0))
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
                            .font(ui_text(s, 13.0, 400.0))
                            .color(palette.fg()),
                    )
                    .child(caps),
            );
        }
        body = body.child(sec);
    }

    dialog_card("shortcuts-dialog", width, height, palette, kit)
        .h(height)
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(12.0)
                .justify_between()
                .center_y()
                .child(
                    text("Keyboard Shortcuts")
                        .font(ui_text(s, 15.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .help("Close")
                        .on_press(|s: &mut AppState| s.close_overlay())
                        .build(kit),
                ),
        )
        .child(h_rule(palette))
        .child(body)
}

fn render_about_dialog(
    s: &AppState,
    section_idx: usize,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let sections = docs::SECTIONS;
    let active_idx = section_idx.min(sections.len().saturating_sub(1));
    let active_sec = &sections[active_idx];

    let sidebar_w = (228.0 * s.ui_scale()).round().min(width * 0.36);
    let mut sidebar = col()
        .key("about-sidebar")
        .w(sidebar_w)
        .h_full()
        .gap(3.0)
        .padding(10.0)
        .fill(palette.header_color())
        .scroll(ScrollSpec::default())
        .child(
            text("GUIDE")
                .px(8.0)
                .pt(2.0)
                .pb(4.0)
                .font(ui_text(s, 11.0, 600.0))
                .color(palette.muted_color()),
        );

    for (idx, sec) in sections.iter().enumerate() {
        let is_active = idx == active_idx;
        sidebar = sidebar.child(
            row()
                .key(format!("about-nav-{}", sec.id))
                .w_full()
                .px(8.0)
                .py(7.0)
                .radius(6.0)
                .fill(if is_active {
                    palette.elevated_color()
                } else {
                    palette.header_color()
                })
                .border(
                    if is_active { 1.0 } else { 0.0 },
                    palette.border_color(),
                )
                .hover_fill(if is_active {
                    palette.elevated_color()
                } else {
                    palette.hover_color()
                })
                .on_press(move |s: &mut AppState| {
                    s.overlay = Overlay::AboutDialog { section: idx };
                })
                .child(
                    text(sec.title)
                        .font(ui_text(s, 12.5, if is_active { 600.0 } else { 450.0 }))
                        .color(if is_active {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        })
                        .truncate(),
                ),
        );
    }

    let body_lh = (20.5 * s.ui_scale()).round();
    let mut article = col()
        .key(format!("about-body-{active_idx}"))
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .padding(20.0)
        .gap(14.0)
        .scroll(ScrollSpec::default());

    if active_idx == 0 {
        article = article.child(
            row()
                .w_full()
                .padding(14.0)
                .gap(12.0)
                .center_y()
                .radius(10.0)
                .fill(palette.header_color())
                .border(1.0, palette.border_color())
                .child(
                    el().size(36.0, 36.0)
                        .center()
                        .radius(9.0)
                        .fill(palette.word_study_bg())
                        .child(
                            icon(&icons::BOOK, (20.0 * s.ui_scale()).round())
                                .color(palette.accent_color()),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    text(docs::APP_NAME)
                                        .font(
                                            ui_text(s, 16.0, 600.0)
                                                .family(rich_text::SERIF_FAMILY),
                                        )
                                        .color(palette.fg()),
                                )
                                .child(
                                    el().px(6.0)
                                        .py(2.0)
                                        .radius(4.0)
                                        .fill(palette.elevated_color())
                                        .border(1.0, palette.border_color())
                                        .child(
                                            text(format!("v{}", docs::APP_VERSION))
                                                .font(ui_text(s, 11.0, 500.0))
                                                .color(palette.muted_color()),
                                        ),
                                ),
                        )
                        .child(
                            text(docs::APP_TAGLINE)
                                .w_full()
                                .wrap()
                                .font(ui_text(s, 12.5, 400.0).lh((18.0 * s.ui_scale()).round()))
                                .color(palette.muted_color()),
                        ),
                ),
        );
    }

    article = article.child(
        col()
            .w_full()
            .gap(4.0)
            .child(
                text(active_sec.title)
                    .font(ui_text(s, 20.0, 600.0).family(rich_text::SERIF_FAMILY))
                    .color(palette.fg()),
            )
            .child(
                text(active_sec.subtitle)
                    .w_full()
                    .wrap()
                    .font(ui_text(s, 13.0, 400.0).lh((19.0 * s.ui_scale()).round()))
                    .color(palette.muted_color()),
            ),
    );

    for block in active_sec.blocks {
        match block {
            DocBlock::Paragraph(p) => {
                article = article.child(
                    text(*p)
                        .w_full()
                        .wrap()
                        .font(ui_text(s, 13.5, 400.0).lh(body_lh))
                        .color(palette.fg())
                        .themed_selectable(palette),
                );
            }
            DocBlock::Feature { title, body } => {
                article = article.child(
                    col()
                        .w_full()
                        .padding(12.0)
                        .gap(4.0)
                        .radius(8.0)
                        .fill(palette.header_color())
                        .border(1.0, palette.border_color())
                        .child(
                            text(*title)
                                .font(ui_text(s, 13.5, 600.0))
                                .color(palette.fg()),
                        )
                        .child(
                            text(*body)
                                .w_full()
                                .wrap()
                                .font(ui_text(s, 13.0, 400.0).lh(body_lh))
                                .color(palette.muted_color())
                                .themed_selectable(palette),
                        ),
                );
            }
            DocBlock::Catalog(items) => {
                let mut list = col()
                    .w_full()
                    .radius(8.0)
                    .fill(palette.header_color())
                    .border(1.0, palette.border_color());
                for (i, (name, desc)) in items.iter().enumerate() {
                    if i > 0 {
                        list = list.child(h_rule(palette));
                    }
                    list = list.child(
                        col()
                            .w_full()
                            .px(12.0)
                            .py(10.0)
                            .gap(2.0)
                            .child(
                                text(*name)
                                    .font(ui_text(s, 13.0, 600.0))
                                    .color(palette.fg()),
                            )
                            .child(
                                text(*desc)
                                    .w_full()
                                    .wrap()
                                    .font(
                                        ui_text(s, 12.5, 400.0)
                                            .lh((18.5 * s.ui_scale()).round()),
                                    )
                                    .color(palette.muted_color()),
                            ),
                    );
                }
                article = article.child(list);
            }
            DocBlock::Tip(tip) => {
                article = article.child(
                    row()
                        .w_full()
                        .padding(12.0)
                        .gap(8.0)
                        .radius(8.0)
                        .fill(palette.word_study_bg())
                        .border(1.0, palette.border_color())
                        .child(
                            text("Tip")
                                .font(ui_text(s, 12.0, 700.0))
                                .color(palette.accent_color()),
                        )
                        .child(
                            text(*tip)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap()
                                .font(ui_text(s, 12.5, 450.0).lh((18.5 * s.ui_scale()).round()))
                                .color(palette.fg()),
                        ),
                );
            }
        }
    }

    let prev_idx = active_idx.checked_sub(1);
    let next_idx = if active_idx + 1 < sections.len() {
        Some(active_idx + 1)
    } else {
        None
    };

    let footer = row()
        .w_full()
        .pt(6.0)
        .justify_between()
        .center_y()
        .child(
            Button::new(
                prev_idx
                    .map(|i| format!("← {}", sections[i].title))
                    .unwrap_or_else(|| "← Previous".into()),
            )
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .disabled(prev_idx.is_none())
            .on_press(move |s: &mut AppState| {
                if let Some(i) = prev_idx {
                    s.overlay = Overlay::AboutDialog { section: i };
                }
            })
            .build(kit)
            .key("about-prev"),
        )
        .child(
            text(format!("{} / {}", active_idx + 1, sections.len()))
                .font(ui_text(s, 12.0, 500.0))
                .color(palette.muted_color()),
        )
        .child(
            Button::new(
                next_idx
                    .map(|i| format!("{} →", sections[i].title))
                    .unwrap_or_else(|| "Next →".into()),
            )
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .disabled(next_idx.is_none())
            .on_press(move |s: &mut AppState| {
                if let Some(i) = next_idx {
                    s.overlay = Overlay::AboutDialog { section: i };
                }
            })
            .build(kit)
            .key("about-next"),
        );

    article = article.child(h_rule(palette)).child(footer);

    dialog_card("about-dialog", width, height, palette, kit)
        .h(height)
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(11.0)
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            icon(&icons::BOOK, (16.0 * s.ui_scale()).round())
                                .color(palette.accent_color()),
                        )
                        .child(
                            text("About & Guide")
                                .font(ui_text(s, 15.0, 600.0))
                                .color(palette.fg()),
                        ),
                )
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(
                            Button::new(format!("Shortcuts ({}+?)", docs::primary_key()))
                                .variant(ButtonVariant::Ghost)
                                .control_size(ControlSize::Small)
                                .on_press(|s: &mut AppState| {
                                    s.popover_size = None;
                                    s.overlay = Overlay::ShortcutsDialog;
                                })
                                .build(kit)
                                .key("about-open-shortcuts"),
                        )
                        .child(
                            IconButton::new(&icons::CLOSE)
                                .variant(IconButtonVariant::GhostMuted)
                                .control_size(ControlSize::Mini)
                                .help("Close")
                                .on_press(|s: &mut AppState| s.close_overlay())
                                .build(kit)
                                .key("about-close"),
                        ),
                ),
        )
        .child(h_rule(palette))
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(sidebar)
                .child(v_rule(palette))
                .child(article),
        )
}

/// Complete main menu matching the original app: Text Size, Paragraphs, Study panes,
/// Marks, Export, Theme, and Keyboard Shortcuts.
/// App menu study items open their own tab, leaving the current tab (and any
/// split in it) as it is. Closes the menu and its Library submenu.
fn open_menu_tab(s: &mut AppState, kind: TabKind) {
    s.close_overlay();
    s.new_tab(kind);
}

fn render_app_menu(s: &AppState, width: f32, height: f32, palette: &Palette, kit: &Kit) -> El {
    let at = s.active_ref();
    let font_size = s.config.font_size;
    let paragraphs = s.config.paragraphs;
    let continuous = s.config.continuous;
    let is_dark = palette.dark;

    let menu_item_with = |key: &str, label: &str, trailing: Option<&'static rune::Icon>| {
        let mut item = row()
            .key(key.to_owned())
            .w_full()
            .px(8.0)
            .py(6.0)
            .gap(8.0)
            .radius(6.0)
            .center_y()
            .justify_between()
            .hover_fill(palette.border_color())
            .child(
                text(label.to_owned())
                    .min_w(0.0)
                    .font(ui_text(s, 13.0, 450.0))
                    .color(palette.fg())
                    .truncate(),
            );
        if let Some(i) = trailing {
            item = item.child(icon(i, (14.0 * s.ui_scale()).round()).color(palette.muted_color()));
        }
        item
    };
    let menu_item = |key: &str, label: &str| menu_item_with(key, label, None);

    let list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(10.0)
        .gap(3.0)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .w_full()
                .px(8.0)
                .py(4.0)
                .justify_between()
                .center_y()
                .child(
                    text(format!("Text Size ({font_size} pt)"))
                        .font(ui_text(s, 13.0, 500.0))
                        .color(palette.fg()),
                )
                .child(
                    row()
                        .gap(4.0)
                        .child(
                            Button::new("−")
                                .variant(ButtonVariant::Neutral)
                                .control_size(ControlSize::Small)
                                .on_press(|s: &mut AppState| s.change_font_size(false))
                                .build(kit)
                                .key("menu-font-dec"),
                        )
                        .child(
                            Button::new("+")
                                .variant(ButtonVariant::Neutral)
                                .control_size(ControlSize::Small)
                                .on_press(|s: &mut AppState| s.change_font_size(true))
                                .build(kit)
                                .key("menu-font-inc"),
                        ),
                ),
        )
        .child(
            menu_item_with(
                "menu-toggle-para",
                "Paragraphs",
                paragraphs.then_some(kit.glyph.check_small),
            )
            .on_press(|s: &mut AppState| s.toggle_paragraphs()),
        )
        .child(
            menu_item_with(
                "menu-toggle-continuous",
                "Continuous Scrolling",
                continuous.then_some(kit.glyph.check_small),
            )
            .help("Scroll continuously from chapter to chapter")
            .on_press(|s: &mut AppState| s.toggle_continuous()),
        )
        .child(h_rule(palette))
        .child(
            menu_item("study-mhc", "Matthew Henry’s Commentary").on_press(move |s: &mut AppState| {
                open_menu_tab(s, TabKind::Mhc { at, follow: false });
            }),
        )
        .child(
            menu_item("study-tsk", "Treasury of Scripture Knowledge").on_press(
                move |s: &mut AppState| open_menu_tab(s, TabKind::Tsk { at, follow: false }),
            ),
        )
        .child(menu_item("study-word-study", "Word Study").on_press(move |s: &mut AppState| {
            open_menu_tab(
                s,
                TabKind::WordStudy {
                    range: VerseRange::chapter(at.book, at.chapter),
                    follow: false,
                },
            );
        }))
        .child(
            menu_item("study-structure", "Passage Structure")
                .help("Lay out the chapter clause by clause")
                .on_press(move |s: &mut AppState| open_menu_tab(s, TabKind::Structure { at })),
        )
        .child(
            menu_item_with(
                "study-library",
                "Library (Dictionaries & Topics)",
                Some(&icons::CHEVRON_RIGHT),
            )
                .fill(if s.app_menu_library_open {
                    palette.border_color()
                } else {
                    palette.elevated_color()
                })
                .on_press(|s: &mut AppState| {
                    s.app_menu_library_open = !s.app_menu_library_open;
                }),
        )
        .child(h_rule(palette))
        .child(
            menu_item("study-bookmarks", "Bookmarks")
                .on_press(|s: &mut AppState| open_menu_tab(s, TabKind::Bookmarks)),
        )
        .child(
            menu_item("study-notes", "Notes")
                .on_press(|s: &mut AppState| open_menu_tab(s, TabKind::Notes)),
        )
        .child(
            menu_item("menu-export", "Export…")
                .on_press(|s: &mut AppState| s.open_export_dialog()),
        )
        .child(h_rule(palette))
        .child(
            menu_item(
                "menu-toggle-theme",
                if is_dark {
                    "Light Theme"
                } else {
                    "Dark Theme"
                },
            )
            .on_press(move |s: &mut AppState| {
                state::track_setting("theme");
                s.theme_override = Some(!is_dark);
            }),
        )
        .child(
            menu_item("menu-reset-col", "Reset Column Width").on_press(|s: &mut AppState| {
                s.set_column_width(0);
                s.close_overlay();
            }),
        )
        .child(
            menu_item("menu-shortcuts", "Keyboard Shortcuts").on_press(|s: &mut AppState| {
                analytics::track_with("help_opened", vec![("dialog", "shortcuts".into())]);
                s.app_menu_library_open = false;
                s.popover_size = None;
                s.overlay = Overlay::ShortcutsDialog;
            }),
        )
        .child(
            menu_item("menu-about", "About & Guide").on_press(|s: &mut AppState| {
                analytics::track_with("help_opened", vec![("dialog", "about".into())]);
                s.app_menu_library_open = false;
                s.popover_size = None;
                s.overlay = Overlay::AboutDialog { section: 0 };
            }),
        )
        .child(h_rule(palette));
    let list = if analytics::available() {
        let sharing = s.config.analytics == Some(true);
        list.child(
            menu_item_with(
                "menu-toggle-analytics",
                "Share Anonymous Usage Stats",
                sharing.then_some(kit.glyph.check_small),
            )
            .help("App version, OS, and which features are used. Never what you read or write.")
            .on_press(move |s: &mut AppState| s.set_analytics(!sharing)),
        )
    } else {
        list
    };
    let list = list
        .child({
            let (update_label, version_tag) = match &s.update_status {
                UpdateStatus::Available(rel) => (
                    format!("Update to v{}", rel.version),
                    format!("v{}", updater::CURRENT_VERSION),
                ),
                UpdateStatus::Checking => (
                    "Checking for Updates…".to_string(),
                    format!("v{}", updater::CURRENT_VERSION),
                ),
                UpdateStatus::Downloading { version, .. } => (
                    format!("Updating to v{version}…"),
                    format!("v{}", updater::CURRENT_VERSION),
                ),
                _ => (
                    "Check for Updates".to_string(),
                    format!("v{}", updater::CURRENT_VERSION),
                ),
            };
            let available_rel = match &s.update_status {
                UpdateStatus::Available(rel) => Some(rel.clone()),
                _ => None,
            };
            row()
                .key("menu-check-updates")
                .w_full()
                .px(8.0)
                .py(6.0)
                .gap(8.0)
                .radius(6.0)
                .center_y()
                .justify_between()
                .hover_fill(palette.border_color())
                .on_press(move |s: &mut AppState| {
                    s.close_overlay();
                    if let Some(rel) = available_rel.clone() {
                        s.start_install_update(rel);
                    } else {
                        s.check_for_updates();
                    }
                })
                .child(
                    text(update_label)
                        .min_w(0.0)
                        .font(ui_text(s, 13.0, 450.0))
                        .color(if matches!(s.update_status, UpdateStatus::Available(_)) {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        })
                        .truncate(),
                )
                .child(
                    text(version_tag)
                        .font(ui_text(s, 11.5, 450.0))
                        .color(palette.muted_color()),
                )
        });

    dialog_card("app-menu-dialog", width, height, palette, kit)
        .h(height)
        .child(list)
}

fn render_word_lookup(
    s: &AppState,
    wl: &WordLookupState,
    width: f32,
    height: f32,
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
        let (res_module, res_headword) = match &src.kind {
            WordSourceKind::Strongs { defs, .. } => (
                db::STRONGS_MODULE.to_string(),
                defs.first().map(db::strongs_code),
            ),
            WordSourceKind::Lexicon { entries } => (
                entries
                    .first()
                    .map(|e| e.module.clone())
                    .unwrap_or_else(|| src.id.clone()),
                entries.first().map(|e| e.headword.clone()),
            ),
            WordSourceKind::Dict { entries, active } => {
                let entry = entries.get(*active).or_else(|| entries.first());
                (
                    entry.map(|e| e.module.clone()).unwrap_or_else(|| src.id.clone()),
                    entry.map(|e| e.headword.clone()),
                )
            }
        };
        let res_label = src.label.clone();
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
                .hover_fill(if active {
                    palette.elevated_color()
                } else {
                    palette.hover_color()
                })
                .on_press(move |s: &mut AppState| {
                    if let Overlay::WordLookup(w) = &mut s.overlay {
                        w.active_source = idx;
                    }
                })
                .on_secondary_press(move |s: &mut AppState, press: PointerPress, _: &mut Tx| {
                    // Stacks on the word lookup, which keeps its place and size.
                    s.resource_menu = Some(ResourceMenu {
                        label: res_label.clone(),
                        module: res_module.clone(),
                        headword: res_headword.clone(),
                        pos: [press.x, press.y],
                    });
                })
                .child(
                    text(src.label.clone())
                        .font(ui_text(s, 12.5, if active { 600.0 } else { 400.0 }))
                        .color(if active {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        })
                        .truncate(),
                ),
        );
    }

    let sub_idx = match wl.sources.get(wl.active_source).map(|src| &src.kind) {
        Some(WordSourceKind::Dict { active, .. }) => *active,
        _ => 0,
    };
    let mut article = col()
        .key(format!(
            "wl-article-{}-{}-{sub_idx}",
            wl.word, wl.active_source
        ))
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
                    let (body_text, see_codes) = split_see_also(&def.definition, &def.lang);
                    let mut card = col()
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
                                                .font(ui_text(s, 14.0, 700.0))
                                                .color(palette.accent_color()),
                                        )
                                        .child(
                                            text(def.lemma.clone())
                                                .font(ui_text(s, 15.0, 600.0))
                                                .color(palette.fg()),
                                        )
                                        .child(
                                            text(def.pronunciation.clone())
                                                .font(ui_text(s, 12.5, 400.0).italic())
                                                .color(palette.muted_color()),
                                        ),
                                )
                                .child(
                                    Button::new(format!("See all ({count})"))
                                        .variant(ButtonVariant::Neutral)
                                        .control_size(ControlSize::Small)
                                        .on_press(move |s: &mut AppState| {
                                            s.open_search_with_query(&code_for_btn, true);
                                        })
                                        .build(kit)
                                        .key(format!("wl-see-all-{i}")),
                                ),
                        );
                    if !body_text.is_empty() {
                        card = card.child(rich_text::render_cited_text(
                            &format!("wl-strongs-def-{i}"),
                            &body_text,
                            s.references(),
                            s.config.font_size,
                            palette,
                            false,
                            handle_cite_click,
                            handle_cite_secondary,
                        ));
                    }
                    if !see_codes.is_empty() {
                        let mut see_row = row().w_full().gap(6.0).flex_wrap().center_y().child(
                            text("See also")
                                .font(ui_text(s, 12.0, 500.0))
                                .color(palette.muted_color()),
                        );
                        for (j, see_code) in see_codes.into_iter().enumerate() {
                            let target = see_code.clone();
                            see_row = see_row.child(
                                Button::new(see_code)
                                    .variant(ButtonVariant::Ghost)
                                    .control_size(ControlSize::Small)
                                    .on_press(move |s: &mut AppState| {
                                        s.open_strongs_beside(&target);
                                    })
                                    .build(kit)
                                    .key(format!("wl-see-{i}-{j}")),
                            );
                        }
                        card = card.child(see_row);
                    }
                    article = article.child(card.child(h_rule(palette)));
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
                                    .font(ui_text(s, 14.5, 600.0))
                                    .color(palette.fg()),
                            )
                            .child(rich_text::render_cited_text(
                                &format!("wl-lex-{i}"),
                                &entry.text,
                                s.references(),
                                s.config.font_size,
                                palette,
                                false,
                                handle_cite_click,
                                handle_cite_secondary,
                            )),
                    );
                }
            }
            WordSourceKind::Dict { entries, active } => {
                if entries.len() > 1 {
                    let mut tabs_row = row().w_full().gap(4.0).flex_wrap().center_y();
                    for (i, entry) in entries.iter().enumerate() {
                        let is_cur = i == *active;
                        tabs_row = tabs_row.child(
                            Button::new(entry.headword.clone())
                                .variant(if is_cur {
                                    ButtonVariant::Contrast
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .control_size(ControlSize::Small)
                                .on_press(move |s: &mut AppState| {
                                    if let Overlay::WordLookup(w) = &mut s.overlay {
                                        if let Some(WordSourceTab {
                                            kind: WordSourceKind::Dict { active: a, .. },
                                            ..
                                        }) = w.sources.get_mut(w.active_source)
                                        {
                                            *a = i;
                                        }
                                    }
                                })
                                .build(kit)
                                .key(format!("wl-dict-tab-{i}")),
                        );
                    }
                    article = article.child(tabs_row);
                }
                if let Some(entry) = entries.get(*active).or_else(|| entries.first()) {
                    article = article
                        .child(
                            text(entry.headword.clone())
                                .font(ui_text(s, 15.0, 600.0))
                                .color(palette.fg()),
                        )
                        .child(rich_text::render_cited_text(
                            &format!("wl-dict-body-{}", *active),
                            &entry.text,
                            s.references(),
                            s.config.font_size,
                            palette,
                            false,
                            handle_cite_click,
                            handle_cite_secondary,
                        ));
                }
            }
        }
    }

    dialog_card("word-lookup-popover", width, height, palette, kit)
        .h(height)
        .child(draggable_header(s, format!("Word Lookup · {}", wl.word), palette, kit))
        .child(h_rule(palette))
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(sidebar)
                .child(v_rule(palette))
                .child(article),
        )
}

fn render_tsk_popover(
    s: &AppState,
    tsk: &TskPopoverState,
    width: f32,
    height: f32,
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
                .hover_fill(if active {
                    palette.elevated_color()
                } else {
                    palette.hover_color()
                })
                .on_press(move |s: &mut AppState| s.select_tsk_dest(idx))
                .child(
                    text(label)
                        .font(ui_text(s, 12.5, if active { 600.0 } else { 400.0 }))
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
        .min_h(0.0)
        .h_full()
        .padding(14.0)
        .gap(12.0)
        .scroll(ScrollSpec::default())
        .child(
            text(preview_title)
                .font(ui_text(s, 14.5, 600.0))
                .color(palette.accent_color()),
        )
        .child(
            text(tsk.preview_text.clone())
                .w_full()
                .wrap()
                .font(rich_text::serif_style(s.config.font_size))
                .color(palette.fg())
                .themed_selectable(palette),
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

    dialog_card("tsk-popover", width, height, palette, kit)
        .h(height)
        .child(draggable_header(
            s,
            format!("Treasury ({}) · {}", tsk.letter, tsk.heading),
            palette,
            kit,
        ))
        .child(h_rule(palette))
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(refs_col)
                .child(v_rule(palette))
                .child(preview_col),
        )
}

fn render_translator_note(
    s: &AppState,
    verse: u8,
    body: &str,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    dialog_card("translator-note-popover", width, height, palette, kit)
        .h(height)
        .child(draggable_header(s, format!("Translator Note · v. {verse}"), palette, kit))
        .child(h_rule(palette))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .padding(14.0)
                .scroll(ScrollSpec::default())
                .child(
                text(body.to_owned())
                    .w_full()
                    .wrap()
                    .font(ui_text(s, 13.5, 400.0).lh((20.0 * s.ui_scale()).round()))
                    .color(palette.fg())
                    .themed_selectable(palette),
            ),
        )
}

#[allow(clippy::too_many_arguments)]
/// A left-aligned, full-width menu item that fills on hover. Add `on_press`.
fn menu_row(s: &AppState, palette: &Palette, key: &str, label: &str) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .px(8.0)
        .py(6.0)
        .radius(6.0)
        .center_y()
        .hover_fill(palette.border_color())
        .child(
            text(label.to_owned())
                .font(ui_text(s, 13.0, 450.0))
                .color(palette.fg())
                .truncate(),
        )
}

fn render_verse_menu(
    s: &AppState,
    at: Ref,
    has_mhc: bool,
    has_tsk: bool,
    bookmarked: bool,
    has_note: bool,
    highlight: Option<&str>,
    highlight_spans: &[(u8, i32, i32)],
    selection_highlighted: bool,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let title = nav::format_ref(&s.books, at);
    let mut swatches = row().gap(8.0).center_y();
    let sel_spans = highlight_spans.to_vec();
    for &color in user_db::HIGHLIGHT_COLORS {
        let active = highlight == Some(color) && sel_spans.is_empty();
        let swatch_color = match color {
            "gold" => palette.yellow_color(),
            "green" => palette.green_color(),
            "blue" => palette.blue_color(),
            "rose" => palette.red_color(),
            _ => palette.yellow_color(),
        };
        let c_str = color.to_string();
        let spans_for_swatch = sel_spans.clone();
        swatches = swatches.child(
            el().key(format!("hl-swatch-{color}"))
                .size(22.0, 22.0)
                .radius(11.0)
                .fill(swatch_color)
                .border(
                    if active { 2.0 } else { 1.0 },
                    if active {
                        palette.fg()
                    } else {
                        palette.border_color()
                    },
                )
                .help(format!("Highlight {color}"))
                .on_press(move |s: &mut AppState| {
                    if spans_for_swatch.is_empty() {
                        s.set_highlight(at, Some(&c_str));
                    } else {
                        s.set_highlight_spans(at.book, at.chapter, &spans_for_swatch, Some(&c_str));
                    }
                    s.close_overlay();
                }),
        );
    }
    // Only offer Clear when it would remove something: the verse's highlight
    // for a whole-verse menu, or a highlight under the selected words.
    let can_clear = if sel_spans.is_empty() {
        highlight.is_some()
    } else {
        selection_highlighted
    };
    if can_clear {
        let spans_for_clear = sel_spans.clone();
        swatches = swatches.child(
            Button::new("Clear")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    if spans_for_clear.is_empty() {
                        s.set_highlight(at, None);
                    } else {
                        s.set_highlight_spans(at.book, at.chapter, &spans_for_clear, None);
                    }
                    s.close_overlay();
                })
                .build(kit),
        );
    }

    let menu_row = |key: &str, label: &str| menu_row(s, palette, key, label);

    let mut body = col()
        .padding(10.0)
        .gap(3.0)
        .child(
            menu_row("vm-copy", "Copy verse with citation").on_press_tx(
                move |s: &mut AppState, tx: &mut Tx| {
                    if let Some(txt) = s.copy_verse_citation(at) {
                        tx.copy(txt);
                        s.set_toast(format!("Copied {}", nav::format_ref(&s.books, at)));
                    }
                    s.close_overlay();
                },
            ),
        )
        .child(
            menu_row(
                "vm-bookmark",
                if bookmarked {
                    "Remove bookmark"
                } else {
                    "Bookmark verse"
                },
            )
            .on_press(move |s: &mut AppState| {
                s.toggle_bookmark(at);
                s.close_overlay();
            }),
        )
        .child(
            menu_row("vm-note", if has_note { "Edit note" } else { "Add note" }).on_press(
                move |s: &mut AppState| {
                    s.open_note_for(at);
                },
            ),
        )
        .child(h_rule(palette))
        .child(
            col()
                .gap(6.0)
                .px(8.0)
                .py(4.0)
                .child(
                    text(if highlight_spans.is_empty() {
                        "Highlight"
                    } else {
                        "Highlight selection"
                    })
                    .font(ui_text(s, 11.5, 600.0))
                    .color(palette.muted_color()),
                )
                .child(swatches),
        )
        .child(h_rule(palette));

    if has_mhc {
        body = body.child(
            menu_row("vm-mhc", "Matthew Henry’s Commentary").on_press(move |s: &mut AppState| {
                s.open_beside(TabKind::Mhc { at, follow: true });
            }),
        );
    }
    if has_tsk {
        body = body.child(
            menu_row("vm-tsk", "Treasury of Scripture Knowledge").on_press(
                move |s: &mut AppState| {
                    s.open_beside(TabKind::Tsk { at, follow: true });
                },
            ),
        );
    }
    body = body.child(
        menu_row("vm-ws", "Word Study (this chapter)").on_press(move |s: &mut AppState| {
            s.open_beside(TabKind::WordStudy {
                range: VerseRange::chapter(at.book, at.chapter),
                follow: true,
            });
        }),
    );
    body = body.child(
        menu_row("vm-structure", "Passage Structure").on_press(move |s: &mut AppState| {
            s.open_structure(at);
        }),
    );

    dialog_card("verse-menu", width, height, palette, kit)
        .h(height)
        .child(draggable_header(s, title, palette, kit))
        .child(h_rule(palette))
        .child(body.grow(1.0).min_h(0.0).scroll(ScrollSpec::default()))
}

fn render_cite_menu(
    s: &AppState,
    at: Ref,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let title = nav::format_ref(&s.books, at);
    dialog_card("cite-menu", width, height, palette, kit)
        .h(height)
        .child(draggable_header(s, title, palette, kit))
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

fn render_resource_menu(
    s: &AppState,
    menu: &ResourceMenu,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let mod_beside = menu.module.clone();
    let hw_beside = menu.headword.clone();
    let mod_tab = menu.module.clone();
    let hw_tab = menu.headword.clone();
    // A plain title: dragging here would move the popover underneath.
    dialog_card("resource-menu", width, height, palette, kit)
        .h(height)
        .child(
            text(menu.label.clone())
                .w_full()
                .px(14.0)
                .py(9.0)
                .font(ui_text(s, 13.0, 600.0))
                .color(palette.fg())
                .truncate(),
        )
        .child(h_rule(palette))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .padding(6.0)
                .gap(2.0)
                .child(menu_row(s, palette, "rm-beside", "Open beside").on_press(
                    move |s: &mut AppState| {
                        s.close_overlay();
                        s.open_beside(TabKind::Library {
                            module: mod_beside.clone(),
                            headword: hw_beside.clone(),
                        });
                    },
                ))
                .child(menu_row(s, palette, "rm-new-tab", "Open in new tab").on_press(
                    move |s: &mut AppState| {
                        s.close_overlay();
                        s.new_tab(TabKind::Library {
                            module: mod_tab.clone(),
                            headword: hw_tab.clone(),
                        });
                    },
                )),
        )
}

fn render_ws_range_picker(
    s: &AppState,
    target: WsPickTarget,
    for_guest: bool,
    width: f32,
    height: f32,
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

    let mut body = col()
        .key("ws-range-picker-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .padding(6.0)
        .scroll(ScrollSpec::default());

    let pick_row = |key: String, label: String, active: bool, val: u8| {
        row()
            .key(key)
            .w_full()
            .px(10.0)
            .py(5.0)
            .radius(6.0)
            .justify_between()
            .center_y()
            .fill(if active {
                palette.header_color()
            } else {
                palette.elevated_color()
            })
            .hover_fill(palette.border_color())
            .on_press(move |s: &mut AppState| {
                s.apply_ws_pick(target, val, for_guest);
            })
            .child(
                text(label)
                    .font(ui_text(s, 13.0, if active { 600.0 } else { 450.0 }))
                    .color(if active {
                        palette.accent_color()
                    } else {
                        palette.fg()
                    })
                    .truncate(),
            )
    };

    match target {
        WsPickTarget::FromBook | WsPickTarget::ToBook => {
            let cur_book = if target == WsPickTarget::FromBook {
                cur_range.from.book
            } else {
                cur_range.to.book
            };
            for b in &s.books {
                body = body.child(pick_row(
                    format!("ws-book-{}", b.id),
                    b.name.clone(),
                    b.id == cur_book,
                    b.id,
                ));
            }
        }
        WsPickTarget::FromChapter | WsPickTarget::ToChapter => {
            let (book, cur_ch) = if target == WsPickTarget::FromChapter {
                (cur_range.from.book, cur_range.from.chapter)
            } else {
                (cur_range.to.book, cur_range.to.chapter)
            };
            let max_ch = s
                .db
                .as_deref()
                .and_then(|c| db::max_chapter(c, book).ok())
                .unwrap_or(1)
                .max(1);
            for n in 1..=max_ch {
                body = body.child(pick_row(
                    format!("ws-ch-{book}-{n}"),
                    n.to_string(),
                    n == cur_ch,
                    n,
                ));
            }
        }
        WsPickTarget::FromVerse | WsPickTarget::ToVerse => {
            let (book, ch, cur_v) = if target == WsPickTarget::FromVerse {
                (cur_range.from.book, cur_range.from.chapter, cur_range.from.verse)
            } else {
                (cur_range.to.book, cur_range.to.chapter, cur_range.to.verse)
            };
            let max_v = s
                .db
                .as_deref()
                .and_then(|c| db::max_verse(c, book, ch).ok())
                .unwrap_or(1)
                .max(1);
            for n in 1..=max_v {
                body = body.child(pick_row(
                    format!("ws-v-{book}-{ch}-{n}"),
                    format!(":{n}"),
                    n == cur_v,
                    n,
                ));
            }
        }
    }

    dialog_card("ws-range-picker", width, height, palette, kit)
        .h(height)
        .child(body)
}

fn render_library_submenu(
    s: &AppState,
    width: f32,
    height: f32,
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

    for (group_label, kind_key) in [
        ("Lexicons", "lexicon"),
        ("Dictionaries", "dictionary"),
        ("Topics & Devotionals", "topic"),
    ] {
        let group_mods: Vec<_> = s
            .dict_modules
            .iter()
            .filter(|m| m.kind == kind_key)
            .collect();
        if group_mods.is_empty() {
            continue;
        }
        list = list.child(
            eyebrow(s, group_label, palette).px(8.0).pt(8.0).pb(4.0),
        );
        for m in group_mods {
            let mod_id = m.id.clone();
            list = list.child(
                row()
                    .key(format!("sub-lib-mod-{mod_id}"))
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .radius(6.0)
                    .hover_fill(palette.border_color())
                    .on_press(move |s: &mut AppState| {
                        open_menu_tab(
                            s,
                            TabKind::Library {
                                module: mod_id.clone(),
                                headword: None,
                            },
                        );
                    })
                    .child(
                        text(m.title.clone())
                            .font(ui_text(s, 12.5, 500.0))
                            .color(palette.fg())
                            .truncate(),
                    ),
            );
        }
    }

    dialog_card("app-menu-library-submenu", width, height, palette, kit)
        .h(height)
        .child(list)
}

fn render_library_module_picker(
    s: &AppState,
    for_guest: bool,
    width: f32,
    height: f32,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let mut list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(4.0)
        .padding(10.0)
        .scroll(ScrollSpec::default());

    for (group_label, kind_key) in [
        ("Lexicons", "lexicon"),
        ("Dictionaries", "dictionary"),
        ("Topics & Devotionals", "topic"),
    ] {
        let group_mods: Vec<_> = s
            .dict_modules
            .iter()
            .filter(|m| m.kind == kind_key)
            .collect();
        if group_mods.is_empty() {
            continue;
        }
        list = list.child(
            eyebrow(s, group_label, palette).px(8.0).pt(8.0).pb(4.0),
        );
        for m in group_mods {
            let mod_id = m.id.clone();
            list = list.child(
                row()
                    .key(format!("pick-lib-mod-{mod_id}"))
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .radius(6.0)
                    .hover_fill(palette.border_color())
                    .on_press(move |s: &mut AppState| {
                        if for_guest {
                            s.open_beside(TabKind::Library {
                                module: mod_id.clone(),
                                headword: None,
                            });
                        } else {
                            s.select_library_module(&mod_id, false);
                            s.close_overlay();
                        }
                    })
                    .child(
                        text(m.title.clone())
                            .font(ui_text(s, 13.0, 500.0))
                            .color(palette.fg()),
                    ),
            );
        }
    }

    dialog_card("lib-mod-picker", width, height, palette, kit)
        .h(height)
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .child(
                    text("Choose Library Work")
                        .font(ui_text(s, 14.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .help("Close")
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

/// Pull "See H433" / "See 430" cross-references out of a Strong's definition.
pub fn split_see_also(definition: &str, default_lang: &str) -> (String, Vec<String>) {
    let lang0 = if default_lang.eq_ignore_ascii_case("G") {
        "G"
    } else {
        "H"
    };
    let mut kept_lines = Vec::new();
    let mut codes = Vec::new();
    for line in definition.lines() {
        let trimmed = line.trim();
        let rest_opt = trimmed
            .strip_prefix("See ")
            .or_else(|| trimmed.strip_prefix("see "));
        if let Some(rest) = rest_opt {
            let token = rest.trim().trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
            let parsed = if let Some(num) = token.strip_prefix(['H', 'h', 'G', 'g']) {
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    let prefix = if token.starts_with(['G', 'g']) { "G" } else { "H" };
                    Some(format!("{prefix}{num}"))
                } else {
                    None
                }
            } else if !token.is_empty() && token.chars().all(|c| c.is_ascii_digit()) {
                Some(format!("{lang0}{token}"))
            } else {
                None
            };
            if let Some(code) = parsed {
                if !codes.contains(&code) {
                    codes.push(code);
                }
                continue;
            }
        }
        kept_lines.push(line);
    }
    (kept_lines.join("\n").trim().to_string(), codes)
}

pub fn handle_cite_click(s: &mut AppState, id: &str, _tx: &mut Tx) {
    if let Some(at) = parse_cite_id(id).filter(|&at| s.references().contains(at)) {
        if s.current_tab().kind.is_passage() {
            s.navigate_to(at, true);
        } else {
            s.open_beside(TabKind::Passage { at });
        }
    }
}

pub fn handle_cite_secondary(s: &mut AppState, id: &str, press: PointerPress, _tx: &mut Tx) {
    if let Some(at) = parse_cite_id(id).filter(|&at| s.references().contains(at)) {
        s.popover_drag = [0.0, 0.0];
        s.overlay = Overlay::CiteMenu {
            at,
            pos: [press.x, press.y],
        };
    }
}
