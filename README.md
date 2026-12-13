<p align="center">
  <img src="assets/icons/baruch-256.png" alt="Baruch icon" width="128" height="128" />
</p>

# Baruch

An offline Bible study app for the King James Version—pairing Scripture with commentary, cross-references, Hebrew and Greek lexicons, word study, and personal notes.

Built in Rust with [Rune](https://github.com/anomalyco/rune) for macOS, Windows, and Linux. The entire reference library ships in a single SQLite database, so everything runs locally with no internet connection. (Update checks and opt-in [usage stats](#usage-stats) are the only network use.)

## Built-in library

- **King James Version (1769)** — italics for supplied words, Strong’s tagging, and translator margin notes
- **Matthew Henry’s Commentary** — whole-Bible commentary linked to verses and chapters
- **Treasury of Scripture Knowledge** — phrase-level cross-references anchored in the text
- **Strong’s, Brown-Driver-Briggs (1906), and Thayer (1889)** — Hebrew and Greek definitions and lexicons keyed to Strong’s numbers
- **Webster’s 1828** — historical English dictionary
- **Bible dictionaries** — Easton, Smith, Hitchcock’s Names, and the American Tract Society
- **Topical & devotional works** — Nave, Torrey, Spurgeon, Daily Light, Josephus, and more

Source licenses (Open Scriptures BDB is CC BY 4.0) are in [`data/README.md`](data/README.md). The bundled Literata typeface is licensed under the SIL Open Font License 1.1 ([`crates/baruch/fonts/Literata-OFL.txt`](crates/baruch/fonts/Literata-OFL.txt)).

## Study features

**Word lookup & original languages.** Click any KJV word to inspect Strong’s definitions, BDB (Hebrew) or Thayer (Greek) lexicons, and matching dictionary or topical entries in a movable popover. Click **See all** to find every verse tagged with that Strong’s number, or click any Scripture citation inside an article to jump straight to it.

**Cross-references & commentary.** Click a superscript letter in a verse to open its Treasury of Scripture Knowledge cross-references with an inline verse preview. Right-click any verse to open Matthew Henry’s Commentary or the full-chapter Treasury beside the text, and toggle **Follow** to keep them synced as you move through chapters. Scripture citations in commentary and library articles are live links—including Thayer’s roman-numeral chapters (`Mt. ii. 4`). Translator margin notes appear as a dagger (`†`) on the phrase.

**Word study.** Count words, rates per 1,000, and distinctiveness across a chapter, a verse selection, or any custom range (such as John 13–17 or Genesis 1:1–2:3). Group by **Word**, **Word family** (*love*, *loveth*, *loved*), or **Strong’s number**, with toggles for common words, supplied italics, and Psalm titles. Select a row to highlight it in the passage, view its chapter-by-chapter bar chart, and inspect its Strong’s codes or English renderings.

**Full-library search.** Search the KJV, commentary, dictionaries, topics, notes, or everything at once. Filter KJV hits with book chips, switch between *Contains*, *All words*, *Any word*, *Exact word*, and *Match case*, or run targeted queries: `H430` for a Strong’s number, `John 3:16` to jump directly, `John/light` to limit to one book, and `Holy NEAR/3 One` for proximity.

**Notes, bookmarks & highlights.** Right-click any verse to bookmark it, write a study note, or highlight the verse or selected words in four colors. Bookmarks underline the verse number; notes add a subtle wash. Personal marks live in a separate local database and export to Markdown.

**Split workspace & focused reading.** Keep multiple passages and study tools open in tabs, or pair a chapter with a side-by-side study pane. Use **Move to tab** to keep a pane—including search queries and results—before opening another. Switch between flowing paragraphs and verse-by-verse layout, enable **Continuous Scrolling** to read a whole book without page breaks, drag either edge of the text to set column width, and scale text with `Ctrl+-` / `Ctrl++`. Text is set in bundled Literata serif, with automatic OS light/dark themes and Omarchy (`BARUCH_THEME`) palette support.

## Install on Windows

Download `baruch-windows-x86_64-setup.exe` from the [latest release](https://github.com/timjonez/baruch/releases/latest) and run it. It installs per user (no admin prompt), adds a Start Menu shortcut and uninstaller, and bundles the library database. Because the installer is not code-signed yet, SmartScreen may prompt you to choose **More info → Run anyway**.

## Install on Pop!_OS, Ubuntu, or Debian

Download `baruch_<version>_amd64.deb` from the [latest release](https://github.com/timjonez/baruch/releases/latest), then install it:

```bash
sudo apt install ./baruch_*_amd64.deb
```

Baruch unpacks the library from `/usr/share/baruch/` to `~/.local/share/baruch/` on first launch. When a new version is available, **Download Update** opens the release page so you can install the updated `.deb` the same way. Uninstall with `sudo apt remove baruch`.

To build the `.deb` yourself (use Ubuntu 22.04 or Pop!_OS 22.04 if it needs to run on both 22.04 and 24.04):

```bash
sudo apt install build-essential pkg-config dpkg-dev libxkbcommon-dev libwayland-dev
packaging/debian/build-deb.sh   # writes target/debian/baruch_<version>_<arch>.deb
```

## Install on Arch Linux or Omarchy

Download `baruch-<version>-1-x86_64.pkg.tar.zst` from the [latest release](https://github.com/timjonez/baruch/releases/latest), then install it:

```bash
sudo pacman -U ./baruch-*.pkg.tar.zst
```

Baruch unpacks the library from `/usr/share/baruch/` to `~/.local/share/baruch/` on first launch and automatically picks up your active Omarchy theme (`$XDG_STATE_HOME/omarchy/current/theme/colors.toml`). When a new version is available, **Download Update** opens the release page so you can install the updated package the same way. Uninstall with `sudo pacman -R baruch`.

To build the Arch package yourself from this checkout (or use `packaging/arch/PKGBUILD` with `makepkg -si` for a tagged release):

```bash
packaging/arch/build-pkg.sh   # writes target/arch/baruch-<version>-1-<arch>.pkg.tar.zst
sudo pacman -U ./target/arch/baruch-*.pkg.tar.zst
```

## Install on macOS

There is no `.app` bundle or `.dmg` installer yet, so on macOS you can either run the Apple Silicon release binary or build from source:

1. Download `baruch-macos-aarch64.gz` from the [latest release](https://github.com/timjonez/baruch/releases/latest), along with `baruch.sqlite.gz` (from the same release, or from [`data/baruch.sqlite.gz`](data/baruch.sqlite.gz) if that release did not include a library update).
2. Decompress the binary, make it executable, and keep `baruch.sqlite.gz` in the same folder (or unpack it to `~/Library/Application Support/baruch/baruch.sqlite`):

```bash
gunzip baruch-macos-aarch64.gz
chmod +x baruch-macos-aarch64
mv baruch-macos-aarch64 baruch
```

Because the binary is not code-signed or notarized yet, macOS Gatekeeper may block it on first launch—allow it in **System Settings → Privacy & Security** or run `xattr -d com.apple.quarantine ./baruch`. On Intel Macs (`x86_64`), build [from source](#run-from-source) with `cargo run -p baruch` (or `cargo build --release -p baruch`).

## Run from source

```bash
cargo run -p baruch
```

No GTK 4 or libadwaita dependencies are needed—Rune renders natively with Metal on macOS, DirectX 12 on Windows, and Vulkan/CPU on Linux. On Linux, make sure `libxkbcommon` and `libwayland-client` (or X11) are installed.

On first launch, Baruch unpacks `data/baruch.sqlite.gz` to your platform’s application data directory (`~/.local/share/baruch/baruch.sqlite` on Linux, `~/Library/Application Support/baruch/baruch.sqlite` on macOS, `%APPDATA%\baruch\baruch.sqlite` on Windows). Set `BARUCH_DB` to an unpacked copy to skip unpacking.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+L | Go to a reference (`John 3:16`); Shift+Enter opens beside |
| Ctrl+F | Search |
| Ctrl+T | New tab |
| Ctrl+W | Close tab |
| Alt+Left / Alt+Right | Previous / next chapter (or dictionary entry) |
| Alt+Shift+Left / Alt+Shift+Right | History back / forward |
| Ctrl+- / Ctrl++ | Smaller / larger text |
| Ctrl+C | Copy selection or current verse with citation |
| Ctrl+D | Bookmark verse |
| Ctrl+Shift+N | Add or edit note |
| Ctrl+? | Keyboard shortcuts |

Mouse back/forward buttons also step through history. In Search, arrow keys preview a hit, Enter opens it beside the list, and Esc closes the pane.

## Updates

Baruch checks GitHub Releases on launch and shows a banner when a newer version is ready. You can also check manually from the main menu (**Check for Updates**).

- **Verified binary updates:** Downloads the platform archive (`baruch-<os>-<arch>.gz`), checks its SHA-256 against `SHA256SUMS.txt`, replaces the executable atomically, and restarts.
- **Incremental library updates:** Downloads and stages a new `baruch.sqlite.gz` only when the library has changed.
- **Releasing:** Bump `version` in `Cargo.toml`, commit, and push a tag (e.g. `git tag v0.2.0 && git push origin v0.2.0`). `.github/workflows/release.yml` builds Linux, macOS, and Windows binaries plus the Windows installer (`packaging/windows/baruch.iss`), attaches `baruch.sqlite.gz` when changed, generates `SHA256SUMS.txt`, and publishes the release.
- Set `BARUCH_NO_AUTO_UPDATE=1` to disable launch checks.

## Usage stats

On first launch, release builds ask whether to share anonymous usage stats. Nothing is sent unless you say yes, and you can change your answer anytime with **Share Anonymous Usage Stats** in the main menu. Stats go to [Aptabase](https://aptabase.com), an open-source analytics service that doesn't use device IDs, and include:

- **Each launch:** app version, OS name and version, CPU architecture, locale, Linux desktop, install type (`.deb`, Arch package, or standalone), and display settings (layout, continuous scrolling, text size, theme, custom column width, and whether you have any bookmarks or notes).
- **Features used:** search (scope and match mode only), word lookups, cross-references, opened views (commentary, Treasury, library work, word study, and so on), bookmarks, highlights, notes, copy, export, Go To, help, and settings changes. Each is counted once per launch.

Stats never include what you read, search for, or write, or your bookmarked, highlighted, or noted verses. Each launch gets a new random session ID, so launches can't be linked. Set `BARUCH_NO_ANALYTICS=1` or `DO_NOT_TRACK=1` to turn stats off and skip the question.

Builds from source never send anything: stats are compiled in only when `BARUCH_APTABASE_KEY` (an Aptabase app key) is set at build time. The release workflow reads it from the repository secret of the same name. For a self-hosted Aptabase, also set `BARUCH_APTABASE_HOST`.

## Files

| Path | Contents |
| --- | --- |
| `~/.local/share/baruch/baruch.sqlite` | Unpacked reference library |
| `~/.local/share/baruch/user.sqlite` | Bookmarks, notes, and highlights |
| `~/.config/baruch/state.toml` | Last position, font size, layout, and preferences |
| `BARUCH_THEME` | Optional path to an Omarchy-style `colors.toml` |
| `BARUCH_NO_AUTO_UPDATE` | Set to `1` to disable launch update checks |
| `BARUCH_NO_ANALYTICS` | Set to `1` to disable usage stats (so does `DO_NOT_TRACK=1`) |
