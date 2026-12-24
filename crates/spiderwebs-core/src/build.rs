//! Building the finished website: one HTML file per publishable page, plus assets and theme.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::frontmatter::Layout;
use crate::inbox::day_text;
use crate::render;
use crate::site::Site;

/// The default strict theme, used when a site has no `theme/site.css`.
pub const DEFAULT_CSS: &str = include_str!("default-theme.css");

#[derive(Debug, Default)]
pub struct BuildReport {
    pub pages_written: usize,
    pub drafts_skipped: usize,
    pub held_back: Vec<String>,
    pub output: PathBuf,
}

/// Where a site's built HTML goes: `<site>/.spiderwebs/build`.
pub fn default_output(site: &Site) -> PathBuf {
    site.root.join(".spiderwebs").join("build")
}

/// Build the site into `out`, replacing whatever was there.
///
/// For safety, `out` must be inside a folder named `.spiderwebs`, so a wrong path can
/// never wipe the user's own files.
pub fn build(site: &Site, out: &Path) -> io::Result<BuildReport> {
    if !out.ancestors().any(|a| a.file_name().is_some_and(|n| n == ".spiderwebs")) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "build output must be inside a .spiderwebs folder"));
    }
    if out.exists() {
        fs::remove_dir_all(out)?;
    }
    fs::create_dir_all(out)?;

    let mut report = BuildReport { output: out.to_path_buf(), ..Default::default() };
    for page in &site.pages {
        if page.is_draft() && page.settings_error.is_none() {
            report.drafts_skipped += 1;
            continue;
        }
        if !page.publishable() {
            report.held_back.push(page.path.clone());
            continue;
        }
        let html = page_html(site, page.id);
        let dir = out.join(&page.url);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("index.html"), html)?;
        report.pages_written += 1;
    }
    fs::write(out.join("404.html"), not_found_html(site))?;

    copy_dir(&site.root.join("assets"), &out.join("assets"))?;
    let theme_dir = site.root.join("theme");
    if theme_dir.join("site.css").exists() {
        copy_dir(&theme_dir, &out.join("theme"))?;
    } else {
        fs::create_dir_all(out.join("theme"))?;
        fs::write(out.join("theme").join("site.css"), DEFAULT_CSS)?;
    }
    Ok(report)
}

/// A whole HTML page for one site page.
pub fn page_html(site: &Site, id: usize) -> String {
    let page = &site.pages[id];
    let prefix = render::page_prefix(&page.url);
    let site_name = site_name(site);
    let title = if Some(id) == site.home { site_name.clone() } else { format!("{} · {}", page.title, site_name) };
    let description = page
        .settings
        .description
        .as_deref()
        .map(|d| format!("\n<meta name=\"description\" content=\"{}\">", esc(d)))
        .unwrap_or_default();
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>{description}\n<link rel=\"stylesheet\" href=\"{prefix}theme/site.css\">\n</head>\n<body>\n<header class=\"site-header\">\n<a class=\"site-name\" href=\"{home}\">{name}</a>\n{nav}\n</header>\n<main class=\"page\">\n{crumbs}<article>\n{date}{body}{posts}</article>\n</main>\n<footer class=\"site-footer\">Made with SpiderWebs</footer>\n</body>\n</html>\n",
        title = esc(&title),
        home = if prefix.is_empty() { "./".into() } else { prefix.clone() },
        name = esc(&site_name),
        nav = nav_html(site, id, &prefix),
        crumbs = breadcrumbs_html(site, id, &prefix),
        date = page.settings.date.as_deref().map(|d| format!("<p class=\"post-date\">{}</p>\n", time_html(d))).unwrap_or_default(),
        body = render::page_body(site, id),
        posts = posts_html(site, id, &prefix),
    )
}

fn time_html(date: &str) -> String {
    match day_text(date) {
        Some(text) => format!("<time datetime=\"{}\">{text}</time>", esc(date)),
        None => esc(date),
    }
}

/// A blog page's posts, newest first.
fn posts_html(site: &Site, id: usize, prefix: &str) -> String {
    let posts = site.posts(id);
    if posts.is_empty() {
        return String::new();
    }
    let mut s = String::from("<ul class=\"posts\">\n");
    for p in posts.into_iter().map(|p| &site.pages[p]) {
        let about = p.settings.description.as_deref().map(|d| format!("\n<p>{}</p>", esc(d))).unwrap_or_default();
        let date = time_html(p.settings.date.as_deref().unwrap_or_default());
        s.push_str(&format!("<li>{date}\n<a href=\"{prefix}{}\">{}</a>{about}</li>\n", p.url, esc(&p.title)));
    }
    s.push_str("</ul>\n");
    s
}

fn site_name(site: &Site) -> String {
    site.config
        .name
        .clone()
        .or_else(|| site.home.map(|h| site.pages[h].title.clone()))
        .unwrap_or_else(|| "My site".into())
}

/// Menu: primary pages marked "menu", in order, each with its secondary "menu" pages as a dropdown.
fn nav_html(site: &Site, current: usize, prefix: &str) -> String {
    let in_menu = |parent: Option<usize>| {
        let mut v: Vec<usize> = site
            .pages
            .iter()
            .filter(|p| p.settings.menu && p.publishable() && (p.settings.layout != Layout::Blog || !site.posts(p.id).is_empty()) && site.parents[p.id] == parent && Some(p.id) != site.home)
            .map(|p| p.id)
            .collect();
        v.sort_by_key(|&i| (site.pages[i].settings.menu_order.unwrap_or(i32::MAX), site.pages[i].title.to_lowercase()));
        v
    };
    let item = |id: usize| {
        let p = &site.pages[id];
        let here = if id == current { " aria-current=\"page\"" } else { "" };
        format!("<a href=\"{}{}\"{here}>{}</a>", prefix, p.url, esc(&p.title))
    };
    let top = in_menu(site.home);
    if top.is_empty() {
        return String::new();
    }
    let mut s = String::from("<nav class=\"site-nav\" aria-label=\"Main\">\n<ul>\n");
    for id in top {
        let children = in_menu(Some(id));
        if children.is_empty() {
            s.push_str(&format!("<li>{}</li>\n", item(id)));
        } else {
            s.push_str(&format!("<li>{}\n<ul>\n", item(id)));
            for c in children {
                s.push_str(&format!("<li>{}</li>\n", item(c)));
            }
            s.push_str("</ul>\n</li>\n");
        }
    }
    s.push_str("</ul>\n</nav>");
    s
}

fn breadcrumbs_html(site: &Site, id: usize, prefix: &str) -> String {
    let mut chain = Vec::new();
    let mut cur = site.parents[id];
    while let Some(p) = cur {
        if chain.contains(&p) || chain.len() > 8 {
            break;
        }
        chain.push(p);
        cur = site.parents[p];
    }
    if chain.is_empty() {
        return String::new();
    }
    chain.reverse();
    let mut parts: Vec<String> = chain
        .iter()
        .map(|&p| {
            let url = &site.pages[p].url;
            let href = if url.is_empty() && prefix.is_empty() { "./".to_string() } else { format!("{prefix}{url}") };
            format!("<a href=\"{href}\">{}</a>", esc(&site.pages[p].title))
        })
        .collect();
    parts.push(format!("<span aria-current=\"page\">{}</span>", esc(&site.pages[id].title)));
    format!("<nav class=\"breadcrumbs\" aria-label=\"Breadcrumb\">{}</nav>\n", parts.join(" › "))
}

fn not_found_html(site: &Site) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>Page not found · {name}</title>\n<link rel=\"stylesheet\" href=\"/theme/site.css\">\n</head>\n<body>\n<main class=\"page\"><article><h1>Page not found</h1><p>That page doesn't exist. <a href=\"/\">Go to the home page</a>.</p></article></main>\n</body>\n</html>\n",
        name = esc(&site_name(site))
    )
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry.map_err(io::Error::other)?;
        let rel = entry.path().strip_prefix(from).map_err(io::Error::other)?;
        let dest = to.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&dest)?;
        } else if entry.file_type().is_file() {
            fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

/// Escape text for HTML.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn builds_a_small_site() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("site.yaml"), "name: Test Site\n").unwrap();
        fs::write(root.join("index.md"), "# Welcome\n[[About]] and [[Projects]]\n").unwrap();
        fs::write(root.join("about.md"), "---\nmenu: true\nmenu_order: 1\n---\n# About\n").unwrap();
        fs::write(root.join("projects.md"), "---\nmenu: true\nmenu_order: 2\n---\n# Projects\n[[Tool]]\n").unwrap();
        fs::create_dir(root.join("projects")).unwrap();
        fs::write(root.join("projects/tool.md"), "---\nmenu: true\n---\n# Tool\n").unwrap();
        fs::write(root.join("draft.md"), "---\nstatus: draft\n---\n# Draft\n").unwrap();
        fs::create_dir(root.join("assets")).unwrap();
        fs::write(root.join("assets/logo.svg"), "<svg/>").unwrap();

        let site = Site::load(root).unwrap();
        let out = default_output(&site);
        let r = build(&site, &out).unwrap();
        assert_eq!(r.pages_written, 4);
        assert_eq!(r.drafts_skipped, 1);

        let home = fs::read_to_string(out.join("index.html")).unwrap();
        assert!(home.contains("<title>Test Site</title>"));
        assert!(home.contains("href=\"about/\""));
        let tool = fs::read_to_string(out.join("projects/tool/index.html")).unwrap();
        assert!(tool.contains("href=\"../../theme/site.css\""));
        assert!(tool.contains("Breadcrumb"));
        assert!(home.find("About").unwrap() < home.find("Projects").unwrap());
        assert!(out.join("assets/logo.svg").exists());
        assert!(out.join("theme/site.css").exists());
        assert!(!out.join("draft").exists());
    }

    #[test]
    fn refuses_unsafe_output() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("index.md"), "# Hi\n").unwrap();
        let site = Site::load(dir.path()).unwrap();
        assert!(build(&site, dir.path()).is_err());
    }
}
