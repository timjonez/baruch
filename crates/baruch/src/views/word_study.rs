//! Word Study view: English word counts, keyness, 6-menu From/To range pickers,
//! 5 sortable columns with inline frequency bars, and a bottom Detail Panel with
//! chapter distribution bar chart, Strong's breakdown chips, family forms, and Find in Search.

use crate::nav::{self, Ref, VerseRange, END};
use crate::state::{self, AppState, Overlay, Tab, WordDetail, WordSortCol, WsPickTarget};
use crate::theme::Palette;
use crate::views::{
    center_column, dropdown_button, eyebrow, h_rule, preserve_scroll_for, toggle_button, ui_text,
};
use baruch_db::{self as db, Baseline, WordGroup, WordRow};
use rune::{Cursor, El, ScrollSpec, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};
use std::cmp::Ordering;

pub fn ws_pick_btn_key(target: WsPickTarget, for_guest: bool) -> &'static str {
    match (target, for_guest) {
        (WsPickTarget::FromBook, false) => "ws-pick-from-book",
        (WsPickTarget::FromChapter, false) => "ws-pick-from-ch",
        (WsPickTarget::FromVerse, false) => "ws-pick-from-v",
        (WsPickTarget::ToBook, false) => "ws-pick-to-book",
        (WsPickTarget::ToChapter, false) => "ws-pick-to-ch",
        (WsPickTarget::ToVerse, false) => "ws-pick-to-v",
        (WsPickTarget::FromBook, true) => "ws-pick-from-book-guest",
        (WsPickTarget::FromChapter, true) => "ws-pick-from-ch-guest",
        (WsPickTarget::FromVerse, true) => "ws-pick-from-v-guest",
        (WsPickTarget::ToBook, true) => "ws-pick-to-book-guest",
        (WsPickTarget::ToChapter, true) => "ws-pick-to-ch-guest",
        (WsPickTarget::ToVerse, true) => "ws-pick-to-v-guest",
    }
}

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
    let compact = is_guest;
    let from_book = s
        .books
        .iter()
        .find(|b| b.id == range.from.book)
        .map(|b| b.abbrev.clone())
        .unwrap_or_else(|| "Gen".into());
    let to_book = s
        .books
        .iter()
        .find(|b| b.id == range.to.book)
        .map(|b| b.abbrev.clone())
        .unwrap_or_else(|| from_book.clone());
    let to_ch = if range.to.chapter == END {
        s.db.as_deref()
            .and_then(|c| db::max_chapter(c, range.to.book).ok())
            .unwrap_or(1)
    } else {
        range.to.chapter
    };
    let to_v = if range.to.verse == END {
        s.db.as_deref()
            .and_then(|c| db::max_verse(c, range.to.book, to_ch).ok())
            .unwrap_or(1)
    } else {
        range.to.verse
    };

    let pick_btn = |label: String, target: WsPickTarget| {
        let open = matches!(
            s.overlay,
            Overlay::WordStudyRangePicker { target: t, for_guest: g } if t == target && g == is_guest
        );
        dropdown_button(s, label, open, ControlSize::Small, kit)
            .on_press(move |s: &mut AppState| {
                if matches!(
                    s.overlay,
                    Overlay::WordStudyRangePicker {
                        target: t,
                        for_guest: g,
                    } if t == target && g == is_guest
                ) {
                    s.close_overlay();
                } else {
                    s.popover_drag = [0.0, 0.0];
                    s.popover_size = None;
                    s.overlay = Overlay::WordStudyRangePicker {
                        target,
                        for_guest: is_guest,
                    };
                }
            })
            .build(kit)
            .key(ws_pick_btn_key(target, is_guest))
    };

    // From -> To 6-menu range pickers (share one line when wide, wrap when narrow)
    let from_group = row()
        .gap(3.0)
        .center_y()
        .child(
            text("From")
                .pr(3.0)
                .font(ui_text(s, 11.5, 600.0))
                .color(palette.muted_color()),
        )
        .child(pick_btn(from_book.clone(), WsPickTarget::FromBook))
        .child(pick_btn(
            range.from.chapter.to_string(),
            WsPickTarget::FromChapter,
        ))
        .child(pick_btn(
            format!(":{}", range.from.verse),
            WsPickTarget::FromVerse,
        ));

    let to_group = row()
        .gap(3.0)
        .center_y()
        .child(
            text("To")
                .pr(3.0)
                .font(ui_text(s, 11.5, 600.0))
                .color(palette.muted_color()),
        )
        .child(pick_btn(to_book.clone(), WsPickTarget::ToBook))
        .child(pick_btn(to_ch.to_string(), WsPickTarget::ToChapter))
        .child(pick_btn(format!(":{to_v}"), WsPickTarget::ToVerse));

    let range_bar = row()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(from_group)
        .child(
            text("→")
                .font(ui_text(s, 12.0, 400.0))
                .color(palette.dim_color()),
        )
        .child(to_group);

    let stat_item = |value: i64, unit: &str| {
        row()
            .gap(3.0)
            .center_y()
            .child(
                text(value.to_string())
                    .font(ui_text(s, 12.0, 600.0))
                    .color(palette.fg()),
            )
            .child(
                text(unit.to_owned())
                    .font(ui_text(s, 12.0, 400.0))
                    .color(palette.muted_color()),
            )
    };
    let dot_sep = || {
        text("·")
            .font(ui_text(s, 12.0, 400.0))
            .color(palette.dim_color())
    };
    let summary = row()
        .gap(6.0)
        .center_y()
        .child(stat_item(ws.stats.words, "words"))
        .child(dot_sep())
        .child(stat_item(ws.stats.verses, "verses"))
        .child(dot_sep())
        .child(stat_item(ws.stats.rows.len() as i64, "entries"));

    let top_row = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(10.0)
        .flex_wrap()
        .child(range_bar)
        .child(summary);

    // Segmented grouping control (mutually exclusive modes)
    let mut group_segment = row()
        .padding(2.0)
        .gap(2.0)
        .radius(8.0)
        .fill(palette.header_color())
        .border(1.0, palette.border_color())
        .center_y();
    for group in [WordGroup::Form, WordGroup::Family, WordGroup::Strongs] {
        let active = ws.opts.group == group;
        group_segment = group_segment.child(
            Button::new(state::word_group_label(group))
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.group = group);
                })
                .build(kit),
        );
    }

    let mut baseline_segment = row()
        .padding(2.0)
        .gap(2.0)
        .radius(8.0)
        .fill(palette.header_color())
        .border(1.0, palette.border_color())
        .center_y();
    for baseline in [Baseline::Book, Baseline::Bible] {
        let active = ws.opts.baseline == baseline;
        let tip = match baseline {
            Baseline::Book => "Compare distinctiveness against the rest of this book",
            Baseline::Bible => "Compare distinctiveness against the whole Bible",
        };
        baseline_segment = baseline_segment.child(
            Button::new(state::baseline_label(baseline))
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Small)
                .help(tip)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.baseline = baseline);
                })
                .build(kit),
        );
    }

    let baseline_group = row()
        .gap(6.0)
        .center_y()
        .child(
            text("Compare")
                .font(ui_text(s, 11.5, 600.0))
                .color(palette.muted_color()),
        )
        .child(baseline_segment);

    let mode_cluster = row()
        .gap(12.0)
        .center_y()
        .flex_wrap()
        .child(group_segment)
        .child(baseline_group);

    let filters_cluster = row()
        .gap(4.0)
        .center_y()
        .flex_wrap()
        .child(
            toggle_button("Match case", ws.opts.match_case, kit)
                .help("Distinguish capitalized words (e.g. God vs god)")
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.match_case = !o.match_case);
                })
                .build(kit),
        )
        .child(
            toggle_button("Hide common", ws.opts.hide_common, kit)
                .help("Hide high-frequency English function words")
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.hide_common = !o.hide_common);
                })
                .build(kit),
        )
        .child(
            toggle_button("Supplied", ws.opts.supplied, kit)
                .help("Include italicized words supplied by the translators")
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.supplied = !o.supplied);
                })
                .build(kit),
        )
        .child(
            toggle_button("Titles", ws.opts.titles, kit)
                .help("Include psalm titles and book subscriptions")
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.titles = !o.titles);
                })
                .build(kit),
        );

    let controls_row = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .flex_wrap()
        .child(mode_cluster)
        .child(filters_cluster);

    let header = col()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(10.0)
        .child(top_row)
        .child(controls_row);

    // Column geometry shared between table header and rows
    let count_w = if compact { 58.0 } else { 96.0 };
    let perk_w = if compact { 54.0 } else { 58.0 };
    let keyness_w = if compact { 74.0 } else { 82.0 };
    let strongs_w = if compact { 104.0 } else { 122.0 };

    // Sortable column header
    let col_hdr = |label: &str,
                   col_id: WordSortCol,
                   w_opt: Option<f32>,
                   align_right: bool,
                   left_pad: f32,
                   tip: Option<&str>| {
        let active = ws.sort_col == col_id;
        let arrow = if active {
            if ws.sort_desc { " ↓" } else { " ↑" }
        } else {
            ""
        };
        let mut r = row()
            .center_y()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut AppState| s.toggle_word_study_sort(col_id, is_guest))
            .child(
                text(format!("{label}{arrow}"))
                    .font(ui_text(s, 11.5, 600.0))
                    .color(if active {
                        palette.fg()
                    } else {
                        palette.muted_color()
                    }),
            );
        if align_right {
            r = r.justify_end();
        }
        if left_pad > 0.0 {
            r = r.pl(left_pad);
        }
        if let Some(help) = tip {
            r = r.help(help.to_owned());
        }
        if let Some(w) = w_opt {
            r = r.w(w);
        } else {
            r = r.grow(1.0).min_w(0.0);
        }
        r
    };

    let show_strongs_col = ws.opts.group != WordGroup::Strongs;
    let word_col_label = match ws.opts.group {
        WordGroup::Form => "Word",
        WordGroup::Family => "Word family",
        WordGroup::Strongs => "Strong’s",
    };
    let mut table_hdr = row()
        .w_full()
        .px(16.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .fill(palette.header_color())
        .child(col_hdr(word_col_label, WordSortCol::Word, None, false, 0.0, None))
        .child(col_hdr(
            "Count",
            WordSortCol::Count,
            Some(count_w),
            true,
            0.0,
            Some("Total occurrences in the selected range"),
        ))
        .child(col_hdr(
            "Per 1k",
            WordSortCol::PerK,
            Some(perk_w),
            true,
            0.0,
            Some("Occurrences per 1,000 words in the selected range"),
        ))
        .child(col_hdr(
            "Distinctive",
            WordSortCol::Keyness,
            Some(keyness_w),
            true,
            0.0,
            Some("Log-likelihood keyness vs. baseline (+3.8 or higher is statistically distinctive)"),
        ));
    if show_strongs_col {
        table_hdr = table_hdr.child(col_hdr(
            "Strong’s",
            WordSortCol::Strongs,
            Some(strongs_w),
            false,
            8.0,
            Some("Most frequent Strong’s numbers behind this word"),
        ));
    }

    // Sort rows according to active sort_col & sort_desc
    let mut rows: Vec<&WordRow> = ws.stats.rows.iter().collect();
    rows.sort_by(|a, b| {
        let ord = match ws.sort_col {
            // God sits beside god, capital first.
            WordSortCol::Word => a
                .key
                .to_lowercase()
                .cmp(&b.key.to_lowercase())
                .then_with(|| a.key.cmp(&b.key)),
            WordSortCol::Count => a.count.cmp(&b.count),
            WordSortCol::PerK => a.per_k.partial_cmp(&b.per_k).unwrap_or(Ordering::Equal),
            WordSortCol::Keyness => a
                .keyness
                .partial_cmp(&b.keyness)
                .unwrap_or(Ordering::Equal),
            WordSortCol::Strongs => top_codes(a).cmp(&top_codes(b)),
        };
        if ws.sort_desc { ord.reverse() } else { ord }
    });

    let max_count = rows.iter().map(|r| r.count).max().unwrap_or(1).max(1) as f32;
    let mut table = col().w_full().px(8.0).py(6.0).gap(1.0);

    if rows.is_empty() {
        table = table.child(
            col()
                .w_full()
                .py(36.0)
                .px(16.0)
                .gap(6.0)
                .center()
                .child(
                    text("No matching words in this range")
                        .font(ui_text(s, 13.5, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    text("Try turning off Hide common or expanding the verse range.")
                        .font(ui_text(s, 12.5, 400.0))
                        .color(palette.muted_color()),
                ),
        );
    }

    for (idx, r) in rows.iter().take(150).enumerate() {
        let row_key = r.key.clone();
        let selected = ws.selected_key.as_deref() == Some(r.key.as_str());

        let word_cell: El = if r.gloss.is_empty() {
            text(r.key.clone())
                .grow(1.0)
                .min_w(0.0)
                .font(ui_text(s, 13.0, if selected { 600.0 } else { 500.0 }))
                .color(palette.fg())
                .truncate()
        } else {
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(
                    text(r.key.clone())
                        .font(ui_text(s, 12.5, 600.0))
                        .color(palette.accent_color()),
                )
                .child(
                    text(r.gloss.clone())
                        .grow(1.0)
                        .min_w(0.0)
                        .font(ui_text(s, 13.0, if selected { 500.0 } else { 400.0 }))
                        .color(palette.fg())
                        .truncate(),
                )
        };

        let mut count_cell = row().w(count_w).center_y().justify_end().gap(8.0);
        if !compact {
            let ratio = (r.count as f32 / max_count).clamp(0.0, 1.0);
            let bar_w = (ratio * 44.0).max(3.0);
            let bar_track = row()
                .w(44.0)
                .h(5.0)
                .radius(2.5)
                .justify_end()
                .child(
                    el().w(bar_w)
                        .h(5.0)
                        .radius(2.5)
                        .fill(if selected {
                            palette.accent_color()
                        } else {
                            palette.accent_bar_bg()
                        }),
                );
            count_cell = count_cell.child(bar_track);
        }
        count_cell = count_cell.child(
            text(r.count.to_string())
                .font(ui_text(s, 12.5, 600.0))
                .color(palette.accent_color()),
        );

        let perk_cell = row().w(perk_w).center_y().justify_end().child(
            text(format!("{:.1}", r.per_k))
                .font(ui_text(s, 12.0, 400.0))
                .color(palette.muted_color()),
        );

        let keyness_str = format_keyness(r.keyness);
        let keyness_cell = row().w(keyness_w).center_y().justify_end().child(
            if r.keyness >= 3.84 {
                row()
                    .px(6.0)
                    .py(2.0)
                    .radius(4.0)
                    .fill(palette.green_tint_bg())
                    .child(
                        text(keyness_str)
                            .font(ui_text(s, 11.5, 600.0))
                            .color(palette.green_color()),
                    )
            } else {
                text(keyness_str)
                    .font(ui_text(s, 12.0, 400.0))
                    .color(palette.muted_color())
            },
        );

        let mut tr = row()
            .key(format!("ws-row-{}-{idx}", tab.id))
            .w_full()
            .px(8.0)
            .py(7.0)
            .gap(10.0)
            .radius(6.0)
            .center_y()
            .cursor(Cursor::Pointer)
            .fill(if selected {
                palette.word_open_bg()
            } else if idx % 2 == 0 {
                palette.subtle_row_bg()
            } else {
                palette.bg()
            })
            .border(
                if selected { 1.0 } else { 0.0 },
                palette.word_open_border(),
            )
            .hover_fill(if selected {
                palette.word_open_bg()
            } else {
                palette.hover_color()
            })
            .on_press(move |s: &mut AppState| {
                s.select_word_study_row(&row_key, is_guest);
            })
            .child(word_cell)
            .child(count_cell)
            .child(perk_cell)
            .child(keyness_cell);

        if show_strongs_col {
            tr = tr.child(
                row().w(strongs_w).pl(8.0).center_y().child(
                    text(top_codes(r))
                        .grow(1.0)
                        .min_w(0.0)
                        .font(ui_text(s, 11.5, 400.0))
                        .color(palette.muted_color())
                        .truncate(),
                ),
            );
        }
        table = table.child(tr);
    }

    let detail_panel =
        render_detail_panel(s, ws.detail.as_ref(), ws.opts.group, is_guest, palette, kit);

    let max_w = (!is_guest).then(|| s.effective_column_width());
    col()
        .key(format!("ws-view-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(center_column(header, max_w))
        .child(h_rule(palette))
        .child(center_column(table_hdr, max_w).fill(palette.header_color()))
        .child(h_rule(palette))
        .child(preserve_scroll_for(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(center_column(table, max_w)),
            tab,
            "word-study",
            format!("ws-table-{}", tab.id),
            format!("{:?}", ws.loaded_range),
        ))
        .child(h_rule(palette))
        .child(center_column(detail_panel, max_w).fill(palette.header_color()))
}

fn render_detail_panel(
    s: &AppState,
    detail: Option<&WordDetail>,
    group: WordGroup,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let Some(d) = detail else {
        return row()
            .w_full()
            .px(16.0)
            .py(12.0)
            .center_y()
            .gap(8.0)
            .fill(palette.header_color())
            .child(
                el().w(6.0)
                    .h(6.0)
                    .radius(3.0)
                    .fill(palette.accent_bar_bg()),
            )
            .child(
                text("Select a word to highlight it in the passage and see its chapter chart and Strong’s breakdown.")
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap()
                    .font(ui_text(s, 12.5, 400.0))
                    .color(palette.muted_color()),
            );
    };

    let search_key = d.row.key.clone();
    let title_row = if d.row.gloss.is_empty() {
        row().center_y().child(
            text(d.row.key.clone())
                .font(ui_text(s, 15.0, 600.0))
                .color(palette.fg()),
        )
    } else {
        row()
            .gap(6.0)
            .center_y()
            .child(
                text(d.row.key.clone())
                    .font(ui_text(s, 15.0, 600.0))
                    .color(palette.accent_color()),
            )
            .child(
                text("·")
                    .font(ui_text(s, 14.0, 400.0))
                    .color(palette.dim_color()),
            )
            .child(
                text(d.row.gloss.clone())
                    .font(ui_text(s, 14.0, 500.0))
                    .color(palette.fg()),
            )
    };

    let keyness_str = format_keyness(d.row.keyness);
    let metrics_row = row()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .child(
            text(format!("{} occurrences", d.row.count))
                .font(ui_text(s, 12.0, 500.0))
                .color(palette.accent_color()),
        )
        .child(
            text("·")
                .font(ui_text(s, 12.0, 400.0))
                .color(palette.dim_color()),
        )
        .child(
            text(format!("{:.1} per 1,000", d.row.per_k))
                .font(ui_text(s, 12.0, 400.0))
                .color(palette.muted_color()),
        )
        .child(
            text("·")
                .font(ui_text(s, 12.0, 400.0))
                .color(palette.dim_color()),
        )
        .child(
            text(format!("{keyness_str} distinctiveness"))
                .font(ui_text(
                    s,
                    12.0,
                    if d.row.keyness >= 3.84 { 600.0 } else { 400.0 },
                ))
                .color(if d.row.keyness >= 3.84 {
                    palette.green_color()
                } else {
                    palette.muted_color()
                }),
        );

    let top_row = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(title_row)
                .child(metrics_row),
        )
        .child(
            Button::new("Find in Search")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    s.open_search_with_query(&search_key, !is_guest);
                })
                .build(kit),
        );

    // Chapter distribution bar chart (clickable bars)
    let max_cnt = d.chapters.iter().map(|c| c.count).max().unwrap_or(1).max(1) as f32;
    let mut bars = row().w_full().h(42.0).gap(3.0).items_end();
    for ch in d.chapters.iter().take(66) {
        let h = if ch.count == 0 {
            3.0
        } else {
            ((ch.count as f32 / max_cnt) * 38.0).max(6.0)
        };
        let target = Ref {
            book: ch.book,
            chapter: ch.chapter,
            verse: 1,
        };
        let bname = nav::format_chapter(&s.books, ch.book, ch.chapter);
        bars = bars.child(
            el().grow(1.0)
                .min_w(4.0)
                .h(h)
                .radius(2.0)
                .cursor(Cursor::Pointer)
                .fill(if ch.count > 0 {
                    palette.accent_color()
                } else {
                    palette.border_color()
                })
                .help(format!("{bname}: {}", ch.count))
                .on_press(move |s: &mut AppState| s.navigate_to(target, true)),
        );
    }

    let ch_count = d.chapters.len();
    let chart_hint = if ch_count == 1 {
        "1 chapter · click to open".to_string()
    } else {
        format!("{ch_count} chapters · click a bar to jump")
    };
    let chart_section = col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(eyebrow(s, "Chapter distribution", palette))
                .child(
                    text(chart_hint)
                        .font(ui_text(s, 11.0, 400.0))
                        .color(palette.muted_color()),
                ),
        )
        .child(
            col()
                .w_full()
                .px(10.0)
                .pt(10.0)
                .pb(6.0)
                .radius(8.0)
                .fill(palette.bg())
                .border(1.0, palette.border_color())
                .child(bars),
        );

    // Breakdown chips (Strong's codes or English renderings)
    let mut chips = row().w_full().gap(6.0).flex_wrap().center_y();
    let has_chips = if group == WordGroup::Strongs {
        for (word, cnt) in d.renderings.iter().take(8) {
            let w = word.clone();
            chips = chips.child(
                Button::new(format!("{word} ({cnt})"))
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut AppState| s.open_search_with_query(&w, !is_guest))
                    .build(kit),
            );
        }
        !d.renderings.is_empty()
    } else {
        for (code, gloss, cnt) in &d.codes {
            if code.is_empty() || code == db::SUPPLIED {
                let lbl = if code == db::SUPPLIED {
                    format!("supplied ({cnt})")
                } else {
                    format!("untagged ({cnt})")
                };
                chips = chips.child(
                    text(lbl)
                        .font(ui_text(s, 11.5, 400.0))
                        .color(palette.muted_color()),
                );
            } else {
                let code_str = code.clone();
                let lbl = if gloss.is_empty() {
                    format!("{code} ({cnt})")
                } else {
                    format!("{code} {gloss} ({cnt})")
                };
                chips = chips.child(
                    Button::new(lbl)
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| {
                            s.open_search_with_query(&code_str, !is_guest);
                        })
                        .build(kit),
                );
            }
        }
        !d.codes.is_empty()
    };

    let mut panel = col()
        .key("ws-detail-panel")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .fill(palette.header_color())
        .child(top_row);

    if !d.chapters.is_empty() {
        panel = panel.child(chart_section);
    }

    if has_chips {
        let breakdown_label = if group == WordGroup::Strongs {
            "English renderings"
        } else {
            "Strong’s breakdown"
        };
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .child(eyebrow(s, breakdown_label, palette))
                .child(chips),
        );
    }

    if group == WordGroup::Family && d.row.forms.len() > 1 {
        let forms_text = d
            .row
            .forms
            .iter()
            .take(8)
            .map(|(f, c)| format!("{f} ({c})"))
            .collect::<Vec<_>>()
            .join(", ");
        panel = panel.child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(eyebrow(s, "Forms", palette))
                .child(
                    text(forms_text)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap()
                        .font(ui_text(s, 11.5, 400.0))
                        .color(palette.muted_color()),
                ),
        );
    }

    panel
}

fn format_keyness(keyness: f64) -> String {
    if keyness.abs() < 0.05 {
        "0.0".to_string()
    } else {
        format!("{keyness:+.1}")
    }
}

fn top_codes(r: &WordRow) -> String {
    let tagged: Vec<&str> = r
        .codes
        .iter()
        .filter(|(c, _)| !c.is_empty() && c != db::SUPPLIED)
        .map(|(c, _)| c.as_str())
        .collect();
    match tagged.len() {
        0 => String::new(),
        1..=2 => tagged.join(", "),
        n => format!("{}, {} +{}", tagged[0], tagged[1], n - 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_keyness_never_shows_negative_zero() {
        assert_eq!(format_keyness(-0.0), "0.0");
        assert_eq!(format_keyness(-0.04), "0.0");
        assert_eq!(format_keyness(0.04), "0.0");
        assert_eq!(format_keyness(9.0), "+9.0");
        assert_eq!(format_keyness(-2.3), "-2.3");
    }

    #[test]
    fn top_codes_summarizes_overflow() {
        let row = WordRow {
            key: "test".into(),
            gloss: String::new(),
            count: 5,
            per_k: 1.0,
            baseline: 0,
            keyness: 0.0,
            common: false,
            codes: vec![
                ("G1".into(), 2),
                ("G2".into(), 1),
                ("G3".into(), 1),
                ("G4".into(), 1),
            ],
            forms: vec![],
        };
        assert_eq!(top_codes(&row), "G1, G2 +2");
    }
}
