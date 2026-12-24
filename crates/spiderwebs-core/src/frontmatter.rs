//! Page settings stored at the top of each Markdown file, between `---` lines.
//!
//! ```text
//! ---
//! title: Fstab Manager
//! parent: Projects
//! status: ready
//! menu: true
//! menu_order: 1
//! description: A small Linux tool for managing /etc/fstab.
//! ---
//! ```

use serde::{Deserialize, Serialize};

/// Whether a page is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Never published, never shared, never indexed for search.
    Draft,
    /// Published on the next publish.
    #[default]
    Ready,
}

/// How a page is put together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Page,
    /// The page's own text, then its dated child pages, newest first.
    Blog,
}

/// The settings a page can carry. Every field is optional in the file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrontMatter {
    pub title: Option<String>,
    /// Web address relative to the site root, e.g. `services/`. Defaults from the file path.
    pub url: Option<String>,
    /// Title or file name of the parent page. Defaults from the folder.
    pub parent: Option<String>,
    pub status: Status,
    /// Show in the site menu.
    pub menu: bool,
    pub menu_order: Option<i32>,
    /// The summary search engines show.
    pub description: Option<String>,
    /// The day of a post, as `2026-12-24`.
    pub date: Option<String>,
    pub layout: Layout,
}

/// The same file text with a different status. Everything else is kept as it was.
pub fn with_status(text: &str, status: Status) -> Result<String, String> {
    let (_, body) = split(text)?;
    let word = if status == Status::Draft { "draft" } else { "ready" };
    let head = &text[..text.len() - body.len()];
    if !head.trim_start_matches('\u{feff}').starts_with("---") {
        return Ok(format!("---\nstatus: {word}\n---\n{body}"));
    }
    let mut lines: Vec<String> = head.lines().map(str::to_string).collect();
    match lines.iter_mut().find(|l| l.starts_with("status:")) {
        Some(line) => *line = format!("status: {word}"),
        None => lines.insert(lines.iter().rposition(|l| l.trim_end() == "---").unwrap_or(1), format!("status: {word}")),
    }
    Ok(format!("{}\n{body}", lines.join("\n")))
}

/// Split a Markdown file into its settings and its body.
///
/// A file without a settings block gets default settings and its whole text as the body.
/// A settings block that is not valid YAML is reported as an error rather than ignored,
/// so a typo never silently publishes a draft.
pub fn split(text: &str) -> Result<(FrontMatter, &str), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---") else {
        return Ok((FrontMatter::default(), text));
    };
    // The opening line must be exactly `---`.
    let rest = match rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')) {
        Some(r) => r,
        None => return Ok((FrontMatter::default(), text)),
    };
    // Find the closing `---` on a line of its own.
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            let yaml = &rest[..offset];
            let body = &rest[offset + line.len()..];
            let fm: FrontMatter = if yaml.trim().is_empty() {
                FrontMatter::default()
            } else {
                serde_yaml::from_str(yaml).map_err(|e| format!("page settings: {e}"))?
            };
            return Ok((fm, body));
        }
        offset += line.len();
    }
    Err("page settings start with --- but never close".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_front_matter() {
        let (fm, body) = split("# Hello\n").unwrap();
        assert_eq!(fm, FrontMatter::default());
        assert_eq!(body, "# Hello\n");
    }

    #[test]
    fn reads_settings() {
        let (fm, body) =
            split("---\ntitle: Rates\nstatus: draft\nmenu: true\n---\nBody\n").unwrap();
        assert_eq!(fm.title.as_deref(), Some("Rates"));
        assert_eq!(fm.status, Status::Draft);
        assert!(fm.menu);
        assert_eq!(body, "Body\n");
    }

    #[test]
    fn changes_only_the_status() {
        let draft = |t| with_status(t, Status::Draft).unwrap();
        assert_eq!(draft("# Hi\n"), "---\nstatus: draft\n---\n# Hi\n");
        assert_eq!(draft("---\ntitle: A\n---\nB\n"), "---\ntitle: A\nstatus: draft\n---\nB\n");
        assert_eq!(with_status("---\nstatus: draft\nmenu: true\n---\nB\n", Status::Ready).unwrap(), "---\nstatus: ready\nmenu: true\n---\nB\n");
        assert_eq!(draft("---\n---\nB\n"), "---\nstatus: draft\n---\nB\n");
    }

    #[test]
    fn unclosed_is_error() {
        assert!(split("---\ntitle: x\n").is_err());
    }

    #[test]
    fn bad_yaml_is_error() {
        assert!(split("---\nstatus: maybe\n---\n").is_err());
    }
}
