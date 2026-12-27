//! Bookmarks and Notes views.

use crate::icons;
use crate::nav;
use crate::rich_text;
use crate::state::{AppState, RefPart, Tab};
use crate::theme::Palette;
use crate::user_db;
use crate::views::{h_rule, passage, preserve_scroll, ui_text};
use crate::workspace::TabKind;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Field, IconButton, IconButtonVariant, Kit};

fn render_marks_header(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let is_bookmarks = matches!(tab.kind, TabKind::Bookmarks);
    let at = s.picker_ref(is_guest);
    let has_verse = s.db
        .as_deref()
        .is_some_and(|db| baruch_db::get_verse(db, at.book, at.chapter, at.verse).is_ok());
    let (title, action, already_bookmarked) = if is_bookmarks {
        let bookmarked = s.bookmarks_cache.iter().any(|bm| bm.at() == at);
        let action = if bookmarked {
            "Bookmarked"
        } else {
            "Add bookmark"
        };
        ("Bookmarks", action, bookmarked)
    } else {
        let has_note = s.notes_cache.iter().any(|note| note.at() == at);
        let action = if has_note { "Edit note" } else { "Add note" };
        ("Study Notes", action, false)
    };

    let size = ControlSize::Small;
    let book = nav::book_name(&s.books, at.book);
    let controls = passage::book_chapter_pickers(s, book, at, is_guest, size, kit)
        .w_full()
        .flex_wrap()
        .child(passage::ref_number_picker(s, RefPart::Verse, at, is_guest, size, kit))
        .child(
            Button::new(action)
                .variant(ButtonVariant::Contrast)
                .control_size(size)
                .disabled(!has_verse || already_bookmarked || s.user_db.is_none())
                .on_press(move |s: &mut AppState| {
                    if is_bookmarks {
                        s.add_bookmark(at);
                    } else {
                        s.open_note_for(at);
                    }
                })
                .build(kit)
                .key(format!("marks-submit-{}", tab.id)),
        );
    let mut field = Field::new()
        .label("Verse reference")
        .control(controls)
        .error_opt((!has_verse).then_some("That verse does not exist."));
    if s.user_db.is_none() {
        field = field.suffix("Saved bookmarks and notes are unavailable.");
    }

    col()
        .w_full()
        .gap(12.0)
        .child(
            text(title)
                .font(ui_text(s, 20.0, 600.0).family(rich_text::SERIF_FAMILY))
                .color(palette.fg()),
        )
        .child(field.build(kit))
}

pub fn render_bookmarks(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let col_w = s.effective_column_width();
    let mut inner = col()
        .w_full()
        .max_w(col_w)
        .px(24.0)
        .py(20.0)
        .gap(12.0)
        .child(render_marks_header(s, tab, is_guest, palette, kit))
        .child(h_rule(palette));

    if s.bookmarks_cache.is_empty() {
        inner = inner.child(
            text("No bookmarks yet. Choose a verse reference above to add one.")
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

    preserve_scroll(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(row().w_full().justify_center().child(inner)),
        tab,
        "bookmarks",
        "bookmarks-view",
    )
}

/// Lines of note text shown per row in the Notes list; the full note opens on click.
const NOTE_PREVIEW_LINES: usize = 2;

/// One-paragraph preview of a note: line breaks and runs of whitespace collapse to
/// single spaces so the clamp shows content rather than blank lines.
fn note_preview(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn render_notes(s: &AppState, tab: &Tab, is_guest: bool, palette: &Palette, kit: &Kit) -> El {
    let col_w = s.effective_column_width();
    let mut inner = col()
        .w_full()
        .max_w(col_w)
        .px(24.0)
        .py(20.0)
        .gap(12.0)
        .child(render_marks_header(s, tab, is_guest, palette, kit))
        .child(h_rule(palette));

    if s.notes_cache.is_empty() {
        inner = inner.child(
            text("No notes yet. Choose a verse reference above to write one.")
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

    preserve_scroll(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(row().w_full().justify_center().child(inner)),
        tab,
        "notes",
        "notes-view",
    )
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
