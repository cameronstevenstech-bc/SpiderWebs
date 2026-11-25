//! A small example site, used by "New site" so people have something to explore.

use std::fs;
use std::io;
use std::path::Path;

const FILES: &[(&str, &str)] = &[
    ("site.yaml", "name: My SpiderWebs Site\nhome: index.md\n"),
    (
        "index.md",
        "# Welcome\n\nThis is the home page. Read [[About]] or see my [[Projects]].\n\nType `[[` in the editor to link to another page, or to create a new one.\n",
    ),
    (
        "about.md",
        "---\nmenu: true\nmenu_order: 1\ndescription: Who I am and what I do.\n---\n# About\n\nA few words about me. Back to [[Welcome|the home page]].\n",
    ),
    (
        "projects.md",
        "---\nmenu: true\nmenu_order: 2\n---\n# Projects\n\n- [[Fstab Manager]]\n- [[Garden Notes]] (not written yet: click it in the spiderweb to create it)\n",
    ),
    (
        "projects/fstab-manager.md",
        "---\nmenu: true\n---\n# Fstab Manager\n\nA small Linux tool. Part of my [[Projects]].\n\n| Feature | Status |\n|---|---|\n| Backup | Done |\n| Restore | Done |\n",
    ),
    (
        "rates.md",
        "---\nstatus: draft\n---\n# Rates\n\nNot ready yet, and nothing links here, so it shows as an orphan.\n",
    ),
];

/// Create the example site in `dir`, which must be empty or not exist yet.
pub fn create(dir: &Path) -> io::Result<()> {
    if dir.exists() && fs::read_dir(dir)?.next().is_some() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is not empty", dir.display())));
    }
    for (path, text) in FILES {
        let p = dir.join(path);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, text)?;
    }
    fs::create_dir_all(dir.join("assets"))?;
    Ok(())
}
