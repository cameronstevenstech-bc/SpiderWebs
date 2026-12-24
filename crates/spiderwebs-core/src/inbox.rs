//! The Inbox: a triage space for dated notes, such as those from the Fernie Daily Telegram.
//!
//! Notes live in day folders outside the site (`<notes>/2026-12-24/2026-12-24 09-52-01.md`).
//! They can be private, so they are only ever read here, never changed, and nothing reaches
//! the site until someone picks parts of a note and makes a page from them. What has been
//! used or set aside is remembered in `<site>/.spiderwebs/inbox.json`, which is never published.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::{Deserialize, Serialize};

use crate::frontmatter::Layout;
use crate::render;
use crate::site::{Site, url_from_path};

/// One piece of a note: a paragraph, a heading, a single list item, a table…
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    /// Made from the text, so it stays the same while the text does.
    pub id: String,
    pub markdown: String,
    pub html: String,
    /// The first words, to suggest as a title.
    pub summary: String,
    /// The date or time line every new note starts with.
    pub boilerplate: bool,
    pub is_item: bool,
    /// The page this part was used in, if any.
    pub used_in: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Has something that hasn't been used yet.
    New,
    /// Every part has been used.
    Done,
    /// Put away. Comes back by itself if the note changes.
    Aside,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteView {
    /// `2026-12-24/2026-12-24 09-52-01.md`
    pub id: String,
    pub day: String,
    pub day_name: String,
    /// `Daily note`, `09:52`, or the file's own name.
    pub label: String,
    /// The first words of the note.
    pub title: String,
    pub state: State,
    /// Word notes are listed, but their text can't be read yet.
    pub word: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    notes: BTreeMap<String, Remembered>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Remembered {
    /// Part id → the page it went to.
    used: BTreeMap<String, String>,
    /// Fingerprint of the note when it was set aside.
    aside: Option<String>,
}

// ---------------------------------------------------------------- listing

/// Every note with something in it, newest day first.
pub fn list(notes: &Path, site_root: &Path) -> io::Result<Vec<NoteView>> {
    let memory = load_memory(site_root)?;
    let template = template_lines(notes);
    let mut out = Vec::new();
    for day_dir in fs::read_dir(notes)?.flatten() {
        let day = day_dir.file_name().to_string_lossy().into_owned();
        if parse_day(&day).is_none() || !day_dir.path().is_dir() {
            continue;
        }
        for file in fs::read_dir(day_dir.path())?.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(kind) = Kind::of(&name) else { continue };
            if name.starts_with('.') || name.starts_with("~$") || !file.path().is_file() {
                continue;
            }
            // A note that can't be read now (still being written, no permission) is skipped, not fatal.
            let Ok(bytes) = fs::read(file.path()) else { continue };
            let id = format!("{day}/{name}");
            let known = memory.notes.get(&id).cloned().unwrap_or_default();
            let (title, all_used) = if kind == Kind::Word {
                ("Word note".to_string(), false)
            } else {
                let parts = parts_of(&bytes, kind, &day, &template, &known);
                let mut real = parts.iter().filter(|p| !p.boilerplate);
                let Some(first) = real.next() else { continue }; // nothing written yet
                (summary(&first.markdown), parts.iter().all(|p| p.boilerplate || p.used_in.is_some()))
            };
            let state = if known.aside.as_deref() == Some(&fingerprint(&bytes)) {
                State::Aside
            } else if all_used {
                State::Done
            } else {
                State::New
            };
            out.push(NoteView { label: label(&name, &day), day_name: long_day(&day), day: day.clone(), id, title, state, word: kind == Kind::Word });
        }
    }
    out.sort_by(|a, b| b.day.cmp(&a.day).then_with(|| (a.label != "Daily note", &a.id).cmp(&(b.label != "Daily note", &b.id))));
    Ok(out)
}

/// The parts of one note.
pub fn read(notes: &Path, site_root: &Path, id: &str) -> io::Result<Vec<Part>> {
    let (file, day, kind) = locate(notes, id)?;
    if kind == Kind::Word {
        return Ok(Vec::new());
    }
    let known = load_memory(site_root)?.notes.remove(id).unwrap_or_default();
    Ok(parts_of(&fs::read(file)?, kind, &day, &template_lines(notes), &known))
}

/// Set a note aside, or bring it back.
pub fn set_aside(notes: &Path, site_root: &Path, id: &str, aside: bool) -> io::Result<()> {
    let (file, _, _) = locate(notes, id)?;
    let mark = if aside { Some(fingerprint(&fs::read(file)?)) } else { None };
    let mut memory = load_memory(site_root)?;
    memory.notes.entry(id.to_string()).or_default().aside = mark;
    save_memory(site_root, &memory)
}

/// The note's file, checked to be inside a day folder of the notes folder.
pub fn locate_file(notes: &Path, id: &str) -> io::Result<PathBuf> {
    locate(notes, id).map(|(file, _, _)| file)
}

// --------------------------------------------------------------- using notes

/// Where the chosen parts should go.
pub enum Destination {
    /// A new draft page with this title.
    Page(String),
    /// A new draft post with this title, dated the day of the note.
    Post(String),
    /// The end of an existing page.
    Append(String),
}

/// Copy the chosen parts of a note into the site. Returns the page's path.
pub fn use_parts(notes: &Path, site: &Site, id: &str, chosen: &[String], to: Destination) -> io::Result<String> {
    let (_, day, _) = locate(notes, id)?;
    let picked: Vec<Part> = read(notes, &site.root, id)?.into_iter().filter(|p| chosen.contains(&p.id)).collect();
    if picked.is_empty() {
        return Err(invalid("Choose at least one part of the note. If you just edited it, open it again."));
    }
    let path = match to {
        Destination::Append(path) => {
            let page = site.pages.iter().find(|p| p.path == path).ok_or_else(|| invalid("That page no longer exists."))?;
            let file = site.root.join(&page.path);
            let text = fs::read_to_string(&file)?;
            write_whole(&file, &format!("{}\n\n{}\n", text.trim_end(), join(&picked)))?;
            path
        }
        Destination::Page(title) => new_page(site, &title, None, &picked)?,
        Destination::Post(title) => new_page(site, &title, Some(&day), &picked)?,
    };
    let mut memory = load_memory(&site.root)?;
    let entry = memory.notes.entry(id.to_string()).or_default();
    for p in &picked {
        entry.used.insert(p.id.clone(), path.clone());
    }
    save_memory(&site.root, &memory)?;
    Ok(path)
}

fn new_page(site: &Site, title: &str, post_day: Option<&str>, parts: &[Part]) -> io::Result<String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(invalid("Give it a title first."));
    }
    if site.find(&title).is_some() {
        return Err(invalid(&format!("There's already a page called \"{title}\". Choose another title, or use Add to a page.")));
    }
    let slug = url_from_path(&format!("{}.md", title.replace('/', " "))).trim_end_matches('/').to_string();
    let slug = if slug.is_empty() { "note".to_string() } else { slug };
    let (folder, date) = match post_day {
        Some(day) => (format!("{}/{day}-", posts_folder(site)?), format!("date: {day}\n")),
        None => (String::new(), String::new()),
    };
    // Another note may already have used the same words in a different title.
    let path = (1..)
        .map(|n| if n == 1 { format!("{folder}{slug}.md") } else { format!("{folder}{slug}-{n}.md") })
        .find(|p| !site.root.join(p).exists())
        .expect("some number is free");
    // The title becomes the page's one main heading, so don't repeat it, and step others down.
    let skip = usize::from(parts.len() > 1 && plain(&parts[0].markdown) == plain(&title));
    let body: Vec<Part> = parts[skip..]
        .iter()
        .cloned()
        .map(|mut p| {
            if p.markdown.starts_with("# ") {
                p.markdown.insert(0, '#');
            }
            p
        })
        .collect();
    let file = site.root.join(&path);
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    write_whole(&file, &format!("---\nstatus: draft\n{date}---\n# {title}\n\n{}\n", join(&body)))?;
    Ok(path)
}

/// The folder posts go in: beside the site's blog page, which is made the first time.
fn posts_folder(site: &Site) -> io::Result<String> {
    if let Some(blog) = site.pages.iter().find(|p| p.settings.layout == Layout::Blog && Some(p.id) != site.home) {
        return Ok(blog.path.trim_end_matches(".md").trim_end_matches("/index").to_string());
    }
    let (name, title) = [("posts", "Posts"), ("news", "News"), ("blog", "Blog"), ("daily-telegram", "Daily Telegram")]
        .into_iter()
        .find(|(name, title)| site.find(title).is_none() && !site.root.join(name).exists() && !site.root.join(format!("{name}.md")).exists())
        .ok_or_else(|| invalid("Make a page for your posts first, with \"layout: blog\" in its settings."))?;
    write_whole(&site.root.join(format!("{name}.md")), &format!("---\nlayout: blog\nmenu: true\n---\n# {title}\n\n"))?;
    Ok(name.to_string())
}

/// List items stay together as a list; everything else is separated by a blank line.
fn join(parts: &[Part]) -> String {
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str(if p.is_item && parts[i - 1].is_item { "\n" } else { "\n\n" });
        }
        out.push_str(&p.markdown);
    }
    out
}

fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    let tmp = file.with_extension("md.sw-tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, file)
}

// ------------------------------------------------------------ taking apart

fn parts_of(bytes: &[u8], kind: Kind, day: &str, template: &[String], known: &Remembered) -> Vec<Part> {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let text = text.trim_start_matches('\u{feff}');
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let mut depth = 0usize;
    let mut in_list = false; // inside a top-level list
    let mut found: Vec<(std::ops::Range<usize>, bool, bool)> = Vec::new(); // range, list item, paragraph
    for (event, range) in Parser::new_ext(text, opts).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                match (&tag, depth) {
                    (Tag::List(_), 0) => in_list = true,
                    (Tag::Item, 1) if in_list => found.push((range, true, false)),
                    (tag, 0) => found.push((range, false, matches!(tag, Tag::Paragraph))),
                    _ => {}
                }
                depth += 1;
            }
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    in_list = false;
                }
            }
            _ if depth == 0 => found.push((range, false, false)),
            _ => {}
        }
    }

    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    found
        .into_iter()
        .filter_map(|(range, is_item, paragraph)| {
            let mut markdown = text[range].trim_end().to_string();
            if markdown.trim().is_empty() {
                return None;
            }
            // In a plain text note, a new line means a new line.
            if kind == Kind::Text && paragraph {
                markdown = markdown.lines().map(str::trim_end).collect::<Vec<_>>().join("\\\n");
            }
            let mut id = fingerprint(markdown.as_bytes());
            let copies = seen.entry(id.clone()).or_default();
            *copies += 1;
            if *copies > 1 {
                id = format!("{id}-{copies}");
            }
            Some(Part {
                html: render::markdown_to_html(&markdown, ""),
                summary: summary(&markdown),
                boilerplate: is_boilerplate(&markdown, day, template),
                used_in: known.used.get(&id).cloned(),
                id,
                markdown,
                is_item,
            })
        })
        .collect()
}

/// Is this just the date, the time, or a line from the note template?
fn is_boilerplate(markdown: &str, day: &str, template: &[String]) -> bool {
    let line = no_times(&plain(markdown));
    let long = plain(&long_day(day));
    let weekday = long.split(',').next().unwrap_or("").to_string();
    let filled = |t: &String| t.replace("{{date}}", day).replace("{{longdate}}", &long).replace("{{weekday}}", &weekday);
    line == day
        || line == long
        || line.lines().all(|l| l.trim_end_matches('\\') == "hh:mm" || l.trim_end_matches('\\') == long)
        || template.iter().any(|t| no_times(&filled(t)) == line)
}

/// The blocks of the user's own `Templates/template.md` and `.txt`, with their tokens left in.
fn template_lines(notes: &Path) -> Vec<String> {
    ["template.md", "template.txt"]
        .iter()
        .filter_map(|f| fs::read_to_string(notes.join("Templates").join(f)).ok())
        .flat_map(|t| t.replace("\r\n", "\n").split('\n').map(|l| plain(l).replace("{{time}}", "hh:mm")).collect::<Vec<_>>())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Lower case, without Markdown's marks at either end.
fn plain(s: &str) -> String {
    s.trim().trim_matches(['#', '*', '_', ' ', '\n']).to_lowercase()
}

/// Replace times like `09:52` with `hh:mm`, since each note has its own.
fn no_times(s: &str) -> String {
    let re = regex::Regex::new(r"\b\d\d:\d\d\b").expect("valid pattern");
    re.replace_all(s, "hh:mm").into_owned()
}

fn summary(markdown: &str) -> String {
    let re = regex::Regex::new(r"^\s*(#+|[-*+]|\d+[.)]|>)\s+(\[[ xX]\]\s+)?").expect("valid pattern");
    let links = regex::Regex::new(r"\[\[([^\]|]+\|)?([^\]]+)\]\]|\[([^\]]+)\]\([^)]*\)").expect("valid pattern");
    let first = markdown.lines().next().unwrap_or("");
    let text = re.replace(first, "");
    let text = links.replace_all(&text, "$2$3");
    let text: String = text.replace(['*', '_', '`', '\\'], "");
    let text = text.trim();
    if text.chars().count() <= 60 {
        return text.trim_end_matches(['.', ':', ',']).to_string();
    }
    let cut: String = text.chars().take(60).collect();
    format!("{}…", cut.rsplit_once(' ').map(|(a, _)| a).unwrap_or(&cut).trim_end_matches([',', ';', ':', '.']))
}

// ------------------------------------------------------------ names and days

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Markdown,
    Text,
    Word,
}

impl Kind {
    fn of(name: &str) -> Option<Kind> {
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "md" => Some(Kind::Markdown),
            "txt" => Some(Kind::Text),
            "docx" => Some(Kind::Word),
            _ => None,
        }
    }
}

fn locate(notes: &Path, id: &str) -> io::Result<(PathBuf, String, Kind)> {
    let rel = Path::new(id);
    let names: Vec<_> = rel.components().collect();
    let ok = names.len() == 2 && names.iter().all(|c| matches!(c, Component::Normal(_)));
    let day = id.split(['/', '\\']).next().unwrap_or("").to_string();
    match (ok && parse_day(&day).is_some(), Kind::of(id)) {
        (true, Some(kind)) => Ok((notes.join(rel), day, kind)),
        _ => Err(invalid("That isn't a note in your notes folder.")),
    }
}

/// `2026-12-24 09-52-01.md` → `09:52`
fn label(name: &str, day: &str) -> String {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    if stem == day {
        return "Daily note".into();
    }
    if let Some(rest) = stem.strip_prefix(day).and_then(|r| r.strip_prefix(' ')) {
        let b = rest.as_bytes();
        if b.len() >= 8 && b[2] == b'-' && b[5] == b'-' && [0, 1, 3, 4, 6, 7].iter().all(|&i| b[i].is_ascii_digit()) {
            return format!("{}:{}", &rest[..2], &rest[3..5]);
        }
    }
    stem.to_string()
}

pub fn parse_day(s: &str) -> Option<(i32, u32, u32)> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (s[..4].parse().ok()?, s[5..7].parse().ok()?, s[8..].parse().ok()?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    ((1..=12).contains(&m) && d >= 1 && d <= days[m as usize - 1]).then_some((y, m, d))
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// `2026-12-24` → `24 December 2026`
pub fn day_text(s: &str) -> Option<String> {
    parse_day(s).map(|(y, m, d)| format!("{d} {} {y}", MONTHS[m as usize - 1]))
}

/// `2026-12-24` → `Thursday, 24 December 2026`, as the Telegram writes it.
fn long_day(s: &str) -> String {
    let Some((y, m, d)) = parse_day(s) else { return s.to_string() };
    // Sakamoto's method; 0 is Sunday.
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y2 = if m < 3 { y - 1 } else { y };
    let w = (y2 + y2 / 4 - y2 / 100 + y2 / 400 + t[m as usize - 1] + d as i32).rem_euclid(7);
    let name = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][w as usize];
    format!("{name}, {d} {} {y}", MONTHS[m as usize - 1])
}

// ------------------------------------------------------------------ memory

fn memory_file(site_root: &Path) -> PathBuf {
    site_root.join(".spiderwebs").join("inbox.json")
}

fn load_memory(site_root: &Path) -> io::Result<Memory> {
    match fs::read_to_string(memory_file(site_root)) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| invalid(&format!(".spiderwebs/inbox.json can't be read: {e}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Memory::default()),
        Err(e) => Err(e),
    }
}

fn save_memory(site_root: &Path, memory: &Memory) -> io::Result<()> {
    let file = memory_file(site_root);
    fs::create_dir_all(file.parent().expect("has a folder"))?;
    let tmp = file.with_extension("json.sw-tmp");
    fs::write(&tmp, serde_json::to_string_pretty(memory).map_err(io::Error::other)?)?;
    fs::rename(&tmp, &file)
}

/// FNV-1a: small, and the same on every computer and in every version.
fn fingerprint(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3));
    format!("{h:016x}")
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build;

    const DAY: &str = "2026-12-24";

    /// A notes folder and a site, side by side.
    fn setup(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let (notes, site) = (d.path().join("Fernie Daily Telegram"), d.path().join("site"));
        fs::create_dir_all(&site).unwrap();
        fs::write(site.join("index.md"), "# Home\n\nHi.\n").unwrap();
        for (name, text) in files {
            let f = notes.join(name);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, text).unwrap();
        }
        (d, notes, site)
    }

    const NOTE: &str = "# Thursday, 24 December 2026\n\n_09:52_\n\n## Ski report\n\nFresh **snow** today.\n\n- call the baker\n- idea: a page on [[Mt. Hosmer]]\n  with photos\n";

    #[test]
    fn day_names_match_the_telegram() {
        assert_eq!(long_day("2026-12-22"), "Tuesday, 22 December 2026");
        assert_eq!(long_day("2028-02-29"), "Tuesday, 29 February 2028");
        assert!(parse_day("2026-02-30").is_none() && parse_day("Templates").is_none());
        assert_eq!(label("2026-12-24 09-52-01.md", DAY), "09:52");
        assert_eq!(label("plan.md", DAY), "plan");
    }

    #[test]
    fn splits_a_note_and_finds_the_date_lines() {
        let parts = parts_of(NOTE.as_bytes(), Kind::Markdown, DAY, &[], &Remembered::default());
        let real: Vec<&str> = parts.iter().filter(|p| !p.boilerplate).map(|p| p.markdown.as_str()).collect();
        assert_eq!(real, ["## Ski report", "Fresh **snow** today.", "- call the baker", "- idea: a page on [[Mt. Hosmer]]\n  with photos"]);
        assert_eq!(parts.iter().filter(|p| p.boilerplate).count(), 2);
        assert_eq!(summary(real[3]), "idea: a page on Mt. Hosmer");
    }

    #[test]
    fn untouched_notes_are_left_out_even_with_an_own_template() {
        let (_d, notes, site) = setup(&[
            ("Templates/template.md", "# {{weekday}} log\n\n_{{time}}_\n\n## Weather\n"),
            ("2026-12-24/2026-12-24.md", "# Thursday log\n\n_00:00_\n\n## Weather\n"),
            ("2026-12-24/2026-12-24 08-00-01.md", "# Thursday, 24 December 2026\n\n_08:00_\n"),
            ("2026-12-23/2026-12-23.txt", "Wednesday, 23 December 2026\r\n09:00\r\n"),
            ("2026-12-23/2026-12-23 10-00-01.txt", "Wednesday, 23 December 2026\r\n10:00\r\n\r\nline one\r\nline two\r\n"),
        ]);
        let all = list(&notes, &site).unwrap();
        assert_eq!(all.len(), 1, "{all:?}");
        let parts = read(&notes, &site, &all[0].id).unwrap();
        assert_eq!(parts.last().unwrap().markdown, "line one\\\nline two");
    }

    #[test]
    fn a_post_is_a_dated_draft_and_the_note_is_untouched() {
        let id = "2026-12-24/2026-12-24 09-52-01.md";
        let (_d, notes, root) = setup(&[(id, NOTE)]);
        let parts = read(&notes, &root, id).unwrap();
        let pick: Vec<String> = parts.iter().filter(|p| p.markdown.contains("Ski") || p.markdown.contains("snow")).map(|p| p.id.clone()).collect();
        let path = use_parts(&notes, &Site::load(&root).unwrap(), id, &pick, Destination::Post("Ski report".into())).unwrap();
        assert_eq!(path, "posts/2026-12-24-ski-report.md");
        let text = fs::read_to_string(root.join(&path)).unwrap();
        assert_eq!(text, "---\nstatus: draft\ndate: 2026-12-24\n---\n# Ski report\n\nFresh **snow** today.\n");
        assert_eq!(fs::read_to_string(notes.join(id)).unwrap(), NOTE);

        // A draft stays off the site, and the empty Posts page stays out of the menu.
        let site = Site::load(&root).unwrap();
        build::build(&site, &build::default_output(&site)).unwrap();
        let out = build::default_output(&site);
        assert!(!out.join("posts/2026-12-24-ski-report").exists());
        assert!(!fs::read_to_string(out.join("index.html")).unwrap().contains(">Posts<"));

        // Once ready, it's listed and dated, and isn't called an orphan.
        fs::write(root.join(&path), text.replace("draft", "ready")).unwrap();
        let site = Site::load(&root).unwrap();
        build::build(&site, &out).unwrap();
        let posts = fs::read_to_string(out.join("posts/index.html")).unwrap();
        assert!(posts.contains("<a href=\"../posts/2026-12-24-ski-report/\">Ski report</a>") && posts.contains("24 December 2026"), "{posts}");
        assert!(fs::read_to_string(out.join("index.html")).unwrap().contains(">Posts<"));
        assert!(site.issues().is_empty() || !site.issues().iter().any(|i| matches!(i, crate::Issue::Orphan { .. })), "{:?}", site.issues());

        // The rest of the note is still waiting.
        assert_eq!(list(&notes, &root).unwrap()[0].state, State::New);
        let left: Vec<String> = read(&notes, &root, id).unwrap().into_iter().filter(|p| !p.boilerplate && p.used_in.is_none()).map(|p| p.id).collect();
        assert_eq!(left.len(), 2);
        let site = Site::load(&root).unwrap();
        use_parts(&notes, &site, id, &left, Destination::Append("index.md".into())).unwrap();
        assert_eq!(fs::read_to_string(root.join("index.md")).unwrap(), "# Home\n\nHi.\n\n- call the baker\n- idea: a page on [[Mt. Hosmer]]\n  with photos\n");
        assert_eq!(list(&notes, &root).unwrap()[0].state, State::Done);
    }

    #[test]
    fn set_aside_until_it_changes() {
        let id = "2026-12-24/2026-12-24.md";
        let (_d, notes, root) = setup(&[(id, NOTE)]);
        set_aside(&notes, &root, id, true).unwrap();
        assert_eq!(list(&notes, &root).unwrap()[0].state, State::Aside);
        fs::write(notes.join(id), format!("{NOTE}\nMore.\n")).unwrap();
        assert_eq!(list(&notes, &root).unwrap()[0].state, State::New);
    }

    #[test]
    fn refuses_same_titles_and_outside_files() {
        let id = "2026-12-24/2026-12-24.md";
        let (_d, notes, root) = setup(&[(id, NOTE)]);
        let site = Site::load(&root).unwrap();
        let all: Vec<String> = read(&notes, &root, id).unwrap().into_iter().map(|p| p.id).collect();
        assert!(use_parts(&notes, &site, id, &all, Destination::Page("home".into())).is_err());
        assert!(use_parts(&notes, &site, id, &all, Destination::Page("  ".into())).is_err());
        assert!(locate(&notes, "../site/index.md").is_err());
        assert!(locate(&notes, "2026-12-24/../../site/index.md").is_err());
        assert!(locate(&notes, "/etc/x.md").is_err());
    }
}
