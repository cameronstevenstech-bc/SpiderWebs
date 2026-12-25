# SpiderWebs

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/logo-dark.svg">
  <img src="brand/logo.svg" alt="SpiderWebs by csTechnologies" width="460">
</picture>

*A silly, but hopefully useful, Markdown to HTML website builder for people who want to share ideas, freely.*

A minimal desktop app for building a website from a folder of Markdown pages.
Link pages with `[[double brackets]]`, see how they connect in a spiderweb view,
preview the site on a real local web server, and share it with people on the same Wi-Fi.

Status: **milestone 2** (visual editor), version 0.3.1. Windows and Linux. Built with Rust and Tauri 2.

## What works so far

- Open a site folder, or create an example site
- Page list in hierarchy order (Home → primary → secondary → tertiary), with link counts and problem badges
- **Visual editor** (new in 0.2.0): edit the page as it will look, with no Markdown symbols showing. Only things the published site can show are offered: headings 1–4, bold, italic, strikethrough, lists, task lists, quotes, tables, dividing lines, code and links
- **Markdown mode**: switch to the plain text at any time with the Visual / Markdown buttons; the app remembers your choice
- Autosave, formatting buttons, Ctrl+B / Ctrl+I / Ctrl+S (and Ctrl+Z / Ctrl+Y in visual mode)
- In visual mode, `[[links]]` show as chips: blue for written pages, dashed amber for pages not written yet. Click a chip for a button that opens (or creates) that page, or Ctrl+click to go straight there
- Type `[[` to link: suggests existing pages and pages linked elsewhere but not yet written; can create the new page
- Live preview beside the editor, rebuilt on every save
- Spiderweb view: colour by health, section, status or level; arrange by clicks from Home or by page level; click a node to open it, or click a "not written" node to create it
- Files view: every page with level, status, menu, links in/out, clicks from Home and health
- Local web server at `http://<site>.localhost:8080/` with clean URLs, a 404 page and auto-reload
- Share on this network: view-only, by scanning a QR code or typing a 6-digit code.
  Click the QR and Wi-Fi icon beside the site address at the top right to start or stop
- Problems listed in plain language: orphan pages, links to unwritten pages, missing parents, too-deep pages, broken page settings, duplicate addresses
- Edits made in other programs are picked up automatically

Not yet (later milestones): Word/OpenOffice import, publishing to a host over SFTP, site search, themes and appearance settings, page settings panel.

## Project layout

```
crates/spiderwebs-core     the site model: pages, [[links]], levels, health checks, Markdown → HTML, build
crates/spiderwebs-server   the local preview server (and same-network sharing)
crates/spiderwebs-cli      `spiderwebs` command-line tool for testing without the app
app/src-tauri              the desktop app (Rust side: commands the interface calls)
app/ui                     the interface (plain HTML, CSS and JavaScript)
app/ui/vendor/editor.js    the visual editor, prebuilt from app/editor (committed, so you don't need Node.js)
app/editor                 source of the visual editor (Milkdown, MIT licence)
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
└── .spiderwebs/       built HTML, and which notes the Inbox has used; never published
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
date: 2026-12-24        # the day of a post
layout: blog            # list this page's dated child pages, newest first
---
```

You can also switch a page between draft and ready from the bar below the editor.

## Inbox: notes from the Fernie Daily Telegram

The **Inbox** shows the notes made with the Fernie Daily Telegram, by day, and lets you sort them:

1. Tick the parts of a note you want: a heading, a paragraph, or a single list item.
2. Choose **New post**, **New page** or **Add to a page**. New posts and pages start as drafts.
3. **Set aside** the notes that aren't for your site. A note comes back by itself if you change it.

- It looks in `Documents/Fernie Daily Telegram`. **Change folder** picks another, which needs the same shape: a folder for each
  day (`2026-12-24`) with notes inside.
- **Your notes are only read, never changed or moved.** Nothing is copied into the site until you choose it.
- Markdown and text notes work. Word notes are listed, but their text can't be read yet.
- Notes with nothing but the date and time in them are left out.
- The first post makes a **Posts** page, which joins your menu once a post is ready.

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

## The visual editor

The visual editor is [Milkdown](https://milkdown.dev) 7 (built on ProseMirror and remark, MIT licence),
bundled into one file, `app/ui/vendor/editor.js`. That file is committed, so building the app needs only Rust.

Things to know:

- **Page settings** (the `---` block at the top) are hidden in visual mode and kept exactly as they are.
  To change them, switch to Markdown mode. A settings panel comes in a later milestone.
- **Visual mode rewrites the Markdown in a standard style when you edit** (not when you only open a page):
  `*` bullets become `-`, tables are padded into columns, `***` rules become `---`, a line break written
  as two spaces becomes `\`, and a stray `[` becomes `\[`. The published page is the same: this was checked
  by building pages before and after and comparing the HTML. If you care about the exact text of a page,
  edit it in Markdown mode.
- Extra blank lines between paragraphs aren't kept: the published page sets the spacing. (Versions 0.2.0 and 0.2.1 saved
  them as `<br />`, which showed as text on the site. Those marks are now ignored, and removed when you next edit the page.)
- The toolbar lights up to show what's in effect at the cursor. Press a lit button to turn that style off.
- Pictures with relative paths (`assets/logo.png`) don't show inside the visual editor yet; they show in the preview.
- Task-list boxes show as ☐ / ☑ but can't be ticked by clicking yet; change `[ ]` to `[x]` in Markdown mode.

To change the visual editor itself you need Node.js (22 or later):

```bash
cd app/editor
npm install
npm run build      # writes app/ui/vendor/editor.js
```

## Command-line tool

```
cargo run -p spiderwebs-cli -- new   ~/my-site      # example site
cargo run -p spiderwebs-cli -- check ~/my-site      # pages, levels, links, problems
cargo run -p spiderwebs-cli -- serve ~/my-site      # preview, rebuild on save
cargo run -p spiderwebs-cli -- serve ~/my-site --share
```

## Installers

GitHub builds the installers (see `.github/workflows/installers.yml`). Pushing a version tag such as `v0.2.5` runs the
tests, builds every installer, and puts them in a **draft** release to check before publishing. Use **Actions >
Installers > Run workflow** to build them without making a release.

| Computer | File |
| --- | --- |
| Windows | `..._x64-setup.exe` |
| Mac (Apple and Intel chips) | `..._universal.dmg` |
| Linux, and Chromebooks with Linux turned on | `..._amd64.deb`, or `..._arm64.deb` for ARM |

The Windows and Mac installers aren't signed yet, so both systems will warn people about them. They're for testing
until that's done.

To build the Linux installer yourself, in the `app` folder:

```bash
npx @tauri-apps/cli@2 build --bundles deb
```

It appears in `target/release/bundle/deb/`.

## Colours and logo

The app uses the csTechnologies colours, in light and dark. It follows your computer; the round button in the banner switches
it by hand. The logo set is in `brand/`, drawn by `brand/make.py`. **None of this touches the sites you make:** they keep their
own theme.

## Licence

[MIT](LICENSE), including the theme files, so sites you publish carry no conditions.
The visual editor's bundled packages are listed in `app/ui/vendor/THIRD-PARTY.txt`, and the fonts' licence (SIL Open Font
License) is in `app/ui/fonts/FONT-LICENCES.txt`.
