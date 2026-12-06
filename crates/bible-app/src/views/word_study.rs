//! Word Study view: English word frequency, keyness, and Strong's breakdown
//! over any verse range, with one-line range pickers and follow-chapter mode.

use crate::nav::{self, VerseRange};
use crate::state::{self, AppState, Overlay, Tab};
use crate::theme::Palette;
use crate::views::h_rule;
use bible_app_db::{Baseline, WordGroup};
use rune::tok::TextStyle;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

pub fn render_word_study(
    s: &AppState,
    tab: &Tab,
    range: VerseRange,
    _follow: bool,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let ws = &tab.word_study;
    let range_label = nav::format_range(
        &s.books,
        range,
        |b| {
            s.db.as_deref()
                .and_then(|c| bible_app_db::max_chapter(c, b).ok())
                .unwrap_or(1)
        },
        |b, ch| {
            s.db.as_deref()
                .and_then(|c| bible_app_db::max_verse(c, b, ch).ok())
                .unwrap_or(1)
        },
    );

    let start_book_name = s
        .books
        .iter()
        .find(|b| b.id == range.from.book)
        .map(|b| b.abbrev.clone())
        .unwrap_or_else(|| "Gen".into());
    let end_book_name = s
        .books
        .iter()
        .find(|b| b.id == range.to.book)
        .map(|b| b.abbrev.clone())
        .unwrap_or_else(|| start_book_name.clone());

    let range_bar = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .wrap()
        .child(
            text("Range:")
                .font(TextStyle::new(12.5, 600.0))
                .color(palette.muted_color()),
        )
        .child(
            Button::new(format!(
                "{start_book_name} {}:{}",
                range.from.chapter, range.from.verse
            ))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Mini)
            .on_press(move |s: &mut AppState| {
                s.overlay = Overlay::WordStudyRangePicker {
                    is_end: false,
                    picking_book: true,
                    for_guest: is_guest,
                };
            })
            .build(kit),
        )
        .child(
            text("–")
                .font(TextStyle::new(12.5, 500.0))
                .color(palette.muted_color()),
        )
        .child(
            Button::new(format!("{end_book_name} {}", range.to.chapter))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Mini)
                .on_press(move |s: &mut AppState| {
                    s.overlay = Overlay::WordStudyRangePicker {
                        is_end: true,
                        picking_book: true,
                        for_guest: is_guest,
                    };
                })
                .build(kit),
        )
        .child(
            text(range_label)
                .font(TextStyle::new(12.0, 400.0))
                .color(palette.muted_color()),
        );

    let mut opts_bar = row().w_full().gap(4.0).wrap().center_y();
    for group in [WordGroup::Form, WordGroup::Family, WordGroup::Strongs] {
        let active = ws.opts.group == group;
        opts_bar = opts_bar.child(
            Button::new(state::word_group_label(group))
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Mini)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.group = group);
                })
                .build(kit),
        );
    }
    opts_bar = opts_bar
        .child(
            Button::new(if ws.opts.hide_common {
                "Hide common: On"
            } else {
                "Hide common"
            })
            .variant(if ws.opts.hide_common {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .control_size(ControlSize::Mini)
            .on_press(move |s: &mut AppState| {
                s.update_word_study_opts(is_guest, |o| o.hide_common = !o.hide_common);
            })
            .build(kit),
        )
        .child(
            Button::new(if ws.opts.supplied {
                "Supplied: On"
            } else {
                "Supplied"
            })
            .variant(if ws.opts.supplied {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .control_size(ControlSize::Mini)
            .on_press(move |s: &mut AppState| {
                s.update_word_study_opts(is_guest, |o| o.supplied = !o.supplied);
            })
            .build(kit),
        )
        .child(
            Button::new(state::baseline_label(ws.opts.baseline))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Mini)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| {
                        o.baseline = match o.baseline {
                            Baseline::Book => Baseline::Bible,
                            Baseline::Bible => Baseline::Book,
                        };
                    });
                })
                .build(kit),
        );

    let summary = text(format!(
        "{} words across {} verses · {} distinct entries",
        ws.stats.words,
        ws.stats.verses,
        ws.stats.rows.len()
    ))
    .font(TextStyle::new(12.0, 500.0))
    .color(palette.muted_color());

    let header = col()
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .child(range_bar)
        .child(opts_bar)
        .child(summary);

    let mut table = col()
        .key(format!("ws-table-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(12.0)
        .gap(4.0)
        .scroll(rune::ScrollSpec::default());

    table = table
        .child(
            row()
                .w_full()
                .px(10.0)
                .py(6.0)
                .justify_between()
                .child(
                    text("Word / Strong’s")
                        .font(TextStyle::new(12.0, 600.0))
                        .color(palette.muted_color()),
                )
                .child(
                    row()
                        .gap(16.0)
                        .child(
                            text("Count")
                                .font(TextStyle::new(12.0, 600.0))
                                .color(palette.muted_color()),
                        )
                        .child(
                            text("Per 1k")
                                .font(TextStyle::new(12.0, 600.0))
                                .color(palette.muted_color()),
                        )
                        .child(
                            text("Keyness")
                                .font(TextStyle::new(12.0, 600.0))
                                .color(palette.muted_color()),
                        ),
                ),
        )
        .child(h_rule(palette));

    for (idx, r) in ws.stats.rows.iter().take(150).enumerate() {
        let key_for_search = r.key.clone();
        let label = if r.gloss.is_empty() {
            r.key.clone()
        } else {
            format!("{}  {}", r.key, r.gloss)
        };
        table = table.child(
            row()
                .key(format!("ws-row-{}-{idx}", tab.id))
                .w_full()
                .px(10.0)
                .py(7.0)
                .radius(6.0)
                .justify_between()
                .center_y()
                .fill(if idx % 2 == 0 {
                    palette.elevated_color()
                } else {
                    palette.bg()
                })
                .on_press(move |s: &mut AppState| {
                    s.open_search_with_query(&key_for_search, !is_guest);
                })
                .child(
                    text(label)
                        .font(TextStyle::new(13.5, 500.0))
                        .color(palette.fg())
                        .truncate(),
                )
                .child(
                    row()
                        .gap(16.0)
                        .child(
                            text(r.count.to_string())
                                .font(TextStyle::new(13.0, 600.0))
                                .color(palette.accent_color()),
                        )
                        .child(
                            text(format!("{:.1}", r.per_k))
                                .font(TextStyle::new(12.5, 400.0))
                                .color(palette.muted_color()),
                        )
                        .child(
                            text(format!("{:+.1}", r.keyness))
                                .font(TextStyle::new(12.5, 400.0))
                                .color(if r.keyness > 0.0 {
                                    palette.green_color()
                                } else {
                                    palette.muted_color()
                                }),
                        ),
                ),
        );
    }

    col()
        .key(format!("ws-view-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header)
        .child(h_rule(palette))
        .child(table)
}
