<p align="center">
  <img src="assets/icons/baruch-256.png" alt="Baruch icon" width="128" height="128" />
</p>

# Baruch

A native, cross-platform reader for the King James Bible, with a local library of public-domain commentary, lexicons, dictionaries, and topical works.

It is built in Rust with [Rune](https://github.com/anomalyco/rune) (OpenCode’s GPU-rendered native UI framework) for macOS, Windows, and Linux. The whole library lives in a shipped SQLite file, so reading and study stay offline after the first unpack.

## What it has

The database includes:

- **King James Version** (1769), with italics for supplied words and translator notes on the verse
- **Matthew Henry’s Commentary**, keyed to KJV verses
- **Treasury of Scripture Knowledge** cross-references, keyed to phrases in the verse
- **Strong’s** Hebrew and Greek numbers on KJV words
- **Brown-Driver-Briggs** (1906) Hebrew lexicon and **Thayer** (1889) Greek lexicon, both keyed to Strong’s codes
- **Webster’s 1828** English dictionary
- Bible dictionaries: **Easton**, **Smith**, **Hitchcock’s Names**, **American Tract Society**
- Topical works: **Nave**, **Torrey**, **Spurgeon**, **Daily Light**, **Josephus**, and the rest of that set

Licenses for the dumps (Open Scriptures BDB is CC BY 4.0) are in [`data/README.md`](data/README.md). The bundled Literata typeface is under the SIL Open Font License 1.1 ([`crates/bible-app/fonts/Literata-OFL.txt`](crates/bible-app/fonts/Literata-OFL.txt)).

## What it can do

**Read a chapter.** Book and chapter menus jump anywhere; type in the book popup to filter. Consecutive verses flow as prose by default, or one verse per block from the menu. Turn on **Continuous Scrolling** in the menu to read a whole book as one scroll, up into earlier chapters and down to its last; the book and chapter menus follow along as you scroll. Drag either edge of the text to set the column width. Commentary, the Treasury, a library article, and a note use that same width. Each chapter opens with a book-style heading, and text is set in Literata, a book serif bundled with the app so it looks the same on every machine; Henry, the Treasury, and library articles share its face and size, which Text Size in the menu (or Ctrl+−/Ctrl++) changes. Font size, column width, last position, paragraph mode, and continuous scrolling are remembered.

**Open several passages at once.** Chapters and study views live in tabs. A new tab is a chooser, and the passage or study view you pick fills that same tab. A window has one side-by-side split: the chapter stays on the left, with one study view on the right. Opening another study view replaces the current side pane. Use **Move to tab** in the pane's header first if you want to keep it, including Search's query and results. Drag a tab out, or use Open in a window, for a second reader window.

**Look a word up in place.** Click any KJV word for its dictionary and topic articles. A word that carries a Strong’s number also shows Strong’s, then BDB or Thayer when that code is in the library. Sources sit on the left of the popover; the open article is on the right. See all opens Search for every KJV verse tagged with that number, so a hit can be opened beside the list or in a new tab. Scripture references in those articles are links and jump in the current passage.

**Follow cross-references and commentary.** A TSK superscript on a phrase opens its destinations: references on the left, the selected verse on the right. Right-click a verse and choose Matthew Henry when commentary starts there; Henry then opens on the right of the chapter, replacing the current side pane. Pin a split Henry or Treasury pane to follow the chapter; a standalone commentary tab walks Henry or the Treasury on its own. Bible references in Matthew Henry, the Treasury, and library articles are links, including Thayer’s roman-numeral chapters (`Mt. ii. 4`); click one to open that verse beside the study tab, or right-click for a new tab or window. Translator notes appear as a dagger on the matched phrase.

**Search the library.** Searches start across the whole Bible; choose a book chip to narrow the results, or **All** to show them again. Matching ignores case by default; turn on **Match case** to distinguish uppercase and lowercase in text and Strong’s codes. Book names in references remain case-insensitive. Contains match is the default, so `ear` finds *ear*, *earth*, *hear*, and *heart*. The same menu offers all words, any word, and exact word. `Holy NEAR/3 One` finds words within three intervening words and respects Match case. Scope covers the KJV, commentary, dictionaries, topics, notes, or the whole library. `H430` lists verses for that Strong’s number; `John 3:16` offers Go to; `John/light` limits the search to that book.

**Study the English words.** Right-click a verse and choose **Word Study**, or pick it from the menu or a new tab. It counts every English word in a passage: the chapter beside it (following as you turn pages), the verses you selected, or any range picked with the From and To book, chapter, and verse menus, such as John 13–17 or Genesis 1:1–2:3. Count by **Word**, **Word family** (love, loveth, loved), or **Strong’s number**. The table sorts by count, rate per 1,000 words, and how distinctive the word is against the rest of the book or the Bible. LORD stays separate from Lord. Common words, supplied (italic) words, and Psalm titles each have a switch. Select a word to mark it in the chapter, see a bar for each chapter of the book, and list the Strong’s numbers behind it (or, for a number, its English renderings). Click a bar to read that chapter; **Find in Search** lists every verse.

**Keep local marks.** Right-click a verse to bookmark it or add a note. Select words and highlight them. A bookmark underlines the verse number; a note washes it. Bookmarks, notes, and highlights are verse-anchored, stored separately from the library, and exportable as Markdown.

**Follow the desktop theme.** Automatically follows the OS light/dark appearance on macOS, Windows, and Linux, with a manual Light/Dark switch in the menu. On Omarchy (or when `BARUCH_THEME` points to an Omarchy-style `colors.toml`), it loads that palette instead.

**Find your way around.** Words show a pointer and underline on hover.
The menu's Keyboard Shortcuts dialog (Ctrl+?) lists reading and study controls.
Side-by-side study panes have headings; Henry and the Treasury label their
follow control and hide duplicate navigation while following.
The Library bar includes a dictionary picker and an introductory empty page.

## Install on Windows

Download `baruch-windows-x86_64-setup.exe` from the latest [GitHub Release](https://github.com/timjonez/bible-app/releases/latest) and run it. It installs for the current user (no admin prompt), adds a Start Menu shortcut and an uninstaller, and bundles the library database. The installer is not code-signed yet, so SmartScreen may ask you to choose **More info → Run anyway**.

## Install on Pop!_OS, Ubuntu, or Debian

Download `baruch_<version>_amd64.deb` from the [latest release](https://github.com/timjonez/bible-app/releases/latest), then:

```bash
sudo apt install ./baruch_*_amd64.deb
```

Baruch then appears in the app launcher. The package installs the library archive to `/usr/share/baruch/`, which is unpacked to `~/.local/share/baruch/` on first launch. When a new version is out, **Download Update** opens the release page; install the new `.deb` the same way. Remove the app with `sudo apt remove baruch`.

To build the package yourself (on Ubuntu 22.04 or Pop!_OS 22.04 if it must run on both 22.04 and 24.04):

```bash
sudo apt install build-essential pkg-config dpkg-dev libxkbcommon-dev libwayland-dev
packaging/debian/build-deb.sh   # writes target/debian/baruch_<version>_<arch>.deb
```

## Run from source

```bash
cargo run -p baruch
```

No GTK 4 or libadwaita libraries are required. Rune renders natively with Metal on macOS, DirectX 12 on Windows, and Vulkan/CPU on Linux. On Linux hosts that open windows, ensure runtime `libxkbcommon` and `libwayland-client` (or X11) are installed.

On first launch the app unpacks `data/baruch.sqlite.gz` to your platform’s application data directory (`~/.local/share/baruch/baruch.sqlite` on Linux, `~/Library/Application Support/baruch/baruch.sqlite` on macOS, `%APPDATA%\baruch\baruch.sqlite` on Windows). Point `BARUCH_DB` at an unpacked copy to skip that.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+L | Go to a reference (`John 3:16`); Shift+Enter opens it beside |
| Ctrl+F | Search |
| Ctrl+T | New tab |
| Alt+Left / Alt+Right | Previous / next chapter (or dictionary entry) |
| Alt+Shift+Left / Alt+Shift+Right | History back / forward |
| Ctrl+- / Ctrl++ | Smaller / larger text |
| Ctrl+C | Copy the selection, or the current verse, with citation |
| Ctrl+D | Bookmark |
| Ctrl+Shift+N | Add/Edit note |
| Ctrl+? | Keyboard shortcuts |

Mouse back/forward buttons also walk history. In Search, arrow keys preview a hit, Enter opens it beside Search and keeps the list, Esc returns to the previous passage.

## Updates

`bible-app` checks GitHub Releases in the background on launch and shows a non-intrusive banner when a newer version is available. You can also check manually from the main menu (**Check for Updates**).

- **Binary & checksum verification:** Updates download the platform binary archive (`baruch-<os>-<arch>.gz`), verify its SHA-256 against `SHA256SUMS.txt`, atomically replace the executable, and restart the app.
- **Optional library database updates:** If a release includes a newer `baruch.sqlite.gz`, it is downloaded, verified, and staged to swap in cleanly on restart. Releases where the library has not changed only download the binary.
- **Publishing a release:** Bump `version` in `Cargo.toml`, commit, and push a version tag (e.g. `git tag v0.2.0 && git push origin v0.2.0`). The GitHub Actions workflow in `.github/workflows/release.yml` builds Linux, macOS, and Windows binaries plus a Windows installer (`packaging/windows/baruch.iss`, built with Inno Setup), attaches `baruch.sqlite.gz` when changed, generates `SHA256SUMS.txt`, and publishes the GitHub Release.
- Set `BARUCH_NO_AUTO_UPDATE=1` to disable background update checks on launch.

## Files

| Path | Contents |
| --- | --- |
| `~/.local/share/baruch/baruch.sqlite` | Unpacked library |
| `~/.local/share/baruch/user.sqlite` | Bookmarks, notes, highlights |
| `~/.config/baruch/state.toml` | Last position, font size, paragraphs, continuous scrolling |
| `BARUCH_THEME` | Optional path to an Omarchy-style `colors.toml` |
| `BARUCH_NO_AUTO_UPDATE` | Set to `1` to disable background update checks |
