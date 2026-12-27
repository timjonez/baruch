//! Library view: dictionaries, lexicons, and topical works (BDB, Thayer,
//! Webster 1828, Easton, Smith, Hitchcock, ATS, Nave, Torrey, Spurgeon, Josephus)
//! with a clean single-row module dropdown picker.

use crate::icons;
use crate::rich_text;
use crate::state::{AppState, Tab};
use crate::theme::Palette;
use crate::views::{
    guest_actions, h_rule, overlays, pane_bar_h, passage, preserve_scroll, preserve_scroll_for,
    ui_text, v_rule,
};
use baruch_db as db;
use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

/// Link id prefix for "See X" references to another entry of the same module.
const ENTRY_LINK_PREFIX: &str = "entry:";

pub fn render_library(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let lib = &tab.library;
    let active_mod_title = s
        .dict_modules
        .iter()
        .find(|m| m.id == lib.module)
        .map(|m| m.title.clone())
        .unwrap_or_else(|| lib.module.clone());

    let top_bar = row()
        .w_full()
        .h(pane_bar_h(s))
        .px(12.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .fill(palette.bg())
        .child(
            text(active_mod_title.clone())
                .min_w(0.0)
                .font(ui_text(s, 13.5, 600.0))
                .color(palette.fg())
                .truncate(),
        )
        .child(
            row()
                .gap(4.0)
                .child(
                    Button::new("Prev")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .icon(&icons::CHEVRON_LEFT)
                        .disabled(lib.entry_index.is_none())
                        .on_press(move |s: &mut AppState| {
                            s.step_library_entry(false, is_guest);
                        })
                        .build(kit),
                )
                .child(
                    Button::new("Next")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .icon(&icons::CHEVRON_RIGHT)
                        .disabled(lib.entry_index.is_none())
                        .on_press(move |s: &mut AppState| {
                            s.step_library_entry(true, is_guest);
                        })
                        .build(kit),
                )
                // In the side pane this bar also carries the pane actions.
                .children(is_guest.then(|| guest_actions(tab, true, kit))),
        );

    let filter_input = TextInput::new(&lib.filter)
        .placeholder("Filter headwords…")
        .width(None)
        .on_edit(move |s: &mut AppState| {
            if is_guest {
                &mut s.current_tab_mut().guest.as_deref_mut().unwrap().library.filter
            } else {
                &mut s.current_tab_mut().library.filter
            }
        })
        .on_change(move |s: &mut AppState, _: &mut Tx| {
            s.refresh_library_hits(is_guest);
        })
        .build(kit)
        .key(format!("lib-filter-{}", tab.id));

    let mut hit_list = preserve_scroll_for(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(2.0)
            .padding(8.0)
            .scroll(ScrollSpec::default()),
        tab,
        "lib-hits",
        format!("lib-hits-{}", tab.id),
        lib.module.clone(),
    );

    let cur_mod = lib.module.clone();
    for (idx, hit) in lib.hits.iter().enumerate() {
        let active = lib.entry_index == Some(hit.i);
        let entry_i = hit.i;
        let m = cur_mod.clone();
        hit_list = hit_list.child(
            row()
                .key(format!("lib-hit-{}-{idx}", tab.id))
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
                    s.open_library_entry(&m, entry_i, is_guest);
                })
                .child(
                    text(hit.headword.clone())
                        .font(ui_text(s, 13.0, if active { 600.0 } else { 400.0 }))
                        .color(if active {
                            palette.accent_color()
                        } else {
                            palette.fg()
                        })
                        .truncate(),
                ),
        );
    }

    let sidebar = col()
        .w(210.0)
        .h_full()
        .fill(palette.header_color())
        .child(col().w_full().padding(8.0).child(filter_input))
        .child(hit_list);

    let col_w = s.effective_column_width();
    let article = if let (Some(hw), Some(body)) = (&lib.entry_headword, &lib.entry_body) {
        let is_strongs = lib.module == db::STRONGS_MODULE;
        let (body_text, see_codes) = if is_strongs {
            let lang = if hw.starts_with(['G', 'g']) { "G" } else { "H" };
            overlays::split_see_also(body, lang)
        } else {
            (body.clone(), Vec::new())
        };
        let mut inner = col()
            .w_full()
            .max_w(col_w)
            .px(24.0)
            .py(20.0)
            .gap(12.0)
            .child(
                col()
                    .gap(2.0)
                    .child(
                        text(hw.clone())
                            .font(ui_text(s, 20.0, 600.0).family(rich_text::SERIF_FAMILY))
                            .color(palette.fg()),
                    )
                    .child(
                        text(active_mod_title)
                            .font(ui_text(s, 12.0, 500.0))
                            .color(palette.muted_color()),
                    ),
            )
            .child(h_rule(palette))
            .child({
                let see_links: Vec<_> = lib
                    .entry_links
                    .iter()
                    .map(|l| (l.range.clone(), format!("{ENTRY_LINK_PREFIX}{}", l.entry)))
                    .collect();
                let module = lib.module.clone();
                rich_text::render_linked_text(
                    &format!("lib-body-{}-{}", tab.id, lib.entry_index.unwrap_or(0)),
                    &body_text,
                    &see_links,
                    s.references(),
                    s.config.font_size,
                    palette,
                    true,
                    move |s: &mut AppState, id: &str, tx: &mut Tx| {
                        match id.strip_prefix(ENTRY_LINK_PREFIX).and_then(|n| n.parse().ok()) {
                            Some(i) => s.open_library_entry(&module, i, is_guest),
                            None => overlays::handle_cite_click(s, id, tx),
                        }
                    },
                    overlays::handle_cite_secondary,
                )
            });

        if !see_codes.is_empty() {
            let mut see_row = row().w_full().gap(6.0).flex_wrap().center_y().child(
                text("See also")
                    .font(ui_text(s, 12.5, 500.0))
                    .color(palette.muted_color()),
            );
            for (j, see_code) in see_codes.into_iter().enumerate() {
                let target = see_code.clone();
                see_row = see_row.child(
                    Button::new(see_code)
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| {
                            s.open_strongs_in_library(&target, is_guest);
                        })
                        .build(kit)
                        .key(format!("lib-see-{}-{j}", tab.id)),
                );
            }
            inner = inner.child(see_row);
        }

        let mut lib_row = row().w_full().justify_center().items_stretch();
        if !is_guest {
            lib_row = lib_row
                .child(passage::column_resize_handle("col-handle-left", -1.0, palette))
                .child(inner)
                .child(passage::column_resize_handle("col-handle-right", 1.0, palette));
        } else {
            lib_row = lib_row.child(inner);
        }

        preserve_scroll(
            col()
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .h_full()
                .scroll(ScrollSpec::default())
                .child(lib_row),
            tab,
            "lib-article",
            format!(
                "lib-article-{}-{}-{}",
                tab.id,
                lib.module,
                lib.entry_index.unwrap_or(0)
            ),
        )
    } else {
        col()
            .key(format!(
                "lib-article-{}-{}-{}",
                tab.id,
                lib.module,
                lib.entry_index.unwrap_or(0)
            ))
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .center()
            .padding(32.0)
            .gap(8.0)
            .child(
                text(active_mod_title)
                    .font(ui_text(s, 22.0, 600.0).family(rich_text::SERIF_FAMILY))
                    .color(palette.fg()),
            )
            .child(
                text("Select an entry from the list.")
                    .wrap()
                    .font(ui_text(s, 13.5, 400.0))
                    .color(palette.muted_color()),
            )
    };

    col()
        .key(format!("library-view-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(top_bar)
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
