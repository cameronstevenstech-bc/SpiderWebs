//! Finding `[[Page name]]` and `[[Page name|shown text]]` links in Markdown.
//!
//! Links inside code blocks and inline code are ignored, so documentation
//! about the syntax itself does not create links.

/// One `[[...]]` link as written in a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLink {
    /// The page name being linked to, as typed (trimmed).
    pub target: String,
    /// The text shown on the page; the target when no `|label` is given.
    pub label: String,
    /// Byte range of the whole `[[...]]` in the source text.
    pub span: std::ops::Range<usize>,
}

/// Find every wiki link outside code.
pub fn find(text: &str) -> Vec<WikiLink> {
    let mut out = Vec::new();
    for (start, end) in prose_ranges(text) {
        let part = &text[start..end];
        let mut i = 0;
        while let Some(open) = part[i..].find("[[") {
            let open = i + open;
            let Some(close_rel) = part[open + 2..].find("]]") else { break };
            let close = open + 2 + close_rel;
            let inner = &part[open + 2..close];
            // A link never spans lines and never nests.
            if !inner.contains('\n') && !inner.contains("[[") && !inner.trim().is_empty() {
                let (target, label) = match inner.split_once('|') {
                    Some((t, l)) => (t.trim(), l.trim()),
                    None => (inner.trim(), inner.trim()),
                };
                if !target.is_empty() {
                    out.push(WikiLink {
                        target: target.to_string(),
                        label: if label.is_empty() { target } else { label }.to_string(),
                        span: start + open..start + close + 2,
                    });
                }
                i = close + 2;
            } else {
                i = open + 2;
            }
        }
    }
    out
}

/// Byte ranges of `text` that are not inside fenced code blocks or inline code.
fn prose_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut in_fence: Option<&str> = None;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let fence = if trimmed.starts_with("```") {
            Some("```")
        } else if trimmed.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        match (in_fence, fence) {
            (None, Some(f)) => in_fence = Some(f),
            (Some(open), Some(f)) if open == f => in_fence = None,
            (None, None) => {
                // Inside a prose line, skip `inline code`.
                let mut seg_start = pos;
                let mut in_code = false;
                for (j, ch) in line.char_indices() {
                    if ch == '`' {
                        if !in_code {
                            ranges.push((seg_start, pos + j));
                        } else {
                            seg_start = pos + j + 1;
                        }
                        in_code = !in_code;
                    }
                }
                if !in_code {
                    ranges.push((seg_start, pos + line.len()));
                }
            }
            _ => {}
        }
        pos += line.len();
    }
    ranges.retain(|(a, b)| b > a);
    ranges
}

/// Normalise a page name for matching: lower case, words joined by single spaces.
/// `Fstab  manager`, `fstab-manager` and `Fstab Manager` all match.
pub fn key(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_and_labelled() {
        let l = find("See [[Projects]] and [[Fstab Manager|the tool]].");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].target, "Projects");
        assert_eq!(l[1].target, "Fstab Manager");
        assert_eq!(l[1].label, "the tool");
    }

    #[test]
    fn ignores_code() {
        let text = "Use `[[Name]]` to link.\n\n```\n[[Not a link]]\n```\n\n[[Real]]\n";
        let l = find(text);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].target, "Real");
        assert_eq!(&text[l[0].span.clone()], "[[Real]]");
    }

    #[test]
    fn ignores_empty_and_multiline() {
        assert!(find("[[ ]] and [[a\nb]]").is_empty());
    }

    #[test]
    fn keys_match() {
        assert_eq!(key("Fstab  Manager"), key("fstab-manager"));
    }
}
