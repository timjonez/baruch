//! KJV chapter reader view with per-pane navigation bar, calm centered reading column,
//! invisible edge resize handles, prose/verse modes, clickable Strong's words, TSK
//! superscripts, translator note daggers, and verse actions.

use crate::icons;
use crate::nav::{self, Ref};
use crate::rich_text;
use crate::state::{AppState, ChapterCache, Overlay, RefPart, Tab, reading_line};
use crate::theme::Palette;
use crate::views::{dropdown_button, eyebrow, guest_actions, h_rule, pane_bar_h, ui_text};
use crate::workspace::TabKind;
use rune::{Cursor, El, Phase, PointerPress, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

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
        .h(pane_bar_h(s))
        .px(12.0)
        .center_y()
        .justify_between()
        .fill(palette.bg())
        .child(
            row()
                .w(0.0)
                .grow(1.0)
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
                .child(book_chapter_pickers(s, &book_name, at, is_guest, ControlSize::Regular, kit))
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
        // Equal-growth group matching the history group keeps book/chapter centered;
        // in the side pane it carries the pane actions.
        .child({
            let end = row().w(0.0).grow(1.0).center_y().justify_end();
            if is_guest {
                end.child(guest_actions(tab, true, kit))
            } else {
                end
            }
        });

    // Only the pane whose word was clicked marks it.
    let open_word_idx = match &s.overlay {
        Overlay::WordLookup(wl) if s.reading_guest == is_guest => Some(wl.word_idx),
        _ => None,
    };

    let continuous = s.config.continuous && !tab.reel.is_empty();
    let mut column = col()
        .key(format!("passage-col-{}", tab.id))
        .w_full()
        .max_w(col_w)
        .px(28.0)
        .pt(28.0)
        .pb(56.0);
    if continuous {
        // Chapters joining either end land at once, so nothing slides under the reader.
        column = column.instant_changes();
        let last = tab.reel.len() - 1;
        for (i, ch) in tab.reel.iter().enumerate() {
            let active = (ch.book, ch.chapter) == (at.book, at.chapter);
            let (book, chapter) = (ch.book, ch.chapter);
            let mut section = col()
                .key(format!("reel-{}-{book}-{chapter}", tab.id))
                .w_full()
                .on_layout_tx(move |s: &mut AppState, rect: [f32; 4], tx: &mut Tx| {
                    if !s.reel_section_moved(is_guest, book, chapter, rect) {
                        tx.live_only();
                    }
                });
            if i > 0 {
                section = section.pt((20.0 * s.ui_scale()).round());
            }
            // Load the neighbouring chapter once an end of the reel is on screen, before
            // the reader reaches it. One added above keeps the text in view where it was.
            if i == 0 || i == last {
                let key = format!("reel-{}-{book}-{chapter}", tab.id);
                let (first, last) = (i == 0, i == last);
                section = section.on_visible(move |s: &mut AppState, on: bool, tx: &mut Tx| {
                    if !on {
                        return;
                    }
                    tx.instant();
                    if first && s.extend_reel(is_guest, false) {
                        tx.keep_on_screen(key.clone());
                    }
                    if last {
                        s.extend_reel(is_guest, true);
                    }
                });
            }
            let body = chapter_body(
                s,
                tab,
                ch,
                if active { at.verse } else { 0 },
                active.then_some(open_word_idx).flatten(),
                if active { &tab.highlight_ranges } else { &[] },
                is_guest,
                Some((book, chapter)),
                palette,
            );
            column = column.child(
                section
                    .child(chapter_marker(s, book, chapter, i == 0, palette))
                    .child(body),
            );
        }
    } else if let Some(ch) = &tab.chapter {
        column = column
            .child(chapter_heading(s, &book_name, at.chapter, in_split, palette))
            .child(chapter_body(
                s,
                tab,
                ch,
                at.verse,
                open_word_idx,
                &tab.highlight_ranges,
                is_guest,
                None,
                palette,
            ));
    } else {
        column = column.child(
            text("Loading chapter…")
                .font(ui_text(s, 14.0, 400.0))
                .color(palette.muted_color()),
        );
    }

    let mut content_row = row().w_full().justify_center().items_stretch();
    if show_handles {
        content_row = content_row
            .child(column_resize_handle("col-handle-left", -1.0, palette))
            .child(column)
            .child(column_resize_handle("col-handle-right", 1.0, palette));
    } else {
        content_row = content_row.child(column);
    }

    // A new key per reel opens a jump at the top of its chapter.
    let scroll_key = if continuous {
        format!("passage-scroll-{}-{}", tab.id, tab.reel_gen)
    } else {
        format!("passage-scroll-{}", tab.id)
    };
    let tab_id = tab.id;
    let mut scroll_area = col()
        .key(scroll_key.clone())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default());
    if continuous {
        // The viewport forgets its offset whenever it leaves the screen (another tab, a
        // split opening or closing), so put the reader back on their chapter.
        scroll_area = scroll_area.on_mount(move |s: &mut AppState, tx: &mut Tx| {
            restore_reel_spot(s, is_guest, tab_id, tx);
        });
    } else {
        let content_key = format!("{}-{}", at.book, at.chapter);
        let track_map = tab.scroll_offsets.clone();
        let track_content = content_key.clone();
        let restore_key = scroll_key.clone();
        scroll_area = scroll_area
            .on_scroll_offset(move |pos| {
                track_map
                    .borrow_mut()
                    .insert("passage", (track_content.clone(), pos.offset[1]));
            })
            .on_mount(move |s: &mut AppState, tx: &mut Tx| {
                tx.live_only();
                let Some(pane) = s.pane_mut(is_guest).filter(|p| p.id == tab_id) else {
                    return;
                };
                if pane.verse_jump.is_some() {
                    return;
                }
                if let Some((saved_content, y)) = pane.scroll_offsets.borrow().get("passage") {
                    if saved_content == &content_key && *y > 0.0 {
                        tx.scroll_to_y(restore_key.clone(), *y);
                    }
                }
            });
    }
    let scroll_area = scroll_area
        .on_layout_tx(move |s: &mut AppState, rect: [f32; 4], tx: &mut Tx| {
            if let Some(pane) = s.pane_mut(is_guest) {
                pane.reel_view = [rect[1], rect[3]];
            }
            tx.live_only();
        })
        .child(content_row);

    let mut pane = col()
        .key(format!("passage-pane-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(nav_bar)
        .child(h_rule(palette))
        .child(scroll_area);
    if let Some(jump) = verse_jump(tab, at, continuous, is_guest, scroll_key) {
        pane = pane.child(jump);
    }
    pane
}

/// Scrolls a remounted reel back to the reader's last place, unless a navigation is
/// about to land its own verse.
fn restore_reel_spot(s: &mut AppState, is_guest: bool, tab_id: u64, tx: &mut Tx) {
    let Some(pane) = s.pane_mut(is_guest).filter(|p| p.id == tab_id) else {
        tx.live_only();
        return;
    };
    let spot = pane.reel_spot.filter(|spot| {
        pane.verse_jump.is_none()
            && pane.reel.iter().any(|c| (c.book, c.chapter) == (spot.book, spot.chapter))
    });
    let Some(spot) = spot else {
        tx.live_only();
        return;
    };
    tx.instant();
    tx.scroll_key_to(format!("reel-{tab_id}-{}-{}", spot.book, spot.chapter), spot.dy);
}

/// Once a navigation's chapter is on screen, an empty element that scrolls the passage
/// to the verse it asked for on its first layout (after the viewport has reported its
/// size): verse 1 opens at the top of the chapter, any other verse lands on the
/// reading line.
fn verse_jump(tab: &Tab, at: Ref, continuous: bool, is_guest: bool, scroll_key: String) -> Option<El> {
    let jump = tab.verse_jump.filter(|jump| jump.at == at)?;
    let shown = |c: &&ChapterCache| (c.book, c.chapter) == (at.book, at.chapter);
    let ch = if continuous {
        tab.reel.iter().find(shown)?
    } else {
        tab.chapter.as_ref().filter(shown)?
    };
    let anchor = rich_text::verse_anchor_key(&passage_text_key(tab.id, ch), at.verse);
    let tab_id = tab.id;
    // The reel may grow a chapter above this one, so verse 1 lands on its own section
    // rather than the top of the scroll.
    let section = continuous.then(|| format!("reel-{tab_id}-{}-{}", at.book, at.chapter));
    Some(
        el().key(format!("verse-jump-{tab_id}"))
            .on_layout_tx(move |s: &mut AppState, _: [f32; 4], tx: &mut Tx| {
                let Some(pane) = s
                    .pane_mut(is_guest)
                    .filter(|p| p.id == tab_id && p.verse_jump == Some(jump))
                else {
                    tx.live_only();
                    return;
                };
                pane.verse_jump = None;
                if jump.highlight {
                    pane.show_verse_highlight(at, tx);
                }
                if at.verse <= 1 {
                    match &section {
                        Some(section) => tx.scroll_key_to(section.clone(), 0.0),
                        None => tx.scroll_to_instant(scroll_key.clone(), 0.0, 0.0),
                    }
                    return;
                }
                // Just above the line so the verse straddles it and a continuous reel
                // keeps reading this chapter.
                let height = pane.reel_view[1];
                let line = if height > 0.0 { reading_line(height) - 12.0 } else { 48.0 };
                tx.scroll_key_to(anchor.clone(), line.max(0.0));
            }),
    )
}

/// One chapter's text. A click or right-click first records its pane (main or
/// side), and in a continuous reel (`reel` names the chapter) makes that chapter
/// the pane's passage, so word, note, and verse actions read the chapter that
/// was clicked.
#[allow(clippy::too_many_arguments)]
fn chapter_body(
    s: &AppState,
    tab: &Tab,
    ch: &ChapterCache,
    current_verse: u8,
    open_word_idx: Option<usize>,
    highlight_ranges: &[(i32, i32)],
    is_guest: bool,
    reel: Option<(u8, u8)>,
    palette: &Palette,
) -> El {
    let enter = move |s: &mut AppState| {
        s.reading_guest = is_guest;
        if let Some((book, chapter)) = reel {
            s.enter_reel_chapter(is_guest, book, chapter);
        }
    };
    let verse_highlight = tab
        .verse_highlight
        .as_ref()
        .filter(|cue| (cue.at.book, cue.at.chapter) == (ch.book, ch.chapter))
        .map(|cue| (cue.at.verse, palette.verse_highlight_bg(cue.strength)));
    rich_text::render_chapter_text(
        &passage_text_key(tab.id, ch),
        &ch.layout,
        s.config.font_size,
        palette,
        current_verse,
        &ch.marks,
        open_word_idx,
        highlight_ranges,
        verse_highlight,
        move |s: &mut AppState, link_id: &str, tx: &mut Tx| {
            enter(s);
            handle_chapter_link(s, link_id, tx.link_rect());
        },
        move |s: &mut AppState, link_id: &str, press: PointerPress, tx: &mut Tx| {
            enter(s);
            handle_chapter_secondary(s, link_id, [press.x, press.y], tx);
        },
    )
    .on_secondary_press(move |s: &mut AppState, press: PointerPress, tx: &mut Tx| {
        enter(s);
        s.popover_drag = [0.0, 0.0];
        s.popover_size = None;
        let spans = selected_spans_from_tx(s, tx);
        let verse = spans
            .first()
            .map(|x| x.0)
            .unwrap_or_else(|| s.reading_ref().verse);
        s.open_verse_menu(verse, [press.x, press.y], spans);
    })
}

/// Book and chapter dropdowns shared by reading panes, the launcher, and marks lists.
/// Keys anchor the picker popovers, so only one set per pane is on screen.
pub fn book_chapter_pickers(
    s: &AppState,
    book_name: &str,
    at: Ref,
    is_guest: bool,
    size: ControlSize,
    kit: &Kit,
) -> El {
    let book_open =
        matches!(s.overlay, Overlay::BookPicker { for_guest, .. } if for_guest == is_guest);
    row()
        .gap(6.0)
        .center_y()
        .child(
            dropdown_button(s, book_name.to_owned(), book_open, size, kit)
                .help("Book")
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
        .child(ref_number_picker(s, RefPart::Chapter, at, is_guest, size, kit))
}

pub fn ref_number_picker_key(part: RefPart, is_guest: bool) -> &'static str {
    match (part, is_guest) {
        (RefPart::Chapter, false) => "chapter-picker-btn",
        (RefPart::Chapter, true) => "chapter-picker-btn-guest",
        (RefPart::Verse, false) => "verse-picker-btn",
        (RefPart::Verse, true) => "verse-picker-btn-guest",
    }
}

pub fn ref_number_picker(
    s: &AppState,
    part: RefPart,
    at: Ref,
    is_guest: bool,
    size: ControlSize,
    kit: &Kit,
) -> El {
    let (label, help) = match part {
        RefPart::Chapter => (at.chapter.to_string(), "Chapter"),
        RefPart::Verse => (format!(":{}", at.verse), "Verse"),
    };
    let open = matches!(
        s.overlay,
        Overlay::RefNumberPicker { part: current, for_guest, .. }
            if current == part && for_guest == is_guest
    );
    dropdown_button(s, label, open, size, kit)
        .help(help)
        .on_press(move |s: &mut AppState| {
            s.close_overlay();
            if !open {
                s.overlay = Overlay::RefNumberPicker {
                    part,
                    at,
                    for_guest: is_guest,
                };
            }
        })
        .build(kit)
        .key(ref_number_picker_key(part, is_guest))
}

/// Title for the top of a chapter: "Psalm 23" in the Psalms, otherwise "Chapter 3".
pub fn chapter_title(book_name: &str, chapter: u8) -> String {
    if book_name.eq_ignore_ascii_case("psalms") {
        format!("Psalm {chapter}")
    } else {
        format!("Chapter {chapter}")
    }
}

/// Book-style chapter opener: a tracked small-caps book name over a display-serif
/// chapter title, finished with a short accent rule. Scales with Text Size.
fn chapter_heading(s: &AppState, book_name: &str, chapter: u8, in_split: bool, palette: &Palette) -> El {
    let title_scale = if in_split { 1.55 } else { 1.85 };
    col()
        .key(format!("chapter-heading-{book_name}-{chapter}"))
        .w_full()
        .items_center()
        .gap((6.0 * s.ui_scale()).round())
        .pb((26.0 * s.ui_scale()).round())
        .child(eyebrow(s, book_name, palette))
        .child(
            text(chapter_title(book_name, chapter))
                .font(rich_text::serif_display(s.config.font_size, title_scale, 500.0))
                .color(palette.fg()),
        )
        .child(
            el().mt((8.0 * s.ui_scale()).round())
                .w((28.0 * s.ui_scale()).round())
                .h(2.0)
                .radius(1.0)
                .fill(palette.accent_color()),
        )
}

/// Continuous reading's chapter marker: the chapter number in small, faint type,
/// with the book name on the topmost one, so chapters run on like one text.
fn chapter_marker(s: &AppState, book: u8, chapter: u8, show_book: bool, palette: &Palette) -> El {
    let label = if show_book {
        nav::format_chapter(&s.books, book, chapter)
    } else {
        chapter.to_string()
    };
    row()
        .key(format!("chapter-marker-{book}-{chapter}"))
        .w_full()
        .justify_center()
        .pb((8.0 * s.ui_scale()).round())
        .child(
            text(label)
                .font(ui_text(s, 11.0, 500.0))
                .color(palette.faint_color()),
        )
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

fn passage_text_key(tab_id: u64, ch: &ChapterCache) -> String {
    format!(
        "passage-text-{}-{}-{}-{}",
        tab_id, ch.book, ch.chapter, ch.paragraphs
    )
}

fn selected_spans_from_tx(s: &AppState, tx: &Tx) -> Vec<(u8, i32, i32)> {
    let Some(sel) = tx.text_selection() else {
        return Vec::new();
    };
    let pane = s.reading_pane();
    let Some(ch) = pane.chapter.as_ref() else {
        return Vec::new();
    };
    let expected_key = passage_text_key(pane.id, ch);
    let Some(st) = sel
        .texts()
        .iter()
        .find(|t| t.key() == Some(expected_key.as_str()) && t.is_selected())
    else {
        return Vec::new();
    };
    let byte_range = st.range();
    let text = &ch.layout.text;
    let bs = byte_range.start.min(text.len());
    let be = byte_range.end.min(text.len());
    if be <= bs {
        return Vec::new();
    }
    let char_start = text[..bs].chars().count() as i32;
    let char_end = char_start + text[bs..be].chars().count() as i32;
    let mut out = Vec::new();
    for &(v, body_start) in &ch.layout.verse_body {
        let Some(&(_, v_end)) = ch.layout.verse_end.iter().find(|(vv, _)| *vv == v) else {
            continue;
        };
        let ov_s = char_start.max(body_start);
        let ov_e = char_end.min(v_end);
        if ov_e > ov_s {
            out.push((v, ov_s - body_start, ov_e - body_start));
        }
    }
    out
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
                .reading_pane()
                .chapter
                .as_ref()
                .and_then(|c| c.layout.notes.get(idx))
                .map(|n| n.text.clone());
            if let Some(text) = note {
                s.overlay = Overlay::TranslatorNote {
                    verse: s.reading_ref().verse,
                    text,
                    rect,
                };
            }
        }
    } else if let Some(v_str) = link_id.strip_prefix("verse:") {
        if let Ok(v) = v_str.parse::<u8>() {
            let at = Ref {
                verse: v,
                ..s.reading_ref()
            };
            let reading_guest = s.reading_guest;
            if let Some(TabKind::Passage { at: cur }) = s.pane_mut(reading_guest).map(|p| &mut p.kind) {
                *cur = at;
            }
            let pos = rect.map(|r| [r[0], r[1] + r[3]]).unwrap_or([200.0, 140.0]);
            s.open_verse_menu(v, pos, Vec::new());
        }
    }
}

fn handle_chapter_secondary(s: &mut AppState, link_id: &str, pos: [f32; 2], tx: &Tx) {
    s.popover_drag = [0.0, 0.0];
    s.popover_size = None;
    let spans = selected_spans_from_tx(s, tx);
    if let Some(v_str) = link_id.strip_prefix("verse:") {
        if let Ok(v) = v_str.parse::<u8>() {
            s.open_verse_menu(v, pos, spans);
            return;
        }
    }
    if let Some(idx_str) = link_id.strip_prefix("word:") {
        if let Ok(idx) = idx_str.parse::<usize>() {
            let verse = s.reading_pane().chapter.as_ref().and_then(|c| {
                let sp = c.layout.words.get(idx)?.span;
                crate::layout::verse_at_offset(&c.layout.verse_start, sp.start)
            });
            if let Some(v) = verse {
                s.open_verse_menu(v, pos, spans);
                return;
            }
        }
    }
    let verse = spans
        .first()
        .map(|x| x.0)
        .unwrap_or_else(|| s.reading_ref().verse);
    s.open_verse_menu(verse, pos, spans);
}

#[cfg(test)]
mod tests {
    use super::chapter_title;

    #[test]
    fn psalms_are_titled_as_single_psalms() {
        assert_eq!(chapter_title("Psalms", 23), "Psalm 23");
        assert_eq!(chapter_title("psalms", 1), "Psalm 1");
    }

    #[test]
    fn other_books_use_chapter() {
        assert_eq!(chapter_title("John", 3), "Chapter 3");
        assert_eq!(chapter_title("Proverbs", 31), "Chapter 31");
    }
}
