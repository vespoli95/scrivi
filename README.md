# Scrivi app

A tiny Rust desktop todo list built with `eframe` / `egui`. Add todos with the Add button or
Enter (and use Shift+Enter for line breaks), check them off, and delete them with the trash button.

## Architecture

```mermaid
flowchart LR
  subgraph DESKTOP [Desktop App]
    D_UI["Rust and egui UI"]
    D_DB["Local SQLite DB"]
    D_SYNC["Sync Worker"]
    D_UI --> D_DB
    D_DB <--> D_SYNC
  end

  subgraph CLOUD [GitHub]
    GIST["Private GitHub Gist JSON"]
    REL["GitHub Releases Windows and Android"]
  end

  subgraph ANDROID [Android App]
    A_UI["Kotlin and Jetpack Compose UI"]
    A_DB["Local SQLite WAL DB"]
    A_SYNC["SyncManager and Keystore"]
    A_UI --> A_DB
    A_DB <--> A_SYNC
  end

  D_SYNC <-->|"ETag sync + LWW merge"| GIST
  A_SYNC <-->|"ETag sync + LWW merge"| GIST
  D_UI -.->|"QR pairing URI"| A_UI
  REL -.->|"SHA-256 verified installer"| D_UI
  REL -.->|"SHA-256 verified APK"| A_UI
```

## What's Included

- **Desktop (Rust / egui)**: Compact single-line and multiline text inputs, horizontal and vertical resizable category cards with persisted sizes, 1-level nested sub-items, drag-and-drop ordering, color and theme presets, Windows pinned mode, and SHA-256-verified auto-updates.
- **Private GitHub Gist Sync & QR Pairing**: Zero-server sync via a secret Gist (`scrivi-sync.json`, schema `v1`), deterministic last-write-wins + tombstone merges, `If-None-Match` ETag polling, and one-scan `scrivi://pair` QR onboarding.
- **Android (Kotlin / Jetpack Compose)**: Native offline-first app with thumb-zone bottom category bar and todo composer, swipeable category pages, bottom action sheet, R8-minified release builds, SQLite WAL + off-main-thread I/O and Keystore caching, in-app SHA-256-verified APK updater, and Robolectric Compose screenshot tests.

Create categories, such as Life, Money, or Work, using **Add category** or Enter.
Each category has its own todo entry and scrollable list. Drag any todo onto or
indented below another todo to nest it as an indented sub-item (up to one level
deep). Checking off a parent item toggles all of its sub-items, and dragging a
sub-item back out returns it to the top level. Use a todo's edit button to change
its text. Long todos wrap onto multiple lines. Drag the dotted handles to reorder
categories or todos, or to move a todo (and any sub-items under it) to another
category. Drag the bottom, right, or bottom-right corner grip of a category card to
resize its height and/or width (double-click a grip to reset to the default size).
The palette button changes a category's color; **Settings** changes the app
theme. These choices and ordering are saved across restarts. Deleting a category
also deletes its todos after confirmation. Older unassigned todos, if any, are
preserved in a regular **Recovered todos** category.

On Windows, Scrivi starts pinned above other windows in the top-left corner of
the screen as a collapsed view showing the first category (scrollable to other
categories). Use the **Unpin** / **Pin** button to toggle between that docked
view and the full window. **Settings** lets you choose whether Scrivi starts
when you sign in. The startup choice persists; pinning resets on restart or
when you unpin the window. Windows may also allow startup apps to be disabled
in its own settings.

Todos are kept in memory while the app runs. Each change is saved immediately
to a local SQLite database and loaded back into memory on startup. No server
is needed. If a save fails, Scrivi shows an error and keeps the previous state.

The database is stored in your user configuration directory:

- Linux: `$XDG_CONFIG_HOME/scrivi/todos.sqlite` (default `~/.config/scrivi/todos.sqlite`)
- macOS: `~/Library/Application Support/scrivi/todos.sqlite`
- Windows: `%AppData%\scrivi\todos.sqlite`

Use one running instance of Scrivi at a time; its in-memory view does not
automatically refresh changes from other processes.

## Run

Install a stable Rust toolchain via [rustup](https://rustup.rs/). On Debian/Ubuntu, install the
desktop build dependencies:

```sh
sudo apt-get install build-essential pkg-config libgl1-mesa-dev xorg-dev
```

Then, from this directory:

```sh
cargo run
```

A graphical desktop session is required. On macOS, install the Xcode command-line
tools; on Windows, use the MSVC toolchain (the build script embeds `assets/icon.ico`
automatically when targeting Windows).

## Build

```sh
cargo build --release
```

## Test and lint without a display

```sh
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
```

## Sync across Desktop & Android (Private GitHub Gist)

Scrivi syncs categories, todos, sub-items, colors, high-priority flags, and app themes across desktop and Android using a private GitHub Gist (desktop card widths and heights stay preserved across mobile edits):

1. Create a GitHub Personal Access Token with **only the `gist` scope** (a Classic PAT can be set to *No expiration* and has no access to repositories or code).
2. On Desktop Scrivi, open **Settings**, paste the token under **Cloud Sync (GitHub Gist)**, and click **Enable Sync**. Scrivi creates a secret Gist (`scrivi-sync.json`) and uploads your todos.
3. Click **Pair Phone (QR)** in Desktop **Settings**, then open **Settings → Scan QR Code** (or **Paste code**) in Scrivi on Android.

## Install on Android

Download `scrivi-vVERSION-android.apk` from:

<https://github.com/vespoli95/scrivi/releases/latest>

Android builds also check GitHub Releases for newer versions and verify the `.apk.sha256` checksum before launching the Android package installer.

### Consistent Android APK signing (recommended for in-place updates)

Android requires matching signing keys to update an app in place without uninstalling. Generate a personal keystore once and upload it as GitHub repository secrets:

```sh
keytool -genkeypair -v -keystore scrivi-release.jks -keyalg RSA -keysize 2048 -validity 10000 -alias scrivi
base64 -w 0 scrivi-release.jks | gh secret set ANDROID_KEYSTORE_BASE64
gh secret set ANDROID_KEY_ALIAS --body scrivi
gh secret set ANDROID_KEYSTORE_PASSWORD
gh secret set ANDROID_KEY_PASSWORD
```

If these secrets are not set, GitHub Actions still builds an R8-optimized release APK (`assembleRelease`) and falls back to signing it with the debug key.

### Build and test Android locally

```sh
cd android
./gradlew testDebugUnitTest assembleRelease
```

Compose UI tests render PNG screenshots to `screenshots/` at the repository root (gitignored and excluded from releases).

## Windows installation and automatic updates

The Windows workflow builds an x64 executable on pull requests. Each successful
push build on `main` also creates an **unsigned Inno Setup installer** and
publishes a new GitHub Release, automatically incrementing the patch version
(starting at `v1.0.0` if there are no releases). No signing certificate, PFX,
certificate password, or Azure account is required.

Release builds check GitHub at startup and every five minutes while running on
Windows. When a newer version is available, one confirmation downloads the
installer, verifies its SHA-256 checksum, and starts the upgrade. Scrivi then
closes and the installer relaunches it when installation finishes. Todos are
preserved. The installer shows progress and may show Windows security prompts;
updates are not installed without your confirmation. Declining a version
suppresses further prompts for that version until the app is reopened.
Development builds (`dev`) skip update checks.

### One-time release setup

The repository must be public so users can check releases and download updates
without credentials. Enable GitHub Actions in `vespoli95/scrivi`. The workflow
uses GitHub's built-in token to publish releases; no custom secrets or
`windows-release` environment are needed. Remove the old certificate secrets
if you previously configured them. Protect release tags and limit who can
publish releases: unsigned downloads rely on control of this GitHub repository
and HTTPS, not a verified Windows publisher.

### Publish an update

Commit and push to `main`. Once the Windows build succeeds, GitHub Actions
publishes an installer, its `.exe.sha256` checksum, and a version tag pointing at
that commit. There is no need to create a tag for routine updates. Pushes made
while a release workflow is running may be coalesced into the newest pending
push; the newest build includes the preceding changes.

To choose a specific version (for example, a major or minor release), push a
stable version tag instead:

```sh
git tag v2.0.0
git push origin v2.0.0
```

Use an unused `vMAJOR.MINOR.PATCH` version higher than the latest release. Each
component must be at most 65535. Prerelease suffixes are not supported by this
stable release workflow.
Do not move or reuse published tags. Automatic updates increment the patch
component, carrying into the minor and major components if necessary.
Keep the latest GitHub Release pointed at the highest stable Windows version.

The release job compiles the installer with Inno Setup 6 on the Windows runner
and refuses to publish a version that does not increase. Release workflows are
serialized so concurrent builds do not choose the same automatic version. The
build job also exposes the executable as a workflow artifact for development.

### Install on Windows

Use an x64 Windows 10 or Windows 11 PC. Download
`scrivi-vVERSION-windows-x64-setup.exe` from:

Download and open:

<https://github.com/vespoli95/scrivi/releases/latest>

The installer installs for the current user without administrator privileges,
creates Start menu and desktop shortcuts by default, and lets you deselect the
desktop shortcut during installation.
It includes an uninstaller. Its fixed application ID must stay unchanged across
versions so upgrades use the existing installation.

**Windows SmartScreen or your browser may warn about an unknown publisher or
block an unsigned installer.** Only install downloads from the repository you
trust. Organizational policies may prohibit unsigned apps entirely; this
installer cannot bypass those policies.

SQLite stays at `%AppData%\scrivi\todos.sqlite`, outside the installation
directory. Upgrades and this installer's uninstall process leave that data
alone. If migrating from an MSIX installation, back up and manually migrate its
potentially virtualized database before uninstalling that package.
Offline use is supported; failed update checks are logged and do not block the
app. Checks use GitHub's unauthenticated API, so rate limits may delay detection.
Verified installers are cached at `%LocalAppData%\scrivi\updates\setup.exe`;
failed or incomplete downloads are discarded. Checksums detect damaged downloads,
not a compromised publisher: installers remain unsigned.

Existing installations with the older browser-only updater need to install
the first release containing this updater once. Later updates use the in-app
download and restart flow.

### Windows release acceptance check

Before distributing publicly, install `v1.0.0` using the setup executable on a
clean Windows PC. Check shortcuts, add and complete todos, and close and reopen
scrivi. Push a change to `main`, keep the app open, and accept its update
notification after the new release is published. Confirm the installer runs,
scrivi restarts, your todos survive, and the notification does not reappear on
the latest version. Check offline launch and uninstall too.
This Windows installation/update check cannot be replaced by headless tests.
