//! A site: a folder of Markdown pages, its settings, and the web of links between pages.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::frontmatter::{self, FrontMatter, Layout, Status};
use crate::links::{self, WikiLink};

/// Folders inside a site that never hold pages.
const NOT_PAGES: &[&str] = &["assets", "theme"];

/// The deepest level the design allows below Home (primary, secondary, tertiary).
pub const MAX_LEVEL: usize = 3;

/// Settings for the whole site, from `site.yaml` in the site folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteConfig {
    /// Shown in the browser tab and the site header.
    pub name: Option<String>,
    /// Title or file path of the home page. Defaults to `index.md`.
    pub home: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Page {
    pub id: usize,
    /// Path relative to the site folder, with `/` separators, e.g. `projects/fstab-manager.md`.
    pub path: String,
    pub title: String,
    /// Web address relative to the site root, e.g. `projects/fstab-manager/`. Home is `""`.
    pub url: String,
    pub settings: FrontMatter,
    pub body: String,
    pub wiki_links: Vec<WikiLink>,
    /// A problem reading this page's settings. The page is never published while this is set.
    pub settings_error: Option<String>,
}

impl Page {
    pub fn is_draft(&self) -> bool {
        self.settings.status == Status::Draft
    }
    pub fn publishable(&self) -> bool {
        !self.is_draft() && self.settings_error.is_none()
    }
}

/// Where a `[[link]]` points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Page(usize),
    /// No page has this name yet.
    Unwritten(String),
}

#[derive(Debug, Clone)]
pub struct Link {
    pub from: usize,
    pub to: Target,
}

/// Something in the site that needs attention.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Issue {
    NoHomePage,
    HomeLinksNowhere,
    /// No page links here and it is not the home page.
    Orphan { page: usize },
    /// A link to a page that does not exist yet.
    Unwritten { from: usize, name: String },
    ParentNotFound { page: usize, name: String },
    TooDeep { page: usize, level: usize },
    SettingsError { page: usize, message: String },
    SameAddress { a: usize, b: usize },
}

#[derive(Debug)]
pub struct Site {
    pub root: PathBuf,
    pub config: SiteConfig,
    pub pages: Vec<Page>,
    pub home: Option<usize>,
    pub links: Vec<Link>,
    /// Parent of each page in the hierarchy (menus, breadcrumbs). Home has none.
    pub parents: Vec<Option<usize>>,
    parent_problems: Vec<(usize, String)>,
    names: HashMap<String, usize>,
}

impl Site {
    /// Read a site folder from disk.
    pub fn load(root: impl AsRef<Path>) -> io::Result<Site> {
        let root = root.as_ref().to_path_buf();
        let config = read_config(&root)?;

        let mut pages = Vec::new();
        let walker = WalkDir::new(&root)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| !is_excluded(&root, e.path()));
        for entry in walker {
            let entry = entry.map_err(io::Error::other)?;
            let path = entry.path();
            if !entry.file_type().is_file() || path.extension().and_then(|x| x.to_str()) != Some("md") {
                continue;
            }
            let rel = rel_path(&root, path);
            let text = fs::read_to_string(path)?;
            pages.push(make_page(pages.len(), rel, &text));
        }
        Ok(Site::from_pages(root, config, pages))
    }

    /// Build a site from pages already in memory (used by the app and by tests).
    pub fn from_pages(root: PathBuf, config: SiteConfig, pages: Vec<Page>) -> Site {
        let mut names = HashMap::new();
        for p in &pages {
            names.entry(links::key(&p.title)).or_insert(p.id);
        }
        for p in &pages {
            let stem = p.path.trim_end_matches(".md");
            names.entry(links::key(stem)).or_insert(p.id);
            if let Some(file) = stem.rsplit('/').next() {
                names.entry(links::key(file)).or_insert(p.id);
            }
        }

        let mut site = Site {
            root,
            config,
            pages,
            home: None,
            links: Vec::new(),
            parents: Vec::new(),
            parent_problems: Vec::new(),
            names,
        };
        site.home = site.find_home();
        site.fix_home_url();
        site.links = site
            .pages
            .iter()
            .flat_map(|p| {
                p.wiki_links.iter().map(|w| Link {
                    from: p.id,
                    to: match site.find(&w.target) {
                        Some(id) => Target::Page(id),
                        None => Target::Unwritten(w.target.clone()),
                    },
                })
            })
            .collect();
        site.parents = (0..site.pages.len()).map(|id| site.parent_of(id)).collect();
        site
    }

    /// Find a page by title, file name or path, ignoring case and dashes.
    pub fn find(&self, name: &str) -> Option<usize> {
        let name = name.trim_end_matches(".md");
        self.names.get(&links::key(name)).copied()
    }

    pub fn links_out(&self, id: usize) -> usize {
        self.links.iter().filter(|l| l.from == id).count()
    }

    pub fn links_in(&self, id: usize) -> usize {
        self.links
            .iter()
            .filter(|l| l.to == Target::Page(id) && l.from != id)
            .count()
    }

    /// The dated, publishable pages a blog page lists, newest first.
    pub fn posts(&self, id: usize) -> Vec<usize> {
        if self.pages[id].settings.layout != Layout::Blog {
            return Vec::new();
        }
        let mut v: Vec<&Page> = self
            .pages
            .iter()
            .filter(|p| self.parents[p.id] == Some(id) && p.settings.date.is_some() && p.publishable())
            .collect();
        v.sort_by(|a, b| b.settings.date.cmp(&a.settings.date).then_with(|| b.path.cmp(&a.path)));
        v.into_iter().map(|p| p.id).collect()
    }

    /// A post, or a blog page in the menu: visitors reach these without a `[[link]]`.
    fn found_without_links(&self, id: usize) -> bool {
        let p = &self.pages[id];
        let in_blog = self.parents[id].is_some_and(|b| self.pages[b].settings.layout == Layout::Blog);
        (p.settings.date.is_some() && in_blog) || (p.settings.layout == Layout::Blog && p.settings.menu)
    }

    /// Level in the hierarchy: Home 0, primary 1, secondary 2, tertiary 3.
    /// `None` when the chain of parents does not reach Home.
    pub fn level(&self, id: usize) -> Option<usize> {
        let mut cur = id;
        for depth in 0..=self.pages.len() {
            if Some(cur) == self.home {
                return Some(depth);
            }
            cur = self.parents[cur]?;
        }
        None // a loop of parents
    }

    /// Clicks from Home through `[[links]]`. `None` = unreachable by links.
    pub fn click_distance(&self) -> Vec<Option<usize>> {
        let mut dist = vec![None; self.pages.len()];
        let Some(home) = self.home else { return dist };
        dist[home] = Some(0);
        let mut queue = VecDeque::from([home]);
        while let Some(cur) = queue.pop_front() {
            let d = dist[cur].unwrap_or(0);
            for to in self.posts(cur) {
                if dist[to].is_none() {
                    dist[to] = Some(d + 1);
                    queue.push_back(to);
                }
            }
            for l in self.links.iter().filter(|l| l.from == cur) {
                if let Target::Page(to) = l.to
                    && dist[to].is_none() {
                        dist[to] = Some(d + 1);
                        queue.push_back(to);
                    }
            }
        }
        dist
    }

    /// Everything that needs attention, in a stable order.
    pub fn issues(&self) -> Vec<Issue> {
        let mut out = Vec::new();
        match self.home {
            None => out.push(Issue::NoHomePage),
            Some(h) if self.links_out(h) == 0 && self.pages.len() > 1 => {
                out.push(Issue::HomeLinksNowhere)
            }
            _ => {}
        }
        for p in &self.pages {
            if let Some(msg) = &p.settings_error {
                out.push(Issue::SettingsError { page: p.id, message: msg.clone() });
            }
        }
        for p in &self.pages {
            if Some(p.id) != self.home && self.links_in(p.id) == 0 && !self.found_without_links(p.id) {
                out.push(Issue::Orphan { page: p.id });
            }
        }
        for l in &self.links {
            if let Target::Unwritten(name) = &l.to {
                out.push(Issue::Unwritten { from: l.from, name: name.clone() });
            }
        }
        for (page, name) in &self.parent_problems {
            out.push(Issue::ParentNotFound { page: *page, name: name.clone() });
        }
        for p in &self.pages {
            if let Some(level) = self.level(p.id)
                && level > MAX_LEVEL {
                    out.push(Issue::TooDeep { page: p.id, level });
                }
        }
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for p in &self.pages {
            if let Some(&a) = seen.get(p.url.as_str()) {
                out.push(Issue::SameAddress { a, b: p.id });
            } else {
                seen.insert(&p.url, p.id);
            }
        }
        out
    }

    /// Plain-language description of an issue, for the interface.
    pub fn describe(&self, issue: &Issue) -> String {
        let t = |id: usize| self.pages[id].title.as_str();
        match issue {
            Issue::NoHomePage => "No home page. Add index.md or choose one with Set as home page.".into(),
            Issue::HomeLinksNowhere => "The home page links to no other page, so visitors can't go anywhere.".into(),
            Issue::Orphan { page } => format!("{}: nothing links here, so visitors can't reach it.", t(*page)),
            Issue::Unwritten { from, name } => format!("{} links to \"{}\", which isn't written yet.", t(*from), name),
            Issue::ParentNotFound { page, name } => format!("{}: parent page \"{}\" not found; using Home.", t(*page), name),
            Issue::TooDeep { page, level } => format!("{} is {} levels below Home; three is the most visitors find easy.", t(*page), level),
            Issue::SettingsError { page, message } => format!("{}: {} (not published until fixed)", t(*page), message),
            Issue::SameAddress { a, b } => format!("{} and {} have the same web address.", t(*a), t(*b)),
        }
    }

    fn find_home(&self) -> Option<usize> {
        if let Some(h) = &self.config.home {
            return self.find(h).or_else(|| self.pages.iter().find(|p| &p.path == h).map(|p| p.id));
        }
        self.pages.iter().find(|p| p.path == "index.md").map(|p| p.id)
    }

    /// The home page is always the site root, whatever its file is called.
    fn fix_home_url(&mut self) {
        if let Some(h) = self.home
            && self.pages[h].settings.url.is_none() {
                self.pages[h].url = String::new();
            }
    }

    fn parent_of(&mut self, id: usize) -> Option<usize> {
        if Some(id) == self.home {
            return None;
        }
        if let Some(name) = self.pages[id].settings.parent.clone() {
            match self.find(&name) {
                Some(p) if p != id => return Some(p),
                _ => self.parent_problems.push((id, name)),
            }
        }
        // Folder rule: `projects/x.md` sits under `projects.md` or `projects/index.md`.
        let path = &self.pages[id].path;
        let folder = match path.rsplit_once('/') {
            Some((dir, "index.md")) => dir.rsplit_once('/').map(|(d, _)| d.to_string()),
            Some((dir, _)) => Some(dir.to_string()),
            None => None,
        };
        if let Some(dir) = folder {
            for candidate in [format!("{dir}.md"), format!("{dir}/index.md")] {
                if let Some(p) = self.pages.iter().find(|p| p.path == candidate)
                    && p.id != id {
                        return Some(p.id);
                    }
            }
        }
        self.home
    }
}

fn read_config(root: &Path) -> io::Result<SiteConfig> {
    let file = root.join("site.yaml");
    if !file.exists() {
        return Ok(SiteConfig::default());
    }
    let text = fs::read_to_string(&file)?;
    serde_yaml::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("site.yaml: {e}")))
}

fn is_excluded(root: &Path, path: &Path) -> bool {
    if path == root {
        return false;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.starts_with('.') {
        return true;
    }
    path.parent() == Some(root) && path.is_dir() && NOT_PAGES.contains(&name)
}

fn rel_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Make a page from its file path (relative to the site) and its text.
pub fn make_page(id: usize, path: String, text: &str) -> Page {
    let (settings, body, settings_error) = match frontmatter::split(text) {
        Ok((fm, body)) => (fm, body.to_string(), None),
        // Keep the whole text as the body so nothing is lost, and hold the page back.
        Err(e) => (FrontMatter { status: Status::Draft, ..FrontMatter::default() }, text.to_string(), Some(e)),
    };
    let title = settings
        .title
        .clone()
        .or_else(|| first_heading(&body))
        .unwrap_or_else(|| title_from_path(&path));
    let url = settings.url.clone().map(|u| normalise_url(&u)).unwrap_or_else(|| url_from_path(&path));
    let wiki_links = links::find(&body);
    Page { id, path, title, url, settings, body, wiki_links, settings_error }
}

fn first_heading(body: &str) -> Option<String> {
    body.lines()
        .find_map(|l| l.strip_prefix("# "))
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
}

fn title_from_path(path: &str) -> String {
    let stem = path.trim_end_matches(".md").rsplit('/').next().unwrap_or(path);
    stem.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `projects/Fstab Manager.md` → `projects/fstab-manager/`; `blog/index.md` → `blog/`.
pub fn url_from_path(path: &str) -> String {
    let stem = path.trim_end_matches(".md");
    let stem = stem.strip_suffix("/index").unwrap_or(stem);
    if stem == "index" {
        return String::new();
    }
    normalise_url(stem)
}

fn normalise_url(u: &str) -> String {
    let parts: Vec<String> = u
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.chars()
                .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                .collect::<String>()
                .split('-')
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join("-")
        })
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() { String::new() } else { parts.join("/") + "/" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(files: &[(&str, &str)]) -> Site {
        let pages = files
            .iter()
            .enumerate()
            .map(|(i, (p, t))| make_page(i, p.to_string(), t))
            .collect();
        Site::from_pages(PathBuf::from("/tmp/x"), SiteConfig::default(), pages)
    }

    fn sample() -> Site {
        site(&[
            ("index.md", "# Home\n[[About]] [[Projects]]\n"),
            ("about.md", "# About\n"),
            ("projects.md", "# Projects\n[[Fstab Manager]]\n"),
            ("projects/fstab-manager.md", "# Fstab Manager\nSee [[fstab Manual]] and [[projects]].\n"),
            ("rates.md", "---\ntitle: Rates\nstatus: draft\n---\nPrices.\n"),
        ])
    }

    #[test]
    fn urls() {
        let s = sample();
        assert_eq!(s.pages[0].url, "");
        assert_eq!(s.pages[3].url, "projects/fstab-manager/");
        assert_eq!(url_from_path("Blog/My Post!.md"), "blog/my-post/");
        assert_eq!(url_from_path("blog/index.md"), "blog/");
    }

    #[test]
    fn resolves_links_case_insensitively() {
        let s = sample();
        assert!(s.links.iter().any(|l| l.from == 3 && l.to == Target::Page(2)));
        assert_eq!(s.links_in(2), 2);
        assert_eq!(s.links_out(0), 2);
    }

    #[test]
    fn levels_follow_folders() {
        let s = sample();
        assert_eq!(s.level(0), Some(0));
        assert_eq!(s.level(2), Some(1));
        assert_eq!(s.level(3), Some(2));
    }

    #[test]
    fn explicit_parent_wins() {
        let s = site(&[
            ("index.md", "# Home\n"),
            ("services.md", "# Services\n"),
            ("help.md", "---\nparent: Services\n---\n# Help\n"),
        ]);
        assert_eq!(s.parents[2], Some(1));
        assert_eq!(s.level(2), Some(2));
    }

    #[test]
    fn finds_issues() {
        let s = sample();
        let issues = s.issues();
        assert!(issues.contains(&Issue::Orphan { page: 4 }));
        assert!(issues.contains(&Issue::Unwritten { from: 3, name: "fstab Manual".into() }));
        assert!(!issues.iter().any(|i| matches!(i, Issue::Orphan { page: 0 })));
    }

    #[test]
    fn click_distance() {
        let d = sample().click_distance();
        assert_eq!(d[0], Some(0));
        assert_eq!(d[3], Some(2));
        assert_eq!(d[4], None);
    }

    #[test]
    fn bad_settings_hold_page_back() {
        let p = make_page(0, "x.md".into(), "---\nstatus: nope\n---\nHi\n");
        assert!(p.settings_error.is_some());
        assert!(!p.publishable());
    }

    #[test]
    fn missing_parent_is_reported() {
        let s = site(&[("index.md", "# Home\n"), ("a.md", "---\nparent: Nowhere\n---\n")]);
        assert_eq!(s.parents[1], Some(0));
        assert!(s.issues().contains(&Issue::ParentNotFound { page: 1, name: "Nowhere".into() }));
    }
}
