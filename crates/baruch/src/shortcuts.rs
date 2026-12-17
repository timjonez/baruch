//! Keyboard Shortcuts catalog (Ctrl/Cmd+? or the menu).
//!
//! One table drives the dialog. Keep it in step with the key handlers in
//! `main.rs` and the Shortcuts table in the README.

#[cfg(target_os = "macos")]
const PRIMARY: &str = "⌘";
#[cfg(not(target_os = "macos"))]
const PRIMARY: &str = "Ctrl";

/// Label for the primary modifier plus `key`: "⌘L" on macOS, "Ctrl+L" elsewhere.
pub fn primary_chord(key: &str) -> String {
    if PRIMARY == "Ctrl" {
        format!("Ctrl+{key}")
    } else {
        format!("{PRIMARY}{key}")
    }
}

pub struct Shortcut {
    /// Keys pressed together, in order, as shown on their keycaps.
    pub keys: &'static [&'static str],
    pub what: &'static str,
}

pub struct Section {
    pub title: &'static str,
    pub shortcuts: &'static [Shortcut],
}

pub const SECTIONS: &[Section] = &[
    Section {
        title: "Getting around",
        shortcuts: &[
            Shortcut {
                keys: &[PRIMARY, "L"],
                what: "Go to a reference",
            },
            Shortcut {
                keys: &["Shift", "Enter"],
                what: "Open reference beside (in Go to)",
            },
            Shortcut {
                keys: &["Alt", "←"],
                what: "Previous chapter",
            },
            Shortcut {
                keys: &["Alt", "→"],
                what: "Next chapter",
            },
            Shortcut {
                keys: &["Alt", "Shift", "←"],
                what: "Back in history",
            },
            Shortcut {
                keys: &["Alt", "Shift", "→"],
                what: "Forward in history",
            },
            Shortcut {
                keys: &[PRIMARY, "T"],
                what: "New tab",
            },
            Shortcut {
                keys: &[PRIMARY, "W"],
                what: "Close tab",
            },
        ],
    },
    Section {
        title: "Search",
        shortcuts: &[
            Shortcut {
                keys: &[PRIMARY, "F"],
                what: "Search",
            },
            Shortcut {
                keys: &["↑", "↓"],
                what: "Preview a hit",
            },
            Shortcut {
                keys: &["Enter"],
                what: "Open hit beside results",
            },
            Shortcut {
                keys: &["Esc"],
                what: "Close Search or active popover",
            },
        ],
    },
    Section {
        title: "Reading and marks",
        shortcuts: &[
            Shortcut {
                keys: &[PRIMARY, "+"],
                what: "Larger text",
            },
            Shortcut {
                keys: &[PRIMARY, "−"],
                what: "Smaller text",
            },
            Shortcut {
                keys: &[PRIMARY, "C"],
                what: "Copy selection or verse with citation",
            },
            Shortcut {
                keys: &[PRIMARY, "D"],
                what: "Bookmark verse",
            },
            Shortcut {
                keys: &[PRIMARY, "Shift", "N"],
                what: "Add or edit note",
            },
        ],
    },
    Section {
        title: "Passage Structure",
        shortcuts: &[
            Shortcut {
                keys: &["Enter"],
                what: "Break the line at the cursor",
            },
            Shortcut {
                keys: &["Backspace"],
                what: "Join the line to the one above",
            },
            Shortcut {
                keys: &["Tab"],
                what: "Indent (Shift+Tab outdents)",
            },
            Shortcut {
                keys: &["1–9"],
                what: "Label the line's relation",
            },
            Shortcut {
                keys: &["↑", "↓", "←", "→"],
                what: "Move between lines and words",
            },
            Shortcut {
                keys: &[PRIMARY, "Z"],
                what: "Undo",
            },
        ],
    },
    Section {
        title: "Mouse",
        shortcuts: &[
            Shortcut {
                keys: &["Click a word"],
                what: "Strong’s, lexicons, and dictionaries",
            },
            Shortcut {
                keys: &["Click a letter"],
                what: "Treasury cross-references for phrase",
            },
            Shortcut {
                keys: &["Right-click a verse"],
                what: "Copy, bookmark, highlight, note, study",
            },
        ],
    },
    Section {
        title: "Help",
        shortcuts: &[Shortcut {
            keys: &[PRIMARY, "?"],
            what: "Keyboard shortcuts",
        }],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_are_non_empty_and_have_keycaps() {
        assert!(!SECTIONS.is_empty());
        for section in SECTIONS {
            assert!(!section.title.is_empty());
            assert!(!section.shortcuts.is_empty());
            for sc in section.shortcuts {
                assert!(!sc.keys.is_empty());
                assert!(!sc.what.is_empty());
            }
        }
    }
}

#[cfg(test)]
mod chord_tests {
    use super::*;

    #[test]
    fn primary_chord_uses_platform_modifier() {
        let chord = primary_chord("L");
        assert!(chord.ends_with('L'));
        assert!(chord.starts_with(PRIMARY));
    }
}
