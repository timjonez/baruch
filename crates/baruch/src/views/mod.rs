//! Top-level Rune window layout: unified tab/header bar (tabs + new tab on left,
//! search + app menu on right), primary + split study pane, toast bar, and overlays.

pub mod launcher;
pub mod library;
pub mod marks;
pub mod overlays;
pub mod passage;
pub mod search;
pub mod structure;
pub mod study;
pub mod word_study;

use crate::analytics;
use crate::icons;
use crate::state::{AppState, Overlay, TAB_BAR_GAP, Tab};
use crate::theme::Palette;
use crate::updater::{self, UpdateStatus};
use crate::workspace::TabKind;
use rune::tok::TextStyle;
use rune::{Anim, Cursor, Cx, El, Phase, Spring, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

pub fn h_rule(palette: &Palette) -> El {
    el().w_full().h(1.0).fill(palette.border_color())
}

/// Keys `el` with `key` and remembers its vertical scroll offset in `tab` under `slot`.
/// Remounting with the same `key` restores the saved offset; a different `key` opens at the top.
pub fn preserve_scroll(el: El, tab: &Tab, slot: &'static str, key: impl Into<String>) -> El {
    let key = key.into();
    preserve_scroll_for(el, tab, slot, key.clone(), key)
}

/// Like [`preserve_scroll`], when the element key stays fixed (e.g. `"bookmarks-view"`)
/// while `content_key` identifies which content the saved offset belongs to.
pub fn preserve_scroll_for(
    el: El,
    tab: &Tab,
    slot: &'static str,
    key: impl Into<String>,
    content_key: impl Into<String>,
) -> El {
    let key = key.into();
    let content_key = content_key.into();
    let track_map = tab.scroll_offsets.clone();
    let track_content = content_key.clone();
    let restore_map = tab.scroll_offsets.clone();
    let restore_key = key.clone();
    let restore_content = content_key;
    el.key(key)
        .on_scroll_offset(move |pos| {
            track_map
                .borrow_mut()
                .insert(slot, (track_content.clone(), pos.offset[1]));
        })
        .on_mount(move |_: &mut AppState, tx: &mut Tx| {
            tx.live_only();
            if let Some((saved_content, y)) = restore_map.borrow().get(slot) {
                if saved_content == &restore_content && *y > 0.0 {
                    tx.scroll_to_y(restore_key.clone(), *y);
                }
            }
        })
}

/// Caps `content` at `max_w` and centers it in the available width; `None` leaves it
/// edge-to-edge. Tool views use this so a full tab keeps the reading column's measure.
pub fn center_column(content: El, max_w: Option<f32>) -> El {
    match max_w {
        Some(w) => row().w_full().justify_center().child(content.max_w(w)),
        None => content,
    }
}

pub fn v_rule(palette: &Palette) -> El {
    el().w(1.0).h_full().fill(palette.border_color())
}

pub fn ui_text(s: &AppState, size: f32, weight: f32) -> TextStyle {
    TextStyle::new((size * s.ui_scale()).round(), weight)
}

/// Small tracked-caps label for section groups and chapter openers ("LEXICONS", "JOHN").
pub fn eyebrow(s: &AppState, label: &str, palette: &Palette) -> El {
    text(label.to_uppercase())
        .font(ui_text(s, 11.0, 600.0).tracking(1.4 * s.ui_scale()))
        .color(palette.muted_color())
}

/// Shared height for the bar atop every pane so side-by-side bottom rules line up.
pub fn pane_bar_h(s: &AppState) -> f32 {
    (40.0 * s.ui_scale()).round()
}

/// Neutral button that opens a picker, with a trailing chevron that flips while open.
pub fn dropdown_button(
    s: &AppState,
    label: impl Into<String>,
    open: bool,
    size: ControlSize,
    kit: &Kit,
) -> Button {
    let chevron = if open {
        kit.glyph.chevron_up
    } else {
        kit.glyph.chevron_down
    };
    Button::new(label)
        .variant(ButtonVariant::Neutral)
        .control_size(size)
        .expanded(open)
        .trailing(icon(chevron, (14.0 * s.ui_scale()).round()).color(kit.c.icon_muted))
}

/// Small on/off filter button: ghost while off, pressed with a check mark while on.
pub fn toggle_button(label: impl Into<String>, on: bool, kit: &Kit) -> Button {
    let b = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .pressed(on);
    if on { b.icon(kit.glyph.check_small) } else { b }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let palette = Palette::resolve(cx.system_dark(), s.theme_override);
    analytics::observe_theme(palette.dark);
    let kit = palette.to_kit_scaled(s.ui_scale());

    if let Some(err) = &s.db_error {
        return db_error_view(err, &palette, &kit);
    }

    let win_size = cx.window_size();
    s.window_width.set(win_size.0);
    let header_h = (HEADER_HEIGHT * s.ui_scale()).round();
    cx.titlebar_height(header_h);
    let tab_rects: Vec<[f32; 2]> = s
        .tabs
        .iter()
        .map(|tab| {
            cx.window_layout(&format!("tab-{}", tab.id))
                .map(|r| [r[0], r[2]])
                .unwrap_or([0.0, 0.0])
        })
        .collect();
    let header = render_header_bar(s, header_h, cx.chrome_insets(), &tab_rects, &palette, &kit);
    let body = render_workspace(s, win_size.0, &palette, &kit);

    let mut root = col()
        .key("baruch-root")
        .w_full()
        .h_full()
        .fill(palette.bg())
        .child(header)
        .child(h_rule(&palette));

    if !matches!(s.update_status, UpdateStatus::Idle) {
        root = root
            .child(render_update_banner(s, &palette, &kit))
            .child(h_rule(&palette));
    }

    root = root.child(body);

    if let Some(msg) = &s.toast {
        root = root
            .child(h_rule(&palette))
            .child(render_toast(s, msg, &palette, &kit));
    }

    if !matches!(s.overlay, Overlay::None) {
        let picker_anchor = match &s.overlay {
            Overlay::BookPicker { for_guest, .. } => cx.window_layout(if *for_guest {
                "book-picker-btn-guest"
            } else {
                "book-picker-btn"
            }),
            Overlay::RefNumberPicker { part, for_guest, .. } => {
                cx.window_layout(passage::ref_number_picker_key(*part, *for_guest))
            }
            Overlay::WordStudyRangePicker { target, for_guest } => {
                cx.window_layout(word_study::ws_pick_btn_key(*target, *for_guest))
            }
            _ => None,
        };
        root = root.child(overlays::render_overlay(
            s,
            &palette,
            &kit,
            win_size,
            picker_anchor,
        ));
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
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(13.5, 400.0).lh(20.0))
                        .color(palette.muted_color()),
                ),
        )
}

/// Height of the tab bar, which doubles as the window's titlebar, before UI scaling.
pub const HEADER_HEIGHT: f32 = 42.0;

/// Unified top bar matching the original shell: tabs + '+' on the left,
/// Search and App Menu on the right. Where it replaces the window's titlebar, it
/// moves the window and leaves `insets` clear for the window controls.
fn render_header_bar(
    s: &AppState,
    height: f32,
    insets: rune::ChromeInsets,
    tab_rects: &[[f32; 2]],
    palette: &Palette,
    kit: &Kit,
) -> El {
    let mut tabs_row = row().gap(TAB_BAR_GAP).center_y();
    let drag_active = s.tab_drag.as_ref().is_some_and(|td| td.active);

    for (idx, tab) in s.tabs.iter().enumerate() {
        let tab_id = tab.id;
        let active = idx == s.active_tab;
        let dragging_this = s
            .tab_drag
            .as_ref()
            .is_some_and(|td| td.active && td.from == idx);
        let shift_x = s.tab_drag.as_ref().map_or(0.0, |td| td.shift(idx));
        let title = tab
            .title(&s.books)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let tab_bg = if active || dragging_this {
            palette.elevated_color()
        } else {
            palette.header_color()
        };
        let tab_fg = if active || dragging_this {
            palette.fg()
        } else {
            palette.muted_color()
        };
        let rects_snapshot = tab_rects.to_vec();

        let mut item = row()
            .key(format!("tab-{tab_id}"))
            .h((30.0 * s.ui_scale()).round())
            .pl(12.0)
            .pr(6.0)
            .gap(6.0)
            .center_y()
            .radius(7.0)
            .fill(tab_bg)
            .border(
                if active || dragging_this { 1.0 } else { 0.0 },
                palette.border_color(),
            )
            .motion(Spring::new(0.22, 0.0))
            .offset(shift_x, 0.0)
            .on_press(move |s: &mut AppState| s.switch_tab_by_id(tab_id))
            .on_drag(move |s: &mut AppState, drag, tx: &mut Tx| match drag.phase {
                Phase::Down => {
                    if !s.begin_tab_drag(idx, rects_snapshot.clone(), drag.w) {
                        tx.live_only();
                    }
                }
                Phase::Move => {
                    if s.update_tab_drag(drag.dx) {
                        tx.animated();
                    } else {
                        tx.live_only();
                    }
                }
                Phase::Up => {
                    if s.finish_tab_drag(drag.cancelled()) {
                        tx.animated();
                    } else {
                        tx.live_only();
                    }
                }
            });
        if dragging_this {
            item = kit.elevate(
                item.raise()
                    .offset_motion(Anim::INSTANT)
                    .cursor(Cursor::Grabbing),
                &kit.elevation.floating,
            );
        } else if !active && !drag_active {
            item = item.hover_fill(palette.hover_color());
        }
        let item = item
            .child(
                text(title)
                    .font(ui_text(s, 13.0, if active { 600.0 } else { 400.0 }))
                    .color(tab_fg)
                    .max_w(190.0)
                    .truncate(),
            )
            .child(
                IconButton::new(&icons::CLOSE)
                    .variant(IconButtonVariant::GhostMuted)
                    .control_size(ControlSize::Mini)
                    .help("Close tab (Ctrl+W)")
                    .on_press(move |s: &mut AppState| s.close_tab_by_id(tab_id))
                    .build(kit)
                    .key(format!("tab-close-{tab_id}")),
            );
        tabs_row = tabs_row.child(item);
    }

    tabs_row = tabs_row.child(
        IconButton::new(&icons::PLUS)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .help("New tab (Ctrl+T)")
            .on_press(|s: &mut AppState| s.new_tab(TabKind::Blank))
            .build(kit)
            .key("new-tab-btn"),
    );

    let trailing = row()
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
            IconButton::new(&icons::MENU)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .help("Main menu")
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
        .key("tab-strip")
        .w_full()
        .h(height)
        .pl(10.0 + insets.leading)
        .pr(10.0 + insets.trailing)
        .center_y()
        .justify_between()
        .fill(palette.header_color())
        .window_drag()
        .child(tabs_row)
        .child(trailing)
}

fn render_workspace(s: &AppState, win_w: f32, palette: &Palette, kit: &Kit) -> El {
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
    let divider_w = 9.0;
    let avail = (win_w - divider_w).max(540.0);
    let ratio = s.split_ratio.clamp(0.25, 0.78);
    let left_w = (avail * ratio).clamp(260.0, (avail - 280.0).max(260.0));

    let left_pane = col()
        .key("split-left")
        .w(left_w)
        .min_w(260.0)
        .min_h(0.0)
        .h_full()
        .child(render_tab_content(s, tab, false, true, palette, kit));

    let divider = row()
        .key("split-divider")
        .w(divider_w)
        .h_full()
        .justify_center()
        .hover_group()
        .cursor(Cursor::ResizeEw)
        .help("Drag to resize panes")
        .on_drag(move |s: &mut AppState, drag, _: &mut Tx| match drag.phase {
            Phase::Down => s.drag_start_split = s.split_ratio,
            Phase::Move | Phase::Up => {
                let delta = drag.dx / avail;
                s.split_ratio = (s.drag_start_split + delta).clamp(0.25, 0.78);
            }
        })
        .child(
            el().w(1.0)
                .h_full()
                .fill(palette.border_color())
                .group_fill(palette.accent_color()),
        );

    let mut right_pane = col()
        .key("split-right")
        .grow(1.0)
        .min_w(280.0)
        .min_h(0.0)
        .h_full()
        .fill(palette.bg());
    if !has_own_bar(&guest.kind) {
        right_pane = right_pane
            .child(render_guest_header(s, guest, palette, kit))
            .child(h_rule(palette));
    }
    let right_pane = right_pane.child(render_tab_content(s, guest, true, true, palette, kit));

    row()
        .key("workspace-split")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(left_pane)
        .child(divider)
        .child(right_pane)
}

/// Side-pane views that draw their own top bar; they carry the pane actions in it
/// so their bar lines up with the left pane's instead of sitting under a title row.
fn has_own_bar(kind: &TabKind) -> bool {
    match kind {
        TabKind::Passage { .. } | TabKind::Library { .. } | TabKind::Structure { .. } => true,
        // Henry and the Treasury get a navigation bar once they stop following.
        TabKind::Mhc { follow, .. } | TabKind::Tsk { follow, .. } => !follow,
        _ => false,
    }
}

/// Side-pane actions: Follow (for verse-tracking views), Move to tab, and Close.
/// `compact` uses an icon for Move to tab, to fit inside a view's own bar.
pub fn guest_actions(guest: &Tab, compact: bool, kit: &Kit) -> El {
    let show_follow = matches!(
        guest.kind,
        TabKind::Mhc { .. } | TabKind::Tsk { .. } | TabKind::WordStudy { .. }
    );
    let following = guest.kind.follows_verse();

    let mut actions = row().gap(4.0).center_y();
    if show_follow {
        actions = actions.child(
            toggle_button("Follow", following, kit)
                .help("Sync this pane with the current verse")
                .on_press(|s: &mut AppState| s.toggle_follow(true))
                .build(kit)
                .key("guest-follow-btn"),
        );
    }
    let move_tab = if compact {
        IconButton::new(&icons::MOVE_TAB)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .help("Move to tab")
            .on_press(|s: &mut AppState| s.move_guest_to_tab())
            .build(kit)
    } else {
        Button::new("Move to tab")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut AppState| s.move_guest_to_tab())
            .build(kit)
    };
    actions
        .child(move_tab.key("guest-move-tab"))
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Mini)
                .help("Close side pane")
                .on_press(|s: &mut AppState| s.close_guest())
                .build(kit)
                .key("guest-close"),
        )
}

fn render_guest_header(s: &AppState, guest: &Tab, palette: &Palette, kit: &Kit) -> El {
    let title = guest.title(&s.books);
    let actions = guest_actions(guest, false, kit);

    row()
        .key("guest-header")
        .w_full()
        .h(pane_bar_h(s))
        .px(12.0)
        .gap(8.0)
        .center_y()
        .justify_between()
        .fill(palette.header_color())
        .child(
            text(title)
                .min_w(0.0)
                .font(ui_text(s, 13.0, 600.0))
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
        TabKind::Structure { at } => {
            structure::render_structure(s, tab, *at, is_guest, palette, kit)
        }
        TabKind::Library { .. } => library::render_library(s, tab, is_guest, palette, kit),
        TabKind::Bookmarks => marks::render_bookmarks(s, tab, is_guest, palette, kit),
        TabKind::Notes => marks::render_notes(s, tab, is_guest, palette, kit),
        TabKind::Blank => launcher::render_blank_launcher(s, palette, kit),
    }
}

fn render_update_banner(s: &AppState, palette: &Palette, kit: &Kit) -> El {
    let mut actions = row().gap(6.0).center_y();
    let label: String = match &s.update_status {
        UpdateStatus::Idle => return el(),
        UpdateStatus::Checking => "Checking for updates…".to_string(),
        UpdateStatus::Available(rel) => {
            let rel_clone = rel.clone();
            actions = actions
                .child(
                    Button::new(if updater::PACKAGED {
                        "Download Update"
                    } else {
                        "Update & Restart"
                    })
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| s.start_install_update(rel_clone.clone()))
                        .build(kit)
                        .key("update-install-btn"),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .help("Dismiss")
                        .on_press(|s: &mut AppState| s.dismiss_update_banner())
                        .build(kit)
                        .key("update-dismiss-btn"),
                );
            if rel.has_db_update() {
                format!("Update available: v{} (includes library update)", rel.version)
            } else {
                format!("Update available: v{}", rel.version)
            }
        }
        UpdateStatus::Downloading { version, stage } => {
            format!("Updating to v{version} — {stage}")
        }
        UpdateStatus::ReadyToRestart { version } => {
            actions = actions
                .child(
                    Button::new("Restart Now")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| {
                            s.persist_config();
                            if let Err(err) = updater::restart_self() {
                                s.update_status = UpdateStatus::Error {
                                    message: err,
                                    retry_install: None,
                                };
                            }
                        })
                        .build(kit)
                        .key("update-restart-btn"),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .help("Dismiss")
                        .on_press(|s: &mut AppState| s.dismiss_update_banner())
                        .build(kit)
                        .key("update-dismiss-btn"),
                );
            format!("v{version} installed. Restart to finish updating.")
        }
        UpdateStatus::Error {
            message,
            retry_install,
        } => {
            let retry_rel = retry_install.clone();
            actions = actions
                .child(
                    Button::new("Retry")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| {
                            if let Some(rel) = retry_rel.clone() {
                                s.start_install_update(rel);
                            } else {
                                s.check_for_updates();
                            }
                        })
                        .build(kit)
                        .key("update-retry-btn"),
                )
                .child(
                    IconButton::new(&icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Mini)
                        .help("Dismiss")
                        .on_press(|s: &mut AppState| s.dismiss_update_banner())
                        .build(kit)
                        .key("update-dismiss-btn"),
                );
            format!("Update failed: {message}")
        }
    };

    row()
        .key("update-banner")
        .w_full()
        .h((38.0 * s.ui_scale()).round())
        .px(14.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .fill(palette.elevated_color())
        .child(
            text(label)
                .min_w(0.0)
                .font(ui_text(s, 12.5, 500.0))
                .color(palette.fg())
                .truncate(),
        )
        .child(actions)
}

fn render_toast(s: &AppState, msg: &str, palette: &Palette, kit: &Kit) -> El {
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
                .font(ui_text(s, 12.5, 500.0))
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
