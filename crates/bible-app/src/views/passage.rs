//! KJV chapter reader view with resizable reading column, prose/verse modes,
//! clickable Strong's words, TSK superscripts, translator note daggers, and verse actions.

use crate::icons;
use crate::nav::{self, Ref};
use crate::rich_text;
use crate::state::{AppState, Overlay, Tab};
use crate::theme::Palette;
use crate::workspace::TabKind;
use rune::tok::TextStyle;
use rune::{El, PointerPress, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

pub fn render_passage(
    s: &AppState,
    tab: &Tab,
    at: Ref,
    is_guest: bool,
    in_split: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let chapter_title = nav::format_chapter(&s.books, at.book, at.chapter);
    let col_w = s.effective_column_width();
    let show_handles = !is_guest && !in_split;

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
            .font(TextStyle::new(14.0, 400.0))
            .color(palette.muted_color())
    };

    let header = row()
        .w_full()
        .justify_between()
        .center_y()
        .pb(16.0)
        .child(
            text(chapter_title)
                .font(
                    TextStyle::new((s.config.font_size as f32 * 1.45).max(20.0), 600.0)
                        .family(rich_text::SERIF_FAMILY),
                )
                .color(palette.fg()),
        )
        .child(
            row()
                .gap(6.0)
                .child(
                    Button::new("Henry")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Mini)
                        .on_press(move |s: &mut AppState| {
                            s.open_beside(TabKind::Mhc { at, follow: true });
                        })
                        .build(kit)
                        .key(format!("passage-open-mhc-{}", tab.id)),
                )
                .child(
                    Button::new("Treasury")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Mini)
                        .on_press(move |s: &mut AppState| {
                            s.open_beside(TabKind::Tsk { at, follow: true });
                        })
                        .build(kit)
                        .key(format!("passage-open-tsk-{}", tab.id)),
                ),
        );

    let footer = row()
        .w_full()
        .pt(28.0)
        .pb(48.0)
        .justify_between()
        .child(
            Button::new("Previous chapter")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .icon(&icons::CHEVRON_LEFT)
                .on_press(|s: &mut AppState| s.step_chapter(false))
                .build(kit)
                .key(format!("passage-prev-{}", tab.id)),
        )
        .child(
            Button::new("Next chapter")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .icon(&icons::CHEVRON_RIGHT)
                .on_press(|s: &mut AppState| s.step_chapter(true))
                .build(kit)
                .key(format!("passage-next-{}", tab.id)),
        );

    let column = col()
        .key(format!("passage-col-{}", tab.id))
        .w_full()
        .max_w(col_w)
        .px(24.0)
        .pt(24.0)
        .child(header)
        .child(body)
        .child(footer);

    let mut content_row = row().w_full().justify_center().items_start();
    if show_handles {
        content_row = content_row
            .child(column_resize_handle("col-handle-left", -1.0, palette))
            .child(column)
            .child(column_resize_handle("col-handle-right", 1.0, palette));
    } else {
        content_row = content_row.child(column);
    }

    col()
        .key(format!("passage-scroll-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(content_row)
}

fn column_resize_handle(key: &str, sign: f32, palette: &Palette) -> El {
    el()
        .key(key.to_owned())
        .w(3.0)
        .h(96.0)
        .mt(88.0)
        .radius(2.0)
        .fill(palette.border_color().alpha(0.35))
        .on_drag(move |s: &mut AppState, drag, _: &mut Tx| {
            let cur = s.effective_column_width();
            let next = (cur + drag.dx * sign * 2.0).round() as i32;
            s.set_column_width(next);
        })
}

fn handle_chapter_link(s: &mut AppState, link_id: &str, rect: Option<[f32; 4]>) {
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
