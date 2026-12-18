//! Structured in-app documentation and feature guide (About & Guide dialog).
//!
//! One static table drives the dialog's sidebar and reading pane. Keep it in
//! step with the app's features and `shortcuts.rs`.

pub const APP_NAME: &str = "Baruch";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_TAGLINE: &str =
    "An offline King James Bible study app with commentary, lexicons, cross-references, word study, and notes.";

#[cfg(target_os = "macos")]
const PRIMARY: &str = "⌘";
#[cfg(not(target_os = "macos"))]
const PRIMARY: &str = "Ctrl";

pub enum DocBlock {
    Paragraph(&'static str),
    Feature {
        title: &'static str,
        body: &'static str,
    },
    Tip(&'static str),
    Catalog(&'static [(&'static str, &'static str)]),
}

pub struct DocSection {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub blocks: &'static [DocBlock],
}

pub fn primary_key() -> &'static str {
    PRIMARY
}

pub const SECTIONS: &[DocSection] = &[
    DocSection {
        id: "overview",
        title: "Overview & Library",
        subtitle: "Everything runs locally—fast, quiet, and completely offline.",
        blocks: &[
            DocBlock::Paragraph(
                "Baruch pairs the 1769 King James Version with a complete public-domain reference library. Every lookup, cross-reference, commentary entry, word study, and search runs locally against a bundled SQLite database.",
            ),
            DocBlock::Catalog(&[
                (
                    "King James Version (1769)",
                    "Full text with italics for supplied words, Strong’s Hebrew and Greek tagging, and translator margin notes.",
                ),
                (
                    "Matthew Henry’s Commentary",
                    "Whole-Bible commentary linked to every chapter and verse.",
                ),
                (
                    "Treasury of Scripture Knowledge",
                    "Phrase-level cross-references anchored directly in the text.",
                ),
                (
                    "Strong’s, BDB & Thayer Lexicons",
                    "Strong’s Hebrew and Greek definitions paired with Brown-Driver-Briggs (1906) and Thayer (1889).",
                ),
                (
                    "Dictionaries & Topical Works",
                    "Webster’s 1828, Easton, Smith, Hitchcock’s Names, American Tract Society, Nave, Torrey, Spurgeon, Daily Light, Josephus, and more.",
                ),
            ]),
            DocBlock::Tip(
                "Use the sidebar on the left—or Next below—to walk through each tool.",
            ),
        ],
    },
    DocSection {
        id: "reading",
        title: "Reading & Layout",
        subtitle: "Move through Scripture quickly and tailor the page to your study.",
        blocks: &[
            DocBlock::Feature {
                title: "Book & chapter pickers",
                body: "Click the book or chapter in the toolbar to jump anywhere. Type in the book popup to filter by name or abbreviation, then press Enter.",
            },
            DocBlock::Feature {
                title: "Go to a reference",
                body: "Press Ctrl+L (⌘L on macOS) and type a reference like John 3:16, Ps 23, or 1 Cor 13:4. Press Enter to jump here, or Shift+Enter to open it beside the current passage.",
            },
            DocBlock::Feature {
                title: "Chapters & history",
                body: "Step between chapters with the toolbar arrows or Alt+← / Alt+→. Walk your history with Alt+Shift+← / Alt+Shift+→ or mouse back/forward buttons.",
            },
            DocBlock::Feature {
                title: "Continuous scrolling",
                body: "Turn on Continuous Scrolling in the main menu to read a whole book without page breaks. The toolbar, tab title, and synced study panes update as you scroll.",
            },
            DocBlock::Feature {
                title: "Paragraphs, text size & column width",
                body: "Switch between flowing paragraphs and verse-by-verse layout from the main menu. Scale text with Ctrl+− / Ctrl++, and drag either edge of the text column to set your line width.",
            },
            DocBlock::Feature {
                title: "Supplied words & translator notes",
                body: "Words supplied by the KJV translators appear in italics. A dagger (†) marks a translator margin note—click it to read the note in place.",
            },
        ],
    },
    DocSection {
        id: "tabs-splits",
        title: "Tabs & Split View",
        subtitle: "Keep multiple passages open and study side by side.",
        blocks: &[
            DocBlock::Feature {
                title: "Tabs & New Tab launcher",
                body: "Click + or press Ctrl+T (⌘T) to open a new tab. Pick a passage, study tool, or reference work from the launcher. Close a tab with × or Ctrl+W.",
            },
            DocBlock::Feature {
                title: "Side-by-side study pane",
                body: "Search, Matthew Henry, Treasury, Word Study, Library articles, and Verse Notes open beside your passage. Drag the center divider to resize.",
            },
            DocBlock::Feature {
                title: "Keep a pane with Move to tab",
                body: "Opening another study tool replaces the current side pane. Click Move to tab in the pane header first to keep it—preserving Search queries, results, and scroll position.",
            },
            DocBlock::Feature {
                title: "Follow along automatically",
                body: "In a split Matthew Henry, Treasury, or Word Study pane, toggle Follow to keep it synced as you move through chapters.",
            },
        ],
    },
    DocSection {
        id: "word-lookup",
        title: "Word Lookup & Lexicons",
        subtitle: "Check Hebrew and Greek roots, definitions, and dictionaries without leaving the verse.",
        blocks: &[
            DocBlock::Feature {
                title: "Click any word",
                body: "Click any KJV word to open a movable, resizable Word Lookup popover. Strong’s appears automatically when the word carries a Strong’s number.",
            },
            DocBlock::Feature {
                title: "Switch between sources",
                body: "The sidebar lists Strong’s, BDB (Hebrew) or Thayer (Greek), and matching dictionary articles. Right-click any source to open it beside your passage or in a new tab.",
            },
            DocBlock::Feature {
                title: "All occurrences & related codes",
                body: "Click See all in a Strong’s card to search every verse tagged with that number. Click a See also chip to open the related Strong’s entry beside your passage.",
            },
            DocBlock::Feature {
                title: "Live Scripture citations",
                body: "Verse references in lexicons and dictionaries are clickable links—including Thayer’s roman-numeral chapters (e.g., Mt. ii. 4). Click to jump, or right-click to open beside or in a new tab.",
            },
        ],
    },
    DocSection {
        id: "commentary-tsk",
        title: "Cross-References & Commentary",
        subtitle: "Trace Treasury links phrase by phrase and read Matthew Henry beside the text.",
        blocks: &[
            DocBlock::Feature {
                title: "Treasury of Scripture Knowledge (TSK)",
                body: "Superscript letters mark phrase-level cross-references. Click one to browse linked verses on the left and preview the selected verse on the right, with Go to verse and Open beside buttons.",
            },
            DocBlock::Feature {
                title: "Full-chapter Treasury & Matthew Henry",
                body: "Right-click any verse to open Matthew Henry’s Commentary or the Treasury beside the chapter, or launch either from the main menu.",
            },
            DocBlock::Feature {
                title: "Synced or independent browsing",
                body: "With Follow on, the side pane tracks your chapter. Turn Follow off—or click Move to tab—to browse Matthew Henry or the Treasury on its own.",
            },
        ],
    },
    DocSection {
        id: "search",
        title: "Search",
        subtitle: "Search Scripture, commentary, dictionaries, topics, notes, or the whole library.",
        blocks: &[
            DocBlock::Feature {
                title: "Scope & book filtering",
                body: "Open Search with Ctrl+F (⌘F) or the toolbar icon. Pick a scope (KJV, Commentary, Dictionaries, Topics, Notes, or All). KJV results include book chips with hit counts to narrow results fast.",
            },
            DocBlock::Feature {
                title: "Match modes & case",
                body: "Contains is the default (so ear finds ear, earth, hear, and heart). Switch to All words, Any word, or Exact word, and toggle Match case when needed.",
            },
            DocBlock::Feature {
                title: "Targeted queries",
                body: "Enter a Strong’s code (H430, G26) for every tagged verse, a reference (John 3:16) to jump straight there, book/query (John/light) to limit to one book, or NEAR/N (Holy NEAR/3 One) for proximity.",
            },
            DocBlock::Tip(
                "Press Esc to close a split Search pane and return to your passage.",
            ),
        ],
    },
    DocSection {
        id: "word-study",
        title: "Word Study",
        subtitle: "Analyze word frequency, distinctiveness, and Strong’s renderings across any passage.",
        blocks: &[
            DocBlock::Feature {
                title: "Chapter or custom range",
                body: "Open Word Study from the main menu, a new tab, or a verse’s right-click menu. Sync with the active chapter using Follow, or pick any From and To range (such as John 13–17).",
            },
            DocBlock::Feature {
                title: "Group & sort",
                body: "Count by Word, Word family (love, loveth, loved), or Strong’s number. Sort by count, rate per 1,000 words, or distinctiveness against the book or whole Bible. Toggle common words, supplied italics, and Psalm titles.",
            },
            DocBlock::Feature {
                title: "Interactive breakdown",
                body: "Click a row to highlight that word in the passage, view its chapter-by-chapter bar chart (click any bar to jump there), inspect Strong’s codes or English renderings, and open Find in Search.",
            },
        ],
    },
    DocSection {
        id: "structure",
        title: "Passage Structure",
        subtitle: "Lay out a chapter one clause per line to trace how its argument or poetry fits together.",
        blocks: &[
            DocBlock::Feature {
                title: "A draft to start from",
                body: "Right-click a verse and choose Passage Structure, or open it from the main menu or a new tab. Baruch drafts the chapter from KJV punctuation and connecting words: Phrases breaks prose at clauses; Poetry (the default in Job, Psalms, Proverbs, Song of Solomon, and Lamentations) breaks each verse at its colon to show parallel lines.",
            },
            DocBlock::Feature {
                title: "Make it yours",
                body: "Click a word to place the cursor, then click it again or press Enter to start a new line there. Tab and Shift+Tab indent a line under the one it modifies, Backspace joins it to the line above, and the arrow keys move between lines and words.",
            },
            DocBlock::Feature {
                title: "Label relationships",
                body: "Press 1–9 or use the Relation buttons to mark how a line relates to the one above it: Reason, Purpose, Result, Condition, Contrast, Time, Comparison, Means, or Series. Press a line’s label again (or 0) to clear it.",
            },
            DocBlock::Feature {
                title: "Connecting words",
                body: "With Connectives on, words that open clauses—for, because, therefore, but, that, if, when, as—are emphasized so the logic stands out. Mid-clause uses, like “for his name’s sake,” are left alone.",
            },
            DocBlock::Feature {
                title: "Saved and exportable",
                body: "Edits save automatically per chapter in your local user data. Ctrl+Z undoes and Re-draft starts over. Export saves the layout as an indented Markdown outline.",
            },
        ],
    },
    DocSection {
        id: "marks",
        title: "Bookmarks, Notes & Highlights",
        subtitle: "Keep personal study marks locally and export them to Markdown anytime.",
        blocks: &[
            DocBlock::Feature {
                title: "Right-click any verse",
                body: "Right-click a verse to copy with citation, bookmark, add or edit a note, highlight, or open Commentary, Treasury, Word Study, and Passage Structure.",
            },
            DocBlock::Feature {
                title: "Verse or selection highlights",
                body: "Pick from four highlight colors (gold, green, blue, rose). Highlight a whole verse, or select specific words first and right-click to highlight just your selection.",
            },
            DocBlock::Feature {
                title: "Visual markers & shortcuts",
                body: "Bookmarked verse numbers are underlined; verses with notes get a subtle background wash. Press Ctrl+D (⌘D) to bookmark, Ctrl+Shift+N for a note, and Ctrl+C to copy the current verse with its citation.",
            },
            DocBlock::Feature {
                title: "Browse & export as Markdown",
                body: "Open Bookmarks or Notes from the main menu to review everything you’ve saved, or choose Export to save your bookmarks, notes, and highlights as a Markdown file.",
            },
        ],
    },
    DocSection {
        id: "library-themes",
        title: "Library, Themes & Data",
        subtitle: "Browse reference works directly, adjust appearance, and see where your data lives.",
        blocks: &[
            DocBlock::Feature {
                title: "Reference Library",
                body: "Open Library in the main menu to browse any lexicon, dictionary, or topical work, filter headwords, and read articles beside Scripture.",
            },
            DocBlock::Feature {
                title: "Automatic & manual themes",
                body: "Baruch follows your OS light or dark theme automatically and supports Omarchy palettes (or a custom colors.toml via BARUCH_THEME). Switch Light/Dark manually anytime from the main menu.",
            },
            DocBlock::Feature {
                title: "Local storage",
                body: "Bookmarks, notes, and highlights are stored separately from the shipped Bible database in your local user data directory. Preferences (position, text size, column width, layout) save automatically.",
            },
            DocBlock::Feature {
                title: "Anonymous usage stats",
                body: "If you agree on first launch, Baruch sends anonymous stats: the app version, your operating system, display settings, and which features get used. It never sends what you read, search for, or write, and nothing identifies you. Turn it off anytime with Share Anonymous Usage Stats in the main menu.",
            },
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn sections_are_populated_with_unique_ids() {
        assert!(!SECTIONS.is_empty());
        let mut ids = HashSet::new();
        for section in SECTIONS {
            assert!(!section.id.is_empty());
            assert!(ids.insert(section.id), "duplicate doc section id: {}", section.id);
            assert!(!section.title.is_empty());
            assert!(!section.subtitle.is_empty());
            assert!(!section.blocks.is_empty());
            for block in section.blocks {
                match block {
                    DocBlock::Paragraph(p) | DocBlock::Tip(p) => assert!(!p.is_empty()),
                    DocBlock::Feature { title, body } => {
                        assert!(!title.is_empty());
                        assert!(!body.is_empty());
                    }
                    DocBlock::Catalog(items) => {
                        assert!(!items.is_empty());
                        for (name, desc) in *items {
                            assert!(!name.is_empty());
                            assert!(!desc.is_empty());
                        }
                    }
                }
            }
        }
    }
}
