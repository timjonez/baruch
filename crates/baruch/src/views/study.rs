//! Study reading panes: Matthew Henry's Commentary, Treasury of Scripture Knowledge,
//! and the side-by-side Verse Note editor.

use crate::icons;
use crate::nav::{self, Ref};
use crate::rich_text;
use crate::state::{AppState, StudyCache, Tab};
use crate::theme::Palette;
use crate::views::{guest_actions, h_rule, overlays, pane_bar_h, passage, ui_text};
use crate::workspace::TabKind;
use rune::{El, Key, KeyEvent, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, TextArea};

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
        &tab.mhc,
        at,
        follow,
        is_guest,
        "mhc",
        "Henry",
        "No Matthew Henry commentary for this chapter.",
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
        &tab.tsk,
        at,
        follow,
        is_guest,
        "tsk",
        "Treasury",
        "No Treasury cross-references for this chapter.",
        palette,
        kit,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_commentary_sections(
    s: &AppState,
    tab: &Tab,
    cache: &StudyCache,
    at: Ref,
    follow: bool,
    is_guest: bool,
    prefix: &str,
    label: &str,
    empty_msg: &str,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let title = &cache.title;
    let sections = &cache.sections;
    let col_w = s.effective_column_width();
    let mut inner = col()
        .w_full()
        .max_w(col_w)
        .px(24.0)
        .py(20.0)
        .gap(14.0);

    // In a split pane the guest header or nav bar already shows the title
    if !is_guest {
        inner = inner
            .child(
                row().w_full().center_y().pb(4.0).child(
                    text(title.to_owned())
                        .font(
                            ui_text(s, 17.0, 600.0)
                                .family(rich_text::SERIF_FAMILY),
                        )
                        .color(palette.fg()),
                ),
            )
            .child(h_rule(palette));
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
                        s.references(),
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

    let scroll_key = format!("{prefix}-scroll-{}-{}-{}", tab.id, at.book, at.chapter);
    let scroll_y_track = cache.scroll_y.clone();
    let scroll_y_restore = cache.scroll_y.clone();
    let restore_key = scroll_key.clone();
    let scroll_area = col()
        .key(scroll_key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .on_scroll_offset(move |pos| {
            scroll_y_track.set(pos.offset[1]);
        })
        .on_mount(move |_: &mut AppState, tx: &mut Tx| {
            tx.live_only();
            let y = scroll_y_restore.get();
            if y > 0.0 {
                tx.scroll_to_y(restore_key.clone(), y);
            }
        })
        .child(content_row);

    if follow {
        return scroll_area;
    }
    col()
        .key(format!("{prefix}-pane-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(study_nav_bar(s, tab, label, at, is_guest, palette, kit))
        .child(h_rule(palette))
        .child(scroll_area)
}

/// Navigation bar for a commentary pane that walks on its own (not following the
/// passage): centered `< [Book] [Chapter] >`, like the passage bar. A side pane
/// shows its label on the left and carries the pane actions on the right.
fn study_nav_bar(
    s: &AppState,
    tab: &Tab,
    label: &str,
    at: Ref,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let book_name = s
        .books
        .iter()
        .find(|b| b.id == at.book)
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "Genesis".into());

    let mut start = row().w(0.0).grow(1.0).center_y();
    let mut end = row().w(0.0).grow(1.0).center_y().justify_end();
    if is_guest {
        start = start.child(
            text(label.to_owned())
                .min_w(0.0)
                .font(ui_text(s, 13.0, 600.0))
                .color(palette.muted_color())
                .truncate(),
        );
        end = end.child(guest_actions(tab, true, kit));
    }

    row()
        .key(if is_guest { "study-toolbar-guest" } else { "study-toolbar" })
        .w_full()
        .h(pane_bar_h(s))
        .px(12.0)
        .center_y()
        .justify_between()
        .fill(palette.bg())
        .child(start)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    IconButton::new(&icons::CHEVRON_LEFT)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .help("Previous chapter")
                        .on_press(move |s: &mut AppState| step_study_chapter(s, is_guest, false))
                        .build(kit)
                        .key(if is_guest { "study-prev-guest" } else { "study-prev" }),
                )
                .child(passage::book_chapter_pickers(
                    s,
                    &book_name,
                    at,
                    is_guest,
                    ControlSize::Regular,
                    kit,
                ))
                .child(
                    IconButton::new(&icons::CHEVRON_RIGHT)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .help("Next chapter")
                        .on_press(move |s: &mut AppState| step_study_chapter(s, is_guest, true))
                        .build(kit)
                        .key(if is_guest { "study-next-guest" } else { "study-next" }),
                ),
        )
        .child(end)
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
        .placeholder("Write a study note for this verse…")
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
