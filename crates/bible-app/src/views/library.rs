//! Library view: dictionaries, lexicons, and topical works (BDB, Thayer,
//! Webster 1828, Easton, Smith, Hitchcock, ATS, Nave, Torrey, Spurgeon, Josephus).

use crate::icons;
use crate::rich_text;
use crate::state::{AppState, Tab};
use crate::theme::Palette;
use crate::views::{h_rule, overlays, v_rule};
use rune::tok::TextStyle;
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

pub fn render_library(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let lib = &tab.library;

    let mut mod_bar = row().w_full().px(12.0).py(8.0).gap(4.0).wrap();

    for m in &s.dict_modules {
        let active = lib.module == m.id;
        let mod_id = m.id.clone();
        mod_bar = mod_bar.child(
            Button::new(m.title.clone())
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Mini)
                .on_press(move |s: &mut AppState| {
                    s.select_library_module(&mod_id, is_guest);
                })
                .build(kit),
        );
    }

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

    let mut hit_list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .padding(8.0)
        .scroll(rune::ScrollSpec::default());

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
                .on_press(move |s: &mut AppState| {
                    s.open_library_entry(&m, entry_i, is_guest);
                })
                .child(
                    text(hit.headword.clone())
                        .font(TextStyle::new(13.0, if active { 600.0 } else { 400.0 }))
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
        let mod_title = s
            .dict_modules
            .iter()
            .find(|m| m.id == lib.module)
            .map(|m| m.title.clone())
            .unwrap_or_else(|| lib.module.clone());
        let inner = col()
            .w_full()
            .max_w(col_w)
            .px(24.0)
            .py(20.0)
            .gap(12.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .pb(4.0)
                    .child(
                        col()
                            .gap(2.0)
                            .child(
                                text(hw.clone())
                                    .font(
                                        TextStyle::new(19.0, 600.0)
                                            .family(rich_text::SERIF_FAMILY),
                                    )
                                    .color(palette.fg()),
                            )
                            .child(
                                text(mod_title)
                                    .font(TextStyle::new(12.0, 500.0))
                                    .color(palette.muted_color()),
                            ),
                    )
                    .child(
                        row()
                            .gap(4.0)
                            .child(
                                Button::new("Prev")
                                    .variant(ButtonVariant::Ghost)
                                    .control_size(ControlSize::Mini)
                                    .icon(&icons::CHEVRON_LEFT)
                                    .on_press(move |s: &mut AppState| {
                                        s.step_library_entry(false, is_guest);
                                    })
                                    .build(kit),
                            )
                            .child(
                                Button::new("Next")
                                    .variant(ButtonVariant::Ghost)
                                    .control_size(ControlSize::Mini)
                                    .icon(&icons::CHEVRON_RIGHT)
                                    .on_press(move |s: &mut AppState| {
                                        s.step_library_entry(true, is_guest);
                                    })
                                    .build(kit),
                            ),
                    ),
            )
            .child(h_rule(palette))
            .child(rich_text::render_cited_text(
                &format!("lib-body-{}-{}", tab.id, lib.entry_index.unwrap_or(0)),
                body,
                &s.books,
                s.config.font_size,
                palette,
                true,
                overlays::handle_cite_click,
                overlays::handle_cite_secondary,
            ));

        col()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .h_full()
            .scroll(rune::ScrollSpec::default())
            .child(row().w_full().justify_center().child(inner))
    } else {
        col()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .center()
            .padding(32.0)
            .gap(8.0)
            .child(
                text("Library")
                    .font(
                        TextStyle::new(22.0, 600.0)
                            .family(rich_text::SERIF_FAMILY),
                    )
                    .color(palette.fg()),
            )
            .child(
                text("Pick a dictionary, lexicon, or topical work above and choose an entry on the left.")
                    .font(TextStyle::new(13.5, 400.0))
                    .color(palette.muted_color()),
            )
    };

    col()
        .key(format!("library-view-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(mod_bar)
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
