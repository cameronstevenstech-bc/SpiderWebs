//! Turning a page's Markdown into HTML, allowing only the content the design permits.
//!
//! Allowed: headings 1–4, paragraphs, bold, italic, strikethrough, links, lists,
//! task lists, quotes, code, tables, images, horizontal rules.
//! Raw HTML is never passed through: it is shown as plain text so nothing vanishes silently.

use pulldown_cmark::{CowStr, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html};

use crate::site::Site;

const MISSING: &str = "sw-missing:";

/// Render one page's body to an HTML fragment.
pub fn page_body(site: &Site, id: usize) -> String {
    let page = &site.pages[id];
    let md = replace_wiki_links(site, id, &page.body);
    markdown_to_html(&md, &page_prefix(&page.url))
}

/// Rewrite `[[links]]` as ordinary Markdown links before parsing.
fn replace_wiki_links(site: &Site, id: usize, body: &str) -> String {
    let page = &site.pages[id];
    let mut out = String::with_capacity(body.len());
    let mut last = 0;
    for w in &page.wiki_links {
        out.push_str(&body[last..w.span.start]);
        let label = escape_md_label(&w.label);
        match site.find(&w.target) {
            Some(t) if site.pages[t].publishable() => {
                out.push_str(&format!("[{label}](</{}>)", site.pages[t].url));
            }
            // Drafts and unwritten pages are shown as plain marked text, never as a dead link.
            _ => out.push_str(&format!("[{label}]({MISSING})")),
        }
        last = w.span.end;
    }
    out.push_str(&body[last..]);
    out
}

fn escape_md_label(s: &str) -> String {
    s.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]")
}

/// Relative prefix from a page's folder back to the site root, so the site also
/// works when opened from disk. Home (`""`) → `""`, `a/b/` → `../../`.
pub fn page_prefix(url: &str) -> String {
    "../".repeat(url.matches('/').count())
}

/// Markdown → HTML with the allowed list enforced.
pub fn markdown_to_html(md: &str, root_prefix: &str) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let mut in_missing = false;
    let events = Parser::new_ext(md, opts).map(|ev| match ev {
        // A line break is harmless. On a line of its own it's only a blank line (the visual editor
        // in 0.2.0 and 0.2.1 saved blank lines this way), so nothing needs to show.
        Event::Html(s) if is_br(&s) => Event::Text(CowStr::Borrowed("")),
        Event::InlineHtml(s) if is_br(&s) => Event::HardBreak,
        // Other raw HTML is not allowed: show it as text instead.
        Event::Html(s) | Event::InlineHtml(s) => Event::Text(s),
        Event::Start(Tag::Heading { level, id, classes, attrs }) => Event::Start(Tag::Heading {
            level: cap_heading(level),
            id,
            classes,
            attrs,
        }),
        Event::End(TagEnd::Heading(level)) => Event::End(TagEnd::Heading(cap_heading(level))),
        Event::Start(Tag::Link { dest_url, .. }) if dest_url.as_ref() == MISSING => {
            in_missing = true;
            Event::Html(CowStr::Borrowed("<span class=\"sw-missing\">"))
        }
        Event::End(TagEnd::Link) if in_missing => {
            in_missing = false;
            Event::Html(CowStr::Borrowed("</span>"))
        }
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => Event::Start(Tag::Link {
            link_type,
            dest_url: safe_url(dest_url, root_prefix),
            title,
            id,
        }),
        Event::Start(Tag::Image { link_type, dest_url, title, id }) => Event::Start(Tag::Image {
            link_type: if matches!(link_type, LinkType::Autolink | LinkType::Email) { LinkType::Inline } else { link_type },
            dest_url: safe_url(dest_url, root_prefix),
            title,
            id,
        }),
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

fn is_br(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "<br>" | "<br/>" | "<br />")
}

fn cap_heading(level: HeadingLevel) -> HeadingLevel {
    match level {
        HeadingLevel::H5 | HeadingLevel::H6 => HeadingLevel::H4,
        l => l,
    }
}

/// Only web, mail and site-relative addresses are allowed; anything else (e.g. `javascript:`)
/// becomes `#`. Site-absolute addresses (`/about/`) are made relative to the page.
fn safe_url<'a>(url: CowStr<'a>, root_prefix: &str) -> CowStr<'a> {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") || lower.starts_with('#') {
        return url;
    }
    if lower.contains(':') {
        return CowStr::Borrowed("#");
    }
    if let Some(rest) = url.strip_prefix('/') {
        let rel = format!("{root_prefix}{rest}");
        return CowStr::Boxed(if rel.is_empty() { "./".into() } else { rel.into_boxed_str() });
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::{SiteConfig, make_page};
    use std::path::PathBuf;

    fn site() -> Site {
        let pages = vec![
            make_page(0, "index.md".into(), "# Home\n[[About]] [[Rates]] [[Nowhere|soon]]\n"),
            make_page(1, "about.md".into(), "# About\n"),
            make_page(2, "rates.md".into(), "---\nstatus: draft\n---\n# Rates\n"),
            make_page(3, "blog/post.md".into(), "# Post\n[[About]]\n"),
        ];
        Site::from_pages(PathBuf::from("/x"), SiteConfig::default(), pages)
    }

    #[test]
    fn line_breaks_are_not_shown_as_text() {
        let out = markdown_to_html("one\n\n<br />\n\ntwo\n\n| a |\n| --- |\n| <br /> |\n\nx<br>y\n", "");
        assert!(!out.contains("&lt;br"), "{out}");
        assert!(out.contains("<p>one</p>") && out.contains("<p>two</p>"), "{out}");
    }

    #[test]
    fn links_become_relative_hrefs() {
        let s = site();
        assert!(page_body(&s, 0).contains("<a href=\"about/\">About</a>"));
        assert!(page_body(&s, 3).contains("<a href=\"../../about/\">About</a>"));
    }

    #[test]
    fn drafts_and_unwritten_are_not_links() {
        let html = page_body(&site(), 0);
        assert!(html.contains("<span class=\"sw-missing\">Rates</span>"));
        assert!(html.contains("<span class=\"sw-missing\">soon</span>"));
    }

    #[test]
    fn raw_html_is_shown_as_text() {
        let html = markdown_to_html("Hi <script>alert(1)</script>\n", "");
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn unsafe_links_are_neutralised() {
        let html = markdown_to_html("[x](javascript:alert(1))", "");
        assert!(html.contains("href=\"#\""));
    }

    #[test]
    fn deep_headings_are_capped() {
        assert!(markdown_to_html("###### Small\n", "").contains("<h4>"));
    }

    #[test]
    fn tables_and_tasks() {
        let html = markdown_to_html("| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] done\n", "");
        assert!(html.contains("<table>"));
        assert!(html.contains("checkbox"));
    }
}
