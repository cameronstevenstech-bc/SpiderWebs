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
    fn unclosed_is_error() {
        assert!(split("---\ntitle: x\n").is_err());
    }

    #[test]
    fn bad_yaml_is_error() {
        assert!(split("---\nstatus: maybe\n---\n").is_err());
    }
}
