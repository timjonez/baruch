//! Word Study view: English word counts, keyness, 6-menu From/To range pickers,
//! 5 sortable columns, and a bottom Detail Panel with chapter distribution bar chart,
//! Strong's breakdown chips, family forms, and Find in Search.

use crate::nav::{self, Ref, VerseRange, END};
use crate::state::{self, AppState, Overlay, Tab, WordDetail, WordSortCol, WsPickTarget};
use crate::theme::Palette;
use crate::views::{center_column, dropdown_button, h_rule, toggle_button, ui_text};
use baruch_db::{self as db, Baseline, WordGroup, WordRow};
use rune::{El, ScrollSpec, col, el, row, text};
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

    // From / To 6-menu range pickers (share one line when wide, wrap when narrow)
    let from_group = row()
        .gap(4.0)
        .center_y()
        .child(
            text("From")
                .font(ui_text(s, 12.0, 500.0))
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
        .gap(4.0)
        .center_y()
        .child(
            text("To")
                .font(ui_text(s, 12.0, 500.0))
                .color(palette.muted_color()),
        )
        .child(pick_btn(to_book.clone(), WsPickTarget::ToBook))
        .child(pick_btn(to_ch.to_string(), WsPickTarget::ToChapter))
        .child(pick_btn(format!(":{to_v}"), WsPickTarget::ToVerse));

    let range_bar = row()
        .w_full()
        .gap(14.0)
        .center_y()
        .flex_wrap()
        .child(from_group)
        .child(to_group);

    let mut opts_bar = row().w_full().gap(4.0).flex_wrap().center_y();
    for group in [WordGroup::Form, WordGroup::Family, WordGroup::Strongs] {
        let active = ws.opts.group == group;
        opts_bar = opts_bar.child(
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
    opts_bar = opts_bar
        .child(
            Button::new(state::baseline_label(ws.opts.baseline))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| {
                        o.baseline = match o.baseline {
                            Baseline::Book => Baseline::Bible,
                            Baseline::Bible => Baseline::Book,
                        };
                    });
                })
                .build(kit),
        )
        .child(
            toggle_button("Match case", ws.opts.match_case, kit)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.match_case = !o.match_case);
                })
                .build(kit),
        )
        .child(
            toggle_button("Hide common", ws.opts.hide_common, kit)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.hide_common = !o.hide_common);
                })
                .build(kit),
        )
        .child(
            toggle_button("Supplied", ws.opts.supplied, kit)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.supplied = !o.supplied);
                })
                .build(kit),
        )
        .child(
            toggle_button("Titles", ws.opts.titles, kit)
                .on_press(move |s: &mut AppState| {
                    s.update_word_study_opts(is_guest, |o| o.titles = !o.titles);
                })
                .build(kit),
        );

    let summary = text(format!(
        "{} words across {} verses · {} distinct entries",
        ws.stats.words,
        ws.stats.verses,
        ws.stats.rows.len()
    ))
    .font(ui_text(s, 12.0, 500.0))
    .color(palette.muted_color());

    let header = col()
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .child(range_bar)
        .child(opts_bar)
        .child(summary);

    // Sortable column header
    let col_hdr = |label: &str, col_id: WordSortCol, w_opt: Option<f32>| {
        let arrow = if ws.sort_col == col_id {
            if ws.sort_desc { " ↓" } else { " ↑" }
        } else {
            ""
        };
        let mut r = row()
            .on_press(move |s: &mut AppState| s.toggle_word_study_sort(col_id, is_guest))
            .child(
                text(format!("{label}{arrow}"))
                    .font(ui_text(s, 12.0, 600.0))
                    .color(if ws.sort_col == col_id {
                        palette.fg()
                    } else {
                        palette.muted_color()
                    }),
            );
        if let Some(w) = w_opt {
            r = r.w(w);
        } else {
            r = r.grow(1.0).min_w(0.0);
        }
        r
    };

    let show_strongs_col = ws.opts.group != WordGroup::Strongs;
    let mut table_hdr = row()
        .w_full()
        .px(16.0)
        .py(7.0)
        .gap(8.0)
        .fill(palette.header_color())
        .child(col_hdr("Word", WordSortCol::Word, None))
        .child(col_hdr("Count", WordSortCol::Count, Some(54.0)))
        .child(col_hdr("Per 1k", WordSortCol::PerK, Some(56.0)))
        .child(col_hdr("Distinctive", WordSortCol::Keyness, Some(78.0)));
    if show_strongs_col {
        table_hdr = table_hdr.child(col_hdr("Strong’s", WordSortCol::Strongs, Some(90.0)));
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

    let mut table = col().w_full().px(8.0).py(4.0).gap(2.0);

    for (idx, r) in rows.iter().take(150).enumerate() {
        let row_key = r.key.clone();
        let selected = ws.selected_key.as_deref() == Some(r.key.as_str());
        let label = if r.gloss.is_empty() {
            r.key.clone()
        } else {
            format!("{}  {}", r.key, r.gloss)
        };
        let mut tr = row()
            .key(format!("ws-row-{}-{idx}", tab.id))
            .w_full()
            .px(8.0)
            .py(6.0)
            .gap(8.0)
            .radius(6.0)
            .center_y()
            .fill(if selected {
                palette.word_open_bg()
            } else if idx % 2 == 0 {
                palette.elevated_color()
            } else {
                palette.bg()
            })
            .hover_fill(if selected {
                palette.word_open_bg()
            } else {
                palette.hover_color()
            })
            .on_press(move |s: &mut AppState| {
                s.select_word_study_row(&row_key, is_guest);
            })
            .child(
                text(label)
                    .grow(1.0)
                    .min_w(0.0)
                    .font(ui_text(s, 13.0, if selected { 600.0 } else { 500.0 }))
                    .color(palette.fg())
                    .truncate(),
            )
            .child(
                text(r.count.to_string())
                    .w(54.0)
                    .font(ui_text(s, 12.5, 600.0))
                    .color(palette.accent_color()),
            )
            .child(
                text(format!("{:.1}", r.per_k))
                    .w(56.0)
                    .font(ui_text(s, 12.5, 400.0))
                    .color(palette.muted_color()),
            )
            .child(
                text(format!("{:+.1}", r.keyness))
                    .w(78.0)
                    .font(ui_text(s, 12.5, 400.0))
                    .color(if r.keyness >= 3.84 {
                        palette.green_color()
                    } else {
                        palette.muted_color()
                    }),
            );
        if show_strongs_col {
            tr = tr.child(
                text(top_codes(r))
                    .w(90.0)
                    .font(ui_text(s, 11.5, 400.0))
                    .color(palette.muted_color())
                    .truncate(),
            );
        }
        table = table.child(tr);
    }

    let detail_panel = render_detail_panel(s, ws.detail.as_ref(), ws.opts.group, is_guest, palette, kit);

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
        .child(
            col()
                .key(format!("ws-table-{}", tab.id))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(center_column(table, max_w)),
        )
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
            .px(14.0)
            .py(12.0)
            .fill(palette.header_color())
            .child(
                text("Select a word to highlight it in the passage and see its chapter chart and Strong’s breakdown.")
                    .w_full()
                    .wrap()
                    .font(ui_text(s, 12.5, 400.0))
                    .color(palette.muted_color()),
            );
    };

    let search_key = d.row.key.clone();
    let title = if d.row.gloss.is_empty() {
        d.row.key.clone()
    } else {
        format!("{} · {}", d.row.key, d.row.gloss)
    };

    let top_row = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            col()
                .gap(2.0)
                .child(
                    text(title)
                        .font(ui_text(s, 14.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    text(format!(
                        "{} occurrences · {:.1} per 1,000 · {:+.1} distinctiveness",
                        d.row.count, d.row.per_k, d.row.keyness
                    ))
                    .font(ui_text(s, 12.0, 400.0))
                    .color(palette.muted_color()),
                ),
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

    // Chapter distribution bar chart (clickable bars!)
    let max_cnt = d.chapters.iter().map(|c| c.count).max().unwrap_or(1).max(1) as f32;
    let mut bars = row().w_full().h(44.0).gap(2.0).items_end();
    for ch in d.chapters.iter().take(66) {
        let h = if ch.count == 0 {
            3.0
        } else {
            ((ch.count as f32 / max_cnt) * 40.0).max(6.0)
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
                .fill(if ch.count > 0 {
                    palette.accent_color()
                } else {
                    palette.border_color()
                })
                .help(format!("{bname}: {}", ch.count))
                .on_press(move |s: &mut AppState| s.navigate_to(target, true)),
        );
    }

    // Breakdown chips (Strong's codes or English renderings)
    let mut chips = row().w_full().gap(4.0).flex_wrap().center_y();
    if group == WordGroup::Strongs {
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
    }

    let mut panel = col()
        .key("ws-detail-panel")
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .fill(palette.header_color())
        .child(top_row)
        .child(bars)
        .child(chips);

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
            text(format!("Forms: {forms_text}"))
                .font(ui_text(s, 11.5, 400.0))
                .color(palette.muted_color()),
        );
    }

    panel
}

fn top_codes(r: &WordRow) -> String {
    r.codes
        .iter()
        .filter(|(c, _)| !c.is_empty() && c != db::SUPPLIED)
        .take(2)
        .map(|(c, _)| c.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}
