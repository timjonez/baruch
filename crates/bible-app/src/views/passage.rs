//! KJV chapter reader view with per-pane navigation bar, calm centered reading column,
//! invisible edge resize handles, prose/verse modes, clickable Strong's words, TSK
//! superscripts, translator note daggers, and verse actions.

use crate::icons;
use crate::nav::Ref;
use crate::rich_text;
use crate::state::{AppState, Overlay, Tab};
use crate::theme::Palette;
use crate::views::{h_rule, ui_text};
use crate::workspace::TabKind;
use rune::{Cursor, El, Phase, PointerPress, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

pub fn render_passage(
    s: &AppState,
    tab: &Tab,
    at: Ref,
    is_guest: bool,
    in_split: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let col_w = s.effective_column_width();
    let show_handles = !is_guest && !in_split;
    let book_name = s
        .books
        .iter()
        .find(|b| b.id == at.book)
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "Genesis".into());
    let can_back = tab.history.can_back();
    let can_fwd = tab.history.can_forward();

    // Per-pane navigation bar: history arrows on left, centered < [Book] [Chapter] >
    let nav_bar = row()
        .key("toolbar")
        .w_full()
        .h((40.0 * s.ui_scale()).round())
        .px(12.0)
        .center_y()
        .justify_between()
        .fill(palette.bg())
        .child(
            row()
                .gap(2.0)
                .center_y()
                .child(
                    IconButton::new(&icons::ARROW_LEFT)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .disabled(!can_back)
                        .help("Back in history (Alt+Shift+←)")
                        .on_press(move |s: &mut AppState| s.history_back_pane(is_guest))
                        .build(kit)
                        .key("nav-back"),
                )
                .child(
                    IconButton::new(&icons::ARROW_RIGHT)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .disabled(!can_fwd)
                        .help("Forward in history (Alt+Shift+→)")
                        .on_press(move |s: &mut AppState| s.history_forward_pane(is_guest))
                        .build(kit)
                        .key("nav-forward"),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    IconButton::new(&icons::CHEVRON_LEFT)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .help("Previous chapter (Alt+←)")
                        .on_press(move |s: &mut AppState| s.step_chapter_pane(is_guest, false))
                        .build(kit)
                        .key("prev-chapter"),
                )
                .child(
                    Button::new(format!("{book_name} ▾"))
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Regular)
                        .on_press(move |s: &mut AppState| {
                            if matches!(s.overlay, Overlay::BookPicker { .. }) {
                                s.close_overlay();
                            } else {
                                let mut filter = TextEdit::new("");
                                filter.focused = true;
                                s.overlay = Overlay::BookPicker {
                                    filter,
                                    for_guest: is_guest,
                                };
                            }
                        })
                        .build(kit)
                        .key(if is_guest {
                            "book-picker-btn-guest"
                        } else {
                            "book-picker-btn"
                        }),
                )
                .child(
                    Button::new(format!("{} ▾", at.chapter))
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Regular)
                        .on_press(move |s: &mut AppState| {
                            if matches!(s.overlay, Overlay::ChapterPicker { .. }) {
                                s.close_overlay();
                            } else {
                                s.overlay = Overlay::ChapterPicker {
                                    book: at.book,
                                    for_guest: is_guest,
                                };
                            }
                        })
                        .build(kit)
                        .key(if is_guest {
                            "chapter-picker-btn-guest"
                        } else {
                            "chapter-picker-btn"
                        }),
                )
                .child(
                    IconButton::new(&icons::CHEVRON_RIGHT)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .help("Next chapter (Alt+→)")
                        .on_press(move |s: &mut AppState| s.step_chapter_pane(is_guest, true))
                        .build(kit)
                        .key("next-chapter"),
                ),
        )
        .child(el().w(60.0)); // balance left history arrows so book/chapter stays visually centered

    let open_word_idx = match &s.overlay {
        Overlay::WordLookup(wl) => Some(wl.word_idx),
        _ => None,
    };

    let body = if let Some(ch) = &tab.chapter {
        let key = format!(
            "passage-text-{}-{}-{}-{}",
            tab.id, ch.book, ch.chapter, ch.paragraphs
        );
        rich_text::render_chapter_text(
            &key,
            &ch.layout,
            s.config.font_size,
            palette,
            at.verse,
            &ch.marks,
            open_word_idx,
            &tab.highlight_ranges,
            move |s: &mut AppState, link_id: &str, tx: &mut Tx| {
                handle_chapter_link(s, link_id, tx.link_rect());
            },
            move |s: &mut AppState, link_id: &str, press: PointerPress, _tx: &mut Tx| {
                handle_chapter_secondary(s, link_id, [press.x, press.y]);
            },
        )
    } else {
        text("Loading chapter…")
            .font(ui_text(s, 14.0, 400.0))
            .color(palette.muted_color())
    };

    let column = col()
        .key(format!("passage-col-{}", tab.id))
        .w_full()
        .max_w(col_w)
        .px(28.0)
        .pt(20.0)
        .pb(48.0)
        .child(body);

    let mut content_row = row().w_full().justify_center().items_stretch();
    if show_handles {
        content_row = content_row
            .child(column_resize_handle("col-handle-left", -1.0, palette))
            .child(column)
            .child(column_resize_handle("col-handle-right", 1.0, palette));
    } else {
        content_row = content_row.child(column);
    }

    let scroll_area = col()
        .key(format!("passage-scroll-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(content_row);

    col()
        .key(format!("passage-pane-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(nav_bar)
        .child(h_rule(palette))
        .child(scroll_area)
}

/// Subtle vertical edge guide along each side of the reading column (drag to widen/narrow).
pub fn column_resize_handle(key: &str, sign: f32, palette: &Palette) -> El {
    row()
        .key(key.to_owned())
        .w(14.0)
        .h_full()
        .justify_center()
        .hover_group()
        .cursor(Cursor::ResizeEw)
        .help("Drag to set the column width")
        .on_drag(move |s: &mut AppState, drag, _: &mut Tx| match drag.phase {
            Phase::Down => s.drag_start_col_w = s.effective_column_width(),
            Phase::Move | Phase::Up => {
                let next = (s.drag_start_col_w + drag.dx * sign * 2.0).round() as i32;
                s.set_column_width(next);
            }
        })
        .child(
            el().w(1.0)
                .h_full()
                .fill(palette.column_edge_color())
                .group_fill(palette.accent_color()),
        )
}

fn handle_chapter_link(s: &mut AppState, link_id: &str, rect: Option<[f32; 4]>) {
    s.popover_drag = [0.0, 0.0];
    if let Some(idx_str) = link_id.strip_prefix("word:") {
        if let Ok(idx) = idx_str.parse::<usize>() {
            s.open_word_lookup(idx, rect);
        }
    } else if let Some(idx_str) = link_id.strip_prefix("tsk:") {
        if let Ok(idx) = idx_str.parse::<usize>() {
            s.open_tsk_popover(idx, rect);
        }
    } else if let Some(idx_str) = link_id.strip_prefix("note:") {
        if let Ok(idx) = idx_str.parse::<usize>() {
            let note = s
                .current_tab()
                .chapter
                .as_ref()
                .and_then(|c| c.layout.notes.get(idx))
                .map(|n| n.text.clone());
            if let Some(text) = note {
                s.overlay = Overlay::TranslatorNote {
                    verse: s.active_ref().verse,
                    text,
                    rect,
                };
            }
        }
    } else if let Some(v_str) = link_id.strip_prefix("verse:") {
        if let Ok(v) = v_str.parse::<u8>() {
            let at = Ref {
                verse: v,
                ..s.active_ref()
            };
            if let TabKind::Passage { at: cur } = &mut s.current_tab_mut().kind {
                *cur = at;
            }
            let pos = rect.map(|r| [r[0], r[1] + r[3]]).unwrap_or([200.0, 140.0]);
            s.open_verse_menu(v, pos);
        }
    }
}

fn handle_chapter_secondary(s: &mut AppState, link_id: &str, pos: [f32; 2]) {
    s.popover_drag = [0.0, 0.0];
    if let Some(v_str) = link_id.strip_prefix("verse:") {
        if let Ok(v) = v_str.parse::<u8>() {
            s.open_verse_menu(v, pos);
            return;
        }
    }
    if let Some(idx_str) = link_id.strip_prefix("word:") {
        if let Ok(idx) = idx_str.parse::<usize>() {
            let verse = s.current_tab().chapter.as_ref().and_then(|c| {
                let sp = c.layout.words.get(idx)?.span;
                crate::layout::verse_at_offset(&c.layout.verse_start, sp.start)
            });
            if let Some(v) = verse {
                s.open_verse_menu(v, pos);
                return;
            }
        }
    }
    s.open_verse_menu(s.active_ref().verse, pos);
}
