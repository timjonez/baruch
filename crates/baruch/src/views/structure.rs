//! Passage Structure pane: a chapter one clause per line, with indent guides,
//! relationship labels, and connecting words emphasized.

use crate::icons;
use crate::nav::{self, Ref};
use crate::rich_text;
use crate::state::{AppState, Tab};
use crate::structure::{Mode, Relation};
use crate::structure_state::{line_key, StructureState};
use crate::theme::Palette;
use crate::views::{
    center_column, eyebrow, guest_actions, h_rule, pane_bar_h, passage, preserve_scroll,
    toggle_button, ui_text,
};
use rune::{col, el, row, text, El, KeyEvent, Span, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

/// Width of one indent step, before UI scaling.
const INDENT_STEP: f32 = 22.0;
/// Width of the verse-number gutter, before UI scaling.
const GUTTER_W: f32 = 30.0;

pub fn render_structure(
    s: &AppState,
    tab: &Tab,
    at: Ref,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let st = &tab.structure;
    let body = if st.words.is_empty() {
        empty_state(s, palette)
    } else {
        col()
            .w_full()
            .gap(14.0)
            .child(status_line(s, st, palette))
            .child(lines(s, tab, is_guest, palette))
    };

    let column = col().w_full().px(20.0).py(18.0).gap(12.0).child(body);

    let scroll = preserve_scroll(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(center_column(
                column,
                Some(s.effective_column_width() + 80.0),
            )),
        tab,
        "structure",
        format!("st-scroll-{}-{}-{}", tab.id, at.book, at.chapter),
    );

    col()
        .key(format!("st-pane-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .focusable(true)
        .on_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            s.structure_key(is_guest, ev, tx)
        })
        .child(nav_bar(s, tab, at, is_guest, palette, kit))
        .child(h_rule(palette))
        .child(toolbar(s, st, is_guest, palette, kit))
        .child(h_rule(palette))
        .child(scroll)
}

fn empty_state(s: &AppState, palette: &Palette) -> El {
    col().w_full().py(24.0).gap(6.0).child(
        text("No text was found for this chapter. Pick another chapter above.")
            .w_full()
            .wrap()
            .font(ui_text(s, 13.5, 400.0))
            .color(palette.muted_color()),
    )
}

/// `< [Book] [Chapter] >` with the pane's name on the left and, beside a
/// passage, the side-pane actions on the right.
fn nav_bar(s: &AppState, tab: &Tab, at: Ref, is_guest: bool, palette: &Palette, kit: &Kit) -> El {
    let book_name = nav::book_name(&s.books, at.book).to_owned();
    let mut end = row().w(0.0).grow(1.0).center_y().justify_end();
    if is_guest {
        end = end.child(guest_actions(tab, true, kit));
    }
    let step = |forward: bool| {
        IconButton::new(if forward {
            &icons::CHEVRON_RIGHT
        } else {
            &icons::CHEVRON_LEFT
        })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .help(if forward {
            "Next chapter"
        } else {
            "Previous chapter"
        })
        .on_press(move |s: &mut AppState| s.structure_step_chapter(is_guest, forward))
        .build(kit)
        .key(format!(
            "st-step-{}-{}",
            if forward { "next" } else { "prev" },
            u8::from(is_guest)
        ))
    };
    row()
        .key(if is_guest { "st-bar-guest" } else { "st-bar" })
        .w_full()
        .h(pane_bar_h(s))
        .px(12.0)
        .center_y()
        .fill(palette.bg())
        .child(
            row().w(0.0).grow(1.0).center_y().child(
                text("Structure")
                    .min_w(0.0)
                    .font(ui_text(s, 13.0, 600.0))
                    .color(palette.muted_color())
                    .truncate(),
            ),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(step(false))
                .child(passage::book_chapter_pickers(
                    s,
                    &book_name,
                    at,
                    is_guest,
                    ControlSize::Regular,
                    kit,
                ))
                .child(step(true)),
        )
        .child(end)
}

fn tool(
    label: &str,
    help: &str,
    key: String,
    kit: &Kit,
    f: impl Fn(&mut AppState) + 'static,
) -> El {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .help(help)
        .on_press(f)
        .build(kit)
        .key(key)
}

fn toolbar(s: &AppState, st: &StructureState, is_guest: bool, palette: &Palette, kit: &Kit) -> El {
    let g = u8::from(is_guest);
    let mode_btn = |mode: Mode, help: &'static str| {
        toggle_button(mode.label(), st.doc.mode == mode, kit)
            .help(help)
            .on_press(move |s: &mut AppState| s.structure_set_mode(is_guest, mode))
            .build(kit)
            .key(format!("st-mode-{}-{g}", mode.as_str()))
    };
    // Groups wrap as units, so a narrow pane never strands half a group.
    let group = || row().gap(2.0).center_y();
    let view_group = group()
        .child(mode_btn(Mode::Prose, "Draft clause by clause (prose)"))
        .child(mode_btn(
            Mode::Poetry,
            "Draft half-lines at colons and semicolons (poetry)",
        ))
        .child(
            toggle_button("Connectives", st.show_connectives, kit)
                .help("Emphasize connecting words: for, therefore, but, that…")
                .on_press(move |s: &mut AppState| s.structure_toggle_connectives(is_guest))
                .build(kit)
                .key(format!("st-conn-{g}")),
        );
    let line_group = group()
        .child(tool(
            "Break",
            "Start a new line at the cursor (Enter)",
            format!("st-break-{g}"),
            kit,
            move |s| {
                s.structure_break(is_guest);
            },
        ))
        .child(tool(
            "Join",
            "Join this line to the one above (Backspace)",
            format!("st-join-{g}"),
            kit,
            move |s| {
                s.structure_join(is_guest);
            },
        ))
        .child(tool(
            "Outdent",
            "Move this line left (Shift+Tab)",
            format!("st-out-{g}"),
            kit,
            move |s| {
                s.structure_indent(is_guest, -1);
            },
        ))
        .child(tool(
            "Indent",
            "Indent this line under the one above (Tab)",
            format!("st-in-{g}"),
            kit,
            move |s| {
                s.structure_indent(is_guest, 1);
            },
        ));
    let doc_group = group()
        .child(tool(
            "Undo",
            "Undo (Ctrl+Z)",
            format!("st-undo-{g}"),
            kit,
            move |s| {
                s.structure_undo(is_guest);
            },
        ))
        .child(tool(
            if st.confirm_redraft {
                "Confirm re-draft"
            } else {
                "Re-draft"
            },
            "Replace the layout with a fresh suggestion",
            format!("st-redraft-{g}"),
            kit,
            move |s| s.structure_redraft(is_guest),
        ))
        .child(tool(
            "Export",
            "Save as Markdown",
            format!("st-export-{g}"),
            kit,
            move |s| s.export_structure(is_guest),
        ));
    let edit_tools = row()
        .w_full()
        .flex_wrap()
        .gaps(2.0, 14.0)
        .center_y()
        .child(view_group)
        .child(line_group)
        .child(doc_group);

    let current = st.doc.lines.get(st.selected_line()).and_then(|l| l.label);
    let mut labels = row()
        .gap(2.0)
        .center_y()
        .flex_wrap()
        .child(eyebrow(s, "Relation", palette).pr(6.0));
    for relation in Relation::ALL {
        labels = labels.child(
            toggle_button(relation.label(), current == Some(relation), kit)
                .help(format!(
                    "{} — {} (key {})",
                    relation.label(),
                    relation.hint(),
                    relation.shortcut()
                ))
                .on_press(move |s: &mut AppState| {
                    s.structure_label(is_guest, Some(relation));
                })
                .build(kit)
                .key(format!("st-label-{}-{g}", relation.shortcut())),
        );
    }

    col()
        .key(format!("st-tools-{g}"))
        .w_full()
        .px(12.0)
        .py(6.0)
        .gap(4.0)
        .fill(palette.bg())
        .child(edit_tools)
        .child(labels)
}

fn status_line(s: &AppState, st: &StructureState, palette: &Palette) -> El {
    let status = if st.saved {
        "Your layout · saved automatically"
    } else {
        "Suggested draft · edit it to make it yours"
    };
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(status)
                .font(ui_text(s, 12.5, 600.0))
                .color(if st.saved { palette.accent_color() } else { palette.muted_color() }),
        )
        .child(
            text(
                "Click a word to place the cursor; click it again or press Enter to break the line there. \
                 Tab indents, Shift+Tab outdents, Backspace joins, 1–9 set a relation, Ctrl+Z undoes.",
            )
            .w_full()
            .wrap()
            .font(ui_text(s, 12.0, 400.0))
            .color(palette.dim_color()),
        )
}

fn lines(s: &AppState, tab: &Tab, is_guest: bool, palette: &Palette) -> El {
    let st = &tab.structure;
    let selected = st.selected_line();
    let mut out = col().w_full().gap(2.0);
    for idx in 0..st.doc.lines.len() {
        out = out.child(line_row(s, tab, idx, idx == selected, is_guest, palette));
    }
    out
}

fn line_row(
    s: &AppState,
    tab: &Tab,
    idx: usize,
    is_selected: bool,
    is_guest: bool,
    palette: &Palette,
) -> El {
    let st = &tab.structure;
    let line = st.doc.lines[idx];
    let range = st.doc.line_words(idx, st.words.len());
    let scale = s.ui_scale();

    // The first verse that begins on this line numbers it in the gutter.
    let verse_here = range
        .clone()
        .find(|&w| w == 0 || st.words[w - 1].verse != st.words[w].verse)
        .map(|w| st.words[w].verse);
    let gutter = row()
        .w((GUTTER_W * scale).round())
        .pt(4.0)
        .justify_end()
        .pr(8.0)
        .child(
            text(verse_here.map(|v| v.to_string()).unwrap_or_default())
                .font(ui_text(s, 11.0, 600.0))
                .color(palette.dim_color()),
        );

    let mut guides = row().items_stretch();
    for _ in 0..line.indent {
        guides = guides.child(
            row()
                .w((INDENT_STEP * scale).round())
                .items_stretch()
                .child(el().w(1.0).fill(palette.border_color())),
        );
    }

    let mut body = col().grow(1.0).min_w(0.0).gap(1.0);
    if let Some(label) = line.label {
        body = body.child(
            text(label.label().to_uppercase())
                .font(ui_text(s, 10.0, 700.0).tracking(1.1 * scale))
                .color(palette.accent_color()),
        );
    }
    body = body.child(words(s, tab, range, is_guest, palette));

    let mut line_el = row()
        .key(line_key(tab.id, idx))
        .w_full()
        .items_stretch()
        .py(3.0)
        .pr(8.0)
        .radius(6.0)
        .on_press(move |s: &mut AppState| {
            s.structure_select_line(is_guest, idx);
        })
        .child(gutter)
        .child(guides)
        .child(body);
    line_el = if is_selected {
        line_el.fill(palette.word_open_bg())
    } else {
        line_el.hover_fill(palette.hover_color())
    };
    line_el
}

fn words(
    s: &AppState,
    tab: &Tab,
    range: std::ops::Range<usize>,
    is_guest: bool,
    palette: &Palette,
) -> El {
    let st = &tab.structure;
    let size = rich_text::reading_px(s.config.font_size);
    // Tighter than reading prose: each clause should read as one block.
    let style = rich_text::serif_style(s.config.font_size).lh((size * 1.45).round());
    let space = (size * 0.27).round();
    let mut out = row().w_full().flex_wrap().gaps(0.0, space).items_start();
    for i in range {
        let w = &st.words[i];
        let connective = st
            .show_connectives
            .then(|| st.connectives.get(i).copied().flatten())
            .flatten();
        let mut word_style = style;
        let mut color = if w.title {
            palette.muted_color()
        } else {
            palette.fg()
        };
        if connective.is_some() {
            word_style.weight = 600.0;
            color = palette.accent_color();
        }
        let mut t = text(w.text.clone()).font(word_style).color(color);
        if w.italic || w.title {
            t = t.spans(vec![Span::new(0, w.text.len()).italic()]);
        }
        let mut cell = row()
            .key(format!("st-w-{}-{i}", tab.id))
            .radius(3.0)
            .px(1.0)
            .on_press(move |s: &mut AppState| {
                s.structure_click_word(is_guest, i);
            })
            .child(t);
        if let Some(r) = connective {
            cell = cell.help(format!("{} — {}", r.label(), r.hint()));
        }
        cell = if i == st.cursor {
            cell.fill(palette.selection_color())
        } else {
            cell.hover_fill(palette.hover_color())
        };
        out = out.child(cell);
    }
    out
}
