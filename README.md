# SpiderWebs

A minimal desktop app for building a website from a folder of Markdown pages.
Link pages with `[[double brackets]]`, see how they connect in a spiderweb view,
preview the site on a real local web server, and share it with people on the same Wi-Fi.

Status: **milestone 1** (core slice). Windows and Linux. Built with Rust and Tauri 2.

## What works in milestone 1

- Open a site folder, or create an example site
- Page list in hierarchy order (Home → primary → secondary → tertiary), with link counts and problem badges
- Markdown editor (source mode) with autosave, formatting buttons, Ctrl+B / Ctrl+I / Ctrl+S
- Type `[[` to link: suggests existing pages and pages linked elsewhere but not yet written; can create the new page
- Live preview beside the editor, rebuilt on every save
- Spiderweb view: colour by health, section, status or level; arrange by clicks from Home or by page level; click a node to open it, or click a "not written" node to create it
- Files view: every page with level, status, menu, links in/out, clicks from Home and health
- Local web server at `http://<site>.localhost:8080/` with clean URLs, a 404 page and auto-reload
- Share on this network: view-only, protected by a 6-digit code
- Problems listed in plain language: orphan pages, links to unwritten pages, missing parents, too-deep pages, broken page settings, duplicate addresses
- Edits made in other programs are picked up automatically

Not yet (later milestones): rich (WYSIWYG) editing, Word/OpenOffice import, publishing to a host over SFTP, site search, themes and appearance settings, page settings panel.

## Project layout

```
crates/spiderwebs-core     the site model: pages, [[links]], levels, health checks, Markdown → HTML, build
crates/spiderwebs-server   the local preview server (and same-network sharing)
crates/spiderwebs-cli      `spiderwebs` command-line tool for testing without the app
app/src-tauri              the desktop app (Rust side: commands the interface calls)
app/ui                     the interface (plain HTML, CSS and JavaScript, no build step)
```

## A site folder

```
my-site/
├── site.yaml          name: My Site · home: index.md
├── index.md           the home page
├── about.md
├── projects.md
├── projects/          pages under Projects
│   └── fstab-manager.md
├── assets/            images and files, copied as-is
├── theme/site.css     optional; the built-in theme is used if absent
└── .spiderwebs/       built HTML; safe to delete, rebuilt automatically
```

Page settings go at the top of a page (all optional):

```
---
title: Fstab Manager
parent: Projects        # defaults from the folder
status: draft           # draft pages are never published or shared
menu: true
menu_order: 2
description: A small Linux tool for managing /etc/fstab.
---
```

## Setting up on Kubuntu / Ubuntu / Pop!_OS

1. System libraries Tauri needs (once):

   ```
   sudo apt install build-essential curl wget file libssl-dev \
     libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libayatana-appindicator3-dev
   ```

2. Rust (once), if `cargo --version` doesn't work:

   ```
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

3. Run the tests and the app:

   ```
   cd spiderwebs
   cargo test --workspace
   cargo run -p spiderwebs-app                 # opens the start screen
   cargo run -p spiderwebs-app -- ~/my-site    # opens a site folder directly
   ```

The first build downloads and compiles dependencies and takes a few minutes. Later builds take seconds.

**If the window closes at once with `Error 71 (Protocol error) dispatching to Wayland display`:**
this is a known WebKitGTK problem on Wayland desktops (seen on Kubuntu 26.04 / Plasma). From
version 0.1.1 the app applies the fix itself. On older copies, run it like this:

```
WEBKIT_DISABLE_DMABUF_RENDERER=1 cargo run -p spiderwebs-app -- ~/my-site
```

See [Tauri: Linux graphics issues](https://v2.tauri.app/develop/debug/linux-graphics/).

## Command-line tool

```
cargo run -p spiderwebs-cli -- new   ~/my-site      # example site
cargo run -p spiderwebs-cli -- check ~/my-site      # pages, levels, links, problems
cargo run -p spiderwebs-cli -- serve ~/my-site      # preview, rebuild on save
cargo run -p spiderwebs-cli -- serve ~/my-site --share
```

## Installers (later)

`cargo install tauri-cli --version "^2"` then `cargo tauri build` in `app/src-tauri` makes a `.deb` and an AppImage on Linux. Windows installers must be built on Windows.

## Licence

Not chosen yet.
