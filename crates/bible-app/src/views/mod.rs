//! Top-level Rune window layout: tab strip, toolbar, primary + split study pane,
//! toast notifications, and anchored overlays.

pub mod library;
pub mod marks;
pub mod overlays;
pub mod passage;
pub mod search;
pub mod study;
pub mod word_study;

use crate::icons;
use crate::nav;
use crate::state::{AppState, Overlay, Tab};
use crate::theme::Palette;
use crate::workspace::TabKind;
use rune::tok::TextStyle;
use rune::{Cx, El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

pub fn h_rule(palette: &Palette) -> El {
    el().w_full().h(1.0).fill(palette.border_color())
}

pub fn v_rule(palette: &Palette) -> El {
    el().w(1.0).h_full().fill(palette.border_color())
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let palette = Palette::resolve(cx.system_dark(), s.theme_override);
    let kit = palette.to_kit();

    if let Some(err) = &s.db_error {
        return db_error_view(err, &palette, &kit);
    }

    let tab_bar = render_tab_bar(s, &palette, &kit);
    let toolbar = render_toolbar(s, &palette, &kit);
    let body = render_workspace(s, &palette, &kit);

    let mut root = col()
        .key("bible-app-root")
        .w_full()
        .h_full()
        .fill(palette.bg())
        .child(tab_bar)
        .child(h_rule(&palette))
        .child(toolbar)
        .child(h_rule(&palette))
        .child(body);

    if let Some(msg) = &s.toast {
        root = root
            .child(h_rule(&palette))
            .child(render_toast(msg, &palette, &kit));
    }

    if !matches!(s.overlay, Overlay::None) {
        root = root.child(overlays::render_overlay(s, &palette, &kit));
    }

    root
}

fn db_error_view(err: &str, palette: &Palette, _kit: &Kit) -> El {
    col()
        .key("db-error")
        .w_full()
        .h_full()
        .center()
        .padding(32.0)
        .fill(palette.bg())
        .child(
            col()
                .max_w(520.0)
                .gap(12.0)
                .padding(24.0)
                .radius(12.0)
                .fill(palette.elevated_color())
                .border(1.0, palette.border_color())
                .child(
                    text("No Bible database found")
                        .font(TextStyle::new(18.0, 600.0))
                        .color(palette.fg()),
                )
                .child(
                    text(err.to_owned())
                        .font(TextStyle::new(13.5, 400.0).lh(20.0))
                        .color(palette.muted_color()),
                ),
        )
}

fn render_tab_bar(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let mut strip = row()
        .key("tab-strip")
        .w_full()
        .h(36.0)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .fill(palette.header_color());

    for (idx, tab) in s.tabs.iter().enumerate() {
        let active = idx == s.active_tab;
        let title = tab.title(&s.books);
        let tab_bg = if active {
            palette.bg()
        } else {
            palette.header_color()
        };
        let tab_fg = if active {
            palette.fg()
        } else {
            palette.muted_color()
        };

        let item = row()
            .key(format!("tab-{}", tab.id))
            .h(28.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(6.0)
            .fill(tab_bg)
            .border(if active { 1.0 } else { 0.0 }, palette.border_color())
            .on_press(move |s: &mut AppState| s.switch_tab(idx))
            .child(
                text(title)
                    .font(TextStyle::new(12.5, if active { 600.0 } else { 400.0 }))
                    .color(tab_fg)
                    .max_w(180.0)
                    .truncate(),
            )
            .child(
                IconButton::new(&icons::CLOSE)
                    .variant(IconButtonVariant::GhostMuted)
                    .control_size(ControlSize::Mini)
                    .help("Close tab")
                    .on_press(move |s: &mut AppState| s.close_tab(idx))
                    .build(kit)
                    .key(format!("tab-close-{}", tab.id)),
            );
        strip = strip.child(item);
    }

    strip = strip.child(
        IconButton::new(&icons::PLUS)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Mini)
            .help("New tab (Ctrl+T)")
            .on_press(|s: &mut AppState| s.new_tab(TabKind::Blank))
            .build(kit)
            .key("new-tab-btn"),
    );

    strip
}

fn render_toolbar(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let cur = s.current_tab();
    let at = s.active_ref();
    let book_name = s
        .books
        .iter()
        .find(|b| b.id == at.book)
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "Genesis".into());
    let can_back = cur.history.can_back();
    let can_fwd = cur.history.can_forward();

    let left = row()
        .gap(4.0)
        .center_y()
        .child(
            IconButton::new(&icons::ARROW_LEFT)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .disabled(!can_back)
                .help("Back in history (Alt+Shift+←)")
                .on_press(|s: &mut AppState| s.history_back())
                .build(kit)
                .key("nav-back"),
        )
        .child(
            IconButton::new(&icons::ARROW_RIGHT)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .disabled(!can_fwd)
                .help("Forward in history (Alt+Shift+→)")
                .on_press(|s: &mut AppState| s.history_forward())
                .build(kit)
                .key("nav-forward"),
        )
        .child(
            IconButton::new(&icons::CHEVRON_LEFT)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .help("Previous chapter (Alt+←)")
                .on_press(|s: &mut AppState| s.step_chapter(false))
                .build(kit)
                .key("prev-chapter"),
        )
        .child(
            Button::new(book_name)
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    let mut filter = TextEdit::new("");
                    filter.focused = true;
                    s.overlay = Overlay::BookPicker {
                        filter,
                        for_guest: false,
                    };
                })
                .build(kit)
                .key("book-picker-btn"),
        )
        .child(
            Button::new(format!("Ch. {}", at.chapter))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    s.overlay = Overlay::ChapterPicker {
                        book: at.book,
                        for_guest: false,
                    };
                })
                .build(kit)
                .key("chapter-picker-btn"),
        )
        .child(
            IconButton::new(&icons::CHEVRON_RIGHT)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .help("Next chapter (Alt+→)")
                .on_press(|s: &mut AppState| s.step_chapter(true))
                .build(kit)
                .key("next-chapter"),
        );

    let center = Button::new(format!("Go to · {}", nav::format_ref(&s.books, at)))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut AppState| {
            let mut input = TextEdit::new("");
            input.focused = true;
            s.overlay = Overlay::GotoDialog { input };
        })
        .build(kit)
        .key("goto-btn");

    let right = row()
        .gap(4.0)
        .center_y()
        .child(
            IconButton::new(&icons::SEARCH)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .help("Search (Ctrl+F)")
                .on_press(|s: &mut AppState| s.open_search_with_query("", true))
                .build(kit)
                .key("toolbar-search"),
        )
        .child(
            Button::new("Study")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    s.overlay = if matches!(s.overlay, Overlay::StudyMenu) {
                        Overlay::None
                    } else {
                        Overlay::StudyMenu
                    };
                })
                .build(kit)
                .key("study-menu-btn"),
        )
        .child(
            IconButton::new(&icons::MENU)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .help("Reading options & shortcuts")
                .on_press(|s: &mut AppState| {
                    s.overlay = if matches!(s.overlay, Overlay::AppMenu) {
                        Overlay::None
                    } else {
                        Overlay::AppMenu
                    };
                })
                .build(kit)
                .key("app-menu-btn"),
        );

    row()
        .key("toolbar")
        .w_full()
        .h(44.0)
        .px(12.0)
        .center_y()
        .justify_between()
        .fill(palette.header_color())
        .child(left)
        .child(center)
        .child(right)
}

fn render_workspace(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let tab = s.current_tab();
    let has_guest = tab.guest.is_some();

    if !has_guest {
        return col()
            .key("workspace-single")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(render_tab_content(s, tab, false, false, palette, kit));
    }

    let guest = tab.guest.as_deref().unwrap();
    let left_weight = s.split_ratio.clamp(0.28, 0.75);
    let right_weight = (1.0 - left_weight).max(0.25);

    let left_pane = col()
        .key("split-left")
        .grow(left_weight)
        .min_w(260.0)
        .min_h(0.0)
        .h_full()
        .child(render_tab_content(s, tab, false, true, palette, kit));

    let divider = el()
        .key("split-divider")
        .w(5.0)
        .h_full()
        .fill(palette.border_color())
        .on_drag(|s: &mut AppState, drag, _: &mut Tx| {
            let delta = drag.dx / s.window_width.max(600.0);
            s.split_ratio = (s.split_ratio + delta).clamp(0.30, 0.72);
        });

    let right_pane = col()
        .key("split-right")
        .grow(right_weight)
        .min_w(280.0)
        .min_h(0.0)
        .h_full()
        .fill(palette.bg())
        .child(render_guest_header(s, guest, palette, kit))
        .child(h_rule(palette))
        .child(render_tab_content(s, guest, true, true, palette, kit));

    row()
        .key("workspace-split")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(left_pane)
        .child(divider)
        .child(right_pane)
}

fn render_guest_header(s: &AppState, guest: &Tab, palette: &Palette, kit: &Kit) -> El {
    let title = guest.title(&s.books);
    let show_follow = matches!(
        guest.kind,
        TabKind::Mhc { .. } | TabKind::Tsk { .. } | TabKind::WordStudy { .. }
    );
    let following = guest.kind.follows_verse();

    let mut actions = row().gap(4.0).center_y();
    if show_follow {
        actions = actions.child(
            Button::new(if following { "Following" } else { "Follow" })
                .variant(if following {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Mini)
                .on_press(|s: &mut AppState| s.toggle_follow(true))
                .build(kit)
                .key("guest-follow-btn"),
        );
    }
    actions = actions
        .child(
            Button::new("Move to tab")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Mini)
                .on_press(|s: &mut AppState| s.move_guest_to_tab())
                .build(kit)
                .key("guest-move-tab"),
        )
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Mini)
                .help("Close side pane")
                .on_press(|s: &mut AppState| s.close_guest())
                .build(kit)
                .key("guest-close"),
        );

    row()
        .key("guest-header")
        .w_full()
        .h(36.0)
        .px(12.0)
        .center_y()
        .justify_between()
        .fill(palette.header_color())
        .child(
            text(title)
                .font(TextStyle::new(13.0, 600.0))
                .color(palette.fg())
                .truncate(),
        )
        .child(actions)
}

fn render_tab_content(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    in_split: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    match &tab.kind {
        TabKind::Passage { at } => {
            passage::render_passage(s, tab, *at, is_guest, in_split, palette, kit)
        }
        TabKind::Mhc { at, follow } => {
            study::render_mhc(s, tab, *at, *follow, is_guest, palette, kit)
        }
        TabKind::Tsk { at, follow } => {
            study::render_tsk(s, tab, *at, *follow, is_guest, palette, kit)
        }
        TabKind::Note { at } => study::render_note_editor(s, tab, *at, is_guest, palette, kit),
        TabKind::Search => search::render_search(s, tab, is_guest, palette, kit),
        TabKind::WordStudy { range, follow } => {
            word_study::render_word_study(s, tab, *range, *follow, is_guest, palette, kit)
        }
        TabKind::Library { .. } => library::render_library(s, tab, is_guest, palette, kit),
        TabKind::Bookmarks => marks::render_bookmarks(s, palette, kit),
        TabKind::Notes => marks::render_notes(s, palette, kit),
        TabKind::Blank => overlays::render_blank_launcher(s, palette, kit),
    }
}

fn render_toast(msg: &str, palette: &Palette, kit: &Kit) -> El {
    row()
        .key("toast-bar")
        .w_full()
        .h(34.0)
        .px(16.0)
        .center_y()
        .justify_between()
        .fill(palette.elevated_color())
        .child(
            text(msg.to_owned())
                .font(TextStyle::new(12.5, 500.0))
                .color(palette.fg()),
        )
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Mini)
                .help("Dismiss")
                .on_press(|s: &mut AppState| s.toast = None)
                .build(kit)
                .key("toast-dismiss"),
        )
}
