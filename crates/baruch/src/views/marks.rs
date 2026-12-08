//! Bookmarks and Notes views.

use crate::icons;
use crate::nav;
use crate::rich_text;
use crate::state::AppState;
use crate::theme::Palette;
use crate::user_db;
use crate::views::{h_rule, ui_text};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

pub fn render_bookmarks(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let col_w = s.effective_column_width();
    let target = s.active_ref();
    let target_label = nav::format_ref(&s.books, target);
    let already_bookmarked = s.bookmarks_cache.iter().any(|bm| bm.at() == target);
    let mut inner = col()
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
                    text("Bookmarks")
                        .font(
                            ui_text(s, 20.0, 600.0)
                                .family(rich_text::SERIF_FAMILY),
                        )
                        .color(palette.fg()),
                )
                .child(
                    Button::new(if already_bookmarked {
                        format!("Bookmarked {target_label}")
                    } else {
                        format!("Bookmark {target_label}")
                    })
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Small)
                    .disabled(already_bookmarked)
                    .on_press(move |s: &mut AppState| s.toggle_bookmark(target))
                    .build(kit),
                ),
        )
        .child(h_rule(palette));

    if s.bookmarks_cache.is_empty() {
        inner = inner.child(
            text("No bookmarks yet. Press Ctrl+D or right-click a verse to add one.")
                .w_full()
                .wrap()
                .font(ui_text(s, 13.5, 400.0))
                .color(palette.muted_color()),
        );
    } else {
        for (idx, bm) in s.bookmarks_cache.iter().enumerate() {
            let at = bm.at();
            let title = nav::format_ref(&s.books, at);
            let quote = s
                .db
                .as_deref()
                .map(|c| user_db::verse_quote(c, bm.book, bm.chapter, bm.verse))
                .unwrap_or_default();
            inner = inner.child(
                row()
                    .key(format!("bm-row-{idx}"))
                    .w_full()
                    .padding(12.0)
                    .gap(12.0)
                    .radius(8.0)
                    .justify_between()
                    .center_y()
                    .fill(palette.elevated_color())
                    .hover_fill(palette.hover_color())
                    .border(1.0, palette.border_color())
                    .on_press(move |s: &mut AppState| s.navigate_to(at, true))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                text(title)
                                    .font(ui_text(s, 13.5, 600.0))
                                    .color(palette.accent_color()),
                            )
                            .child(
                                text(quote)
                                    .w_full()
                                    .wrap()
                                    .font(ui_text(s, 13.0, 400.0).lh((19.0 * s.ui_scale()).round()))
                                    .color(palette.fg()),
                            ),
                    )
                    .child(
                        IconButton::new(&icons::CLOSE)
                            .variant(IconButtonVariant::GhostMuted)
                            .control_size(ControlSize::Mini)
                            .help("Remove bookmark")
                            .on_press(move |s: &mut AppState| s.toggle_bookmark(at))
                            .build(kit),
                    ),
            );
        }
    }

    col()
        .key("bookmarks-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(row().w_full().justify_center().child(inner))
}

/// Lines of note text shown per row in the Notes list; the full note opens on click.
const NOTE_PREVIEW_LINES: usize = 2;

/// One-paragraph preview of a note: line breaks and runs of whitespace collapse to
/// single spaces so the clamp shows content rather than blank lines.
fn note_preview(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn render_notes(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let col_w = s.effective_column_width();
    let target = s.active_ref();
    let target_label = nav::format_ref(&s.books, target);
    let has_note = s.notes_cache.iter().any(|note| note.at() == target);
    let mut inner = col()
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
                    text("Study Notes")
                        .font(
                            ui_text(s, 20.0, 600.0)
                                .family(rich_text::SERIF_FAMILY),
                        )
                        .color(palette.fg()),
                )
                .child(
                    Button::new(if has_note {
                        format!("Edit note on {target_label}")
                    } else {
                        format!("Add note on {target_label}")
                    })
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut AppState| s.open_note_for(target))
                    .build(kit),
                ),
        )
        .child(h_rule(palette));

    if s.notes_cache.is_empty() {
        inner = inner.child(
            text("No notes yet. Press Ctrl+Shift+N or right-click a verse to add one.")
                .w_full()
                .wrap()
                .font(ui_text(s, 13.5, 400.0))
                .color(palette.muted_color()),
        );
    } else {
        for (idx, note) in s.notes_cache.iter().enumerate() {
            let at = note.at();
            let title = nav::format_ref(&s.books, at);
            inner = inner.child(
                col()
                    .key(format!("note-list-row-{idx}"))
                    .w_full()
                    .padding(12.0)
                    .gap(6.0)
                    .radius(8.0)
                    .fill(palette.elevated_color())
                    .hover_fill(palette.hover_color())
                    .border(1.0, palette.border_color())
                    .on_press(move |s: &mut AppState| s.open_note_for(at))
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .center_y()
                            .child(
                                text(title)
                                    .font(ui_text(s, 13.5, 600.0))
                                    .color(palette.accent_color()),
                            )
                            .child(
                                row()
                                    .gap(4.0)
                                    .child(
                                        Button::new("Open verse")
                                            .variant(ButtonVariant::Ghost)
                                            .control_size(ControlSize::Small)
                                            .on_press(move |s: &mut AppState| {
                                                s.navigate_to(at, true);
                                            })
                                            .build(kit),
                                    )
                                    .child(
                                        IconButton::new(&icons::CLOSE)
                                            .variant(IconButtonVariant::GhostMuted)
                                            .control_size(ControlSize::Mini)
                                            .help("Delete note")
                                            .on_press(move |s: &mut AppState| {
                                                s.delete_note(at);
                                            })
                                            .build(kit),
                                    ),
                            ),
                    )
                    .child(
                        text(note_preview(&note.text))
                            .w_full()
                            .max_lines(NOTE_PREVIEW_LINES)
                            .font(ui_text(s, 13.5, 400.0).lh((20.0 * s.ui_scale()).round()))
                            .color(palette.muted_color()),
                    ),
            );
        }
    }

    col()
        .key("notes-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(row().w_full().justify_center().child(inner))
}

#[cfg(test)]
mod tests {
    use super::note_preview;

    #[test]
    fn note_preview_collapses_line_breaks() {
        assert_eq!(
            note_preview("\n\n  First thought.\n\nSecond   line\tthird\n"),
            "First thought. Second line third"
        );
        assert_eq!(note_preview("   \n "), "");
    }
}
