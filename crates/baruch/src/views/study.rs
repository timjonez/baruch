//! Study reading panes: Matthew Henry's Commentary, Treasury of Scripture Knowledge,
//! and the side-by-side Verse Note editor.

use crate::icons;
use crate::nav::{self, Ref};
use crate::rich_text;
use crate::state::{AppState, Tab};
use crate::theme::Palette;
use crate::views::{h_rule, overlays, passage, ui_text};
use crate::workspace::TabKind;
use rune::{El, Key, KeyEvent, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea};

pub fn render_mhc(
    s: &AppState,
    tab: &Tab,
    at: Ref,
    follow: bool,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    render_commentary_sections(
        s,
        tab,
        &tab.mhc.title,
        &tab.mhc.sections,
        at,
        follow,
        is_guest,
        "mhc",
        "No Matthew Henry commentary entries for this chapter.",
        palette,
        kit,
    )
}

pub fn render_tsk(
    s: &AppState,
    tab: &Tab,
    at: Ref,
    follow: bool,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    render_commentary_sections(
        s,
        tab,
        &tab.tsk.title,
        &tab.tsk.sections,
        at,
        follow,
        is_guest,
        "tsk",
        "No Treasury of Scripture Knowledge entries for this chapter.",
        palette,
        kit,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_commentary_sections(
    s: &AppState,
    tab: &Tab,
    title: &str,
    sections: &[(u8, String, String)],
    at: Ref,
    follow: bool,
    is_guest: bool,
    prefix: &str,
    empty_msg: &str,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let col_w = s.effective_column_width();
    let mut inner = col()
        .w_full()
        .max_w(col_w)
        .px(24.0)
        .py(20.0)
        .gap(14.0);

    // In a split pane the guest header already shows the title
    let mut header = row().w_full().justify_between().center_y().pb(4.0);
    if is_guest {
        header = header.justify_end();
    } else {
        header = header.child(
            text(title.to_owned())
                .font(
                    ui_text(s, 17.0, 600.0)
                        .family(rich_text::SERIF_FAMILY),
                )
                .color(palette.fg()),
        );
    }

    if !follow {
        header = header.child(
            row()
                .gap(4.0)
                .child(
                    Button::new("Prev")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .icon(&icons::CHEVRON_LEFT)
                        .on_press(move |s: &mut AppState| step_study_chapter(s, is_guest, false))
                        .build(kit),
                )
                .child(
                    Button::new("Next")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .icon(&icons::CHEVRON_RIGHT)
                        .on_press(move |s: &mut AppState| step_study_chapter(s, is_guest, true))
                        .build(kit),
                ),
        );
    }
    if !(is_guest && follow) {
        inner = inner.child(header).child(h_rule(palette));
    }

    if sections.is_empty() {
        inner = inner.child(
            text(empty_msg.to_owned())
                .w_full()
                .wrap()
                .font(ui_text(s, 13.5, 400.0))
                .color(palette.muted_color()),
        );
    } else {
        for (idx, (verse, heading, body)) in sections.iter().enumerate() {
            let is_current = *verse == at.verse && at.verse > 0;
            inner = inner.child(
                col()
                    .key(format!("{prefix}-sec-{}-{idx}", tab.id))
                    .w_full()
                    .gap(6.0)
                    .pb(10.0)
                    .child(
                        text(heading.clone())
                            .font(ui_text(s, 13.5, 600.0))
                            .color(if is_current {
                                palette.accent_color()
                            } else {
                                palette.muted_color()
                            }),
                    )
                    .child(rich_text::render_cited_text(
                        &format!("{prefix}-body-{}-{idx}", tab.id),
                        body,
                        &s.books,
                        s.config.font_size,
                        palette,
                        true,
                        overlays::handle_cite_click,
                        overlays::handle_cite_secondary,
                    ))
                    .child(h_rule(palette)),
            );
        }
    }

    let mut content_row = row().w_full().justify_center().items_stretch();
    if !is_guest {
        content_row = content_row
            .child(passage::column_resize_handle("col-handle-left", -1.0, palette))
            .child(inner)
            .child(passage::column_resize_handle("col-handle-right", 1.0, palette));
    } else {
        content_row = content_row.child(inner);
    }

    col()
        .key(format!("{prefix}-scroll-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(content_row)
}

fn step_study_chapter(s: &mut AppState, is_guest: bool, forward: bool) {
    let Some(db) = s.db.clone() else { return };
    let cur = {
        let tab = if is_guest {
            match s.current_tab().guest.as_deref() {
                Some(g) => g,
                None => return,
            }
        } else {
            s.current_tab()
        };
        match tab.kind {
            TabKind::Mhc { at, .. } | TabKind::Tsk { at, .. } => at,
            _ => return,
        }
    };
    let next = if forward {
        nav::next_chapter(&db, &s.books, cur).ok()
    } else {
        nav::prev_chapter(&db, &s.books, cur).ok()
    };
    let Some(target) = next else { return };
    let tab = if is_guest {
        match s.current_tab_mut().guest.as_deref_mut() {
            Some(g) => g,
            None => return,
        }
    } else {
        s.current_tab_mut()
    };
    match &mut tab.kind {
        TabKind::Mhc { at, .. } | TabKind::Tsk { at, .. } => *at = target,
        _ => {}
    }
    s.ensure_active_loaded();
}

pub fn render_note_editor(
    s: &AppState,
    tab: &Tab,
    at: Ref,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let title = nav::format_ref(&s.books, at);
    let toast_title = title.clone();
    let col_w = s.effective_column_width();
    let editor = TextArea::new(&tab.note_editor)
        .placeholder("Write your study note for this verse…")
        .width(None)
        .rows(12)
        .plain()
        .on_edit(move |s: &mut AppState| {
            if is_guest {
                &mut s.current_tab_mut().guest.as_deref_mut().unwrap().note_editor
            } else {
                &mut s.current_tab_mut().note_editor
            }
        })
        .on_key_preview(move |s: &mut AppState, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Enter && !ev.mods.ctrl && !ev.mods.cmd {
                let ed = if is_guest {
                    &mut s.current_tab_mut().guest.as_deref_mut().unwrap().note_editor
                } else {
                    &mut s.current_tab_mut().note_editor
                };
                ed.insert("\n");
                s.save_active_note(is_guest);
                return true;
            }
            false
        })
        .on_change(move |s: &mut AppState, _: &mut Tx| {
            s.save_active_note(is_guest);
        })
        .build(kit)
        .key(format!("note-edit-{}", tab.id));

    let editor_box = col()
        .w_full()
        .padding(8.0)
        .radius(8.0)
        .fill(palette.elevated_color())
        .border(1.0, palette.border_color())
        .child(editor);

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
                .child(
                    text(format!("Note · {title}"))
                        .font(
                            ui_text(s, 17.0, 600.0)
                                .family(rich_text::SERIF_FAMILY),
                        )
                        .color(palette.fg()),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            Button::new("Save")
                                .variant(ButtonVariant::Contrast)
                                .control_size(ControlSize::Small)
                                .on_press(move |s: &mut AppState| {
                                    s.save_active_note(is_guest);
                                    s.set_toast(format!("Saved note for {toast_title}"));
                                })
                                .build(kit),
                        )
                        .child(
                            Button::new("Open verse")
                                .variant(ButtonVariant::Ghost)
                                .control_size(ControlSize::Small)
                                .on_press(move |s: &mut AppState| {
                                    s.navigate_to(at, true);
                                })
                                .build(kit),
                        ),
                ),
        )
        .child(editor_box);

    let mut note_row = row().w_full().justify_center().items_stretch();
    if !is_guest {
        note_row = note_row
            .child(passage::column_resize_handle("col-handle-left", -1.0, palette))
            .child(inner)
            .child(passage::column_resize_handle("col-handle-right", 1.0, palette));
    } else {
        note_row = note_row.child(inner);
    }

    col()
        .key(format!("note-pane-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(note_row)
}
