//! `spiderwebs` command-line tool: test the core and the preview server before the app exists.
//!
//! ```text
//! spiderwebs new   <folder>            create a small example site
//! spiderwebs check <folder>            list pages, levels, links and problems
//! spiderwebs build <folder>            write the finished site to <folder>/.spiderwebs/build
//! spiderwebs serve <folder> [--share]  build, preview at http://<name>.localhost:8080/, rebuild on save
//! ```

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use spiderwebs_core::{Site, build};
use spiderwebs_server::{PreviewServer, Reach};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("new") => folder(&args).and_then(new_site),
        Some("check") => folder(&args).and_then(check),
        Some("build") => folder(&args).and_then(|f| build_site(&f).map(|_| ())),
        Some("serve") => folder(&args).and_then(|f| serve(&f, args.iter().any(|a| a == "--share"))),
        _ => {
            eprintln!("usage: spiderwebs <new|check|build|serve> <folder> [--share]");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn folder(args: &[String]) -> Result<PathBuf, String> {
    args.get(1).map(PathBuf::from).ok_or_else(|| "give a site folder".to_string())
}

fn load(f: &Path) -> Result<Site, String> {
    Site::load(f).map_err(|e| format!("{}: {e}", f.display()))
}

fn check(f: PathBuf) -> Result<(), String> {
    let site = load(&f)?;
    let dist = site.click_distance();
    println!("{} pages", site.pages.len());
    println!("{:<34} {:<10} {:<8} {:>3} {:>3} {:>6}", "page", "level", "status", "in", "out", "clicks");
    for p in &site.pages {
        let level = match site.level(p.id) {
            Some(0) => "home".to_string(),
            Some(1) => "primary".into(),
            Some(2) => "secondary".into(),
            Some(3) => "tertiary".into(),
            Some(n) => format!("{n} deep"),
            None => "?".into(),
        };
        let status = if p.settings_error.is_some() { "error" } else if p.is_draft() { "draft" } else { "ready" };
        let clicks = dist[p.id].map(|d| d.to_string()).unwrap_or_else(|| "-".into());
        println!("{:<34} {:<10} {:<8} {:>3} {:>3} {:>6}", p.title, level, status, site.links_in(p.id), site.links_out(p.id), clicks);
    }
    let issues = site.issues();
    if issues.is_empty() {
        println!("\nNo problems found.");
    } else {
        println!("\nNeeds attention:");
        for i in &issues {
            println!("  - {}", site.describe(i));
        }
    }
    Ok(())
}

fn build_site(f: &Path) -> Result<(Site, PathBuf), String> {
    let site = load(f)?;
    let out = build::default_output(&site);
    let r = build::build(&site, &out).map_err(|e| e.to_string())?;
    println!("Built {} pages ({} drafts skipped) into {}", r.pages_written, r.drafts_skipped, out.display());
    for p in &r.held_back {
        println!("  held back (settings problem): {p}");
    }
    Ok((site, out))
}

fn serve(f: &Path, share: bool) -> Result<(), String> {
    let (site, out) = build_site(f)?;
    let reach = if share { Reach::Network } else { Reach::ThisComputer };
    let server = PreviewServer::start(reach, 8080)
        .or_else(|_| PreviewServer::start(reach, 0))
        .map_err(|e| format!("could not start the preview server: {e}"))?;
    let name_source = site
        .config
        .name
        .clone()
        .unwrap_or_else(|| f.canonicalize().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "site".into()));
    let name = server.add_site(&name_source, &out);
    println!("\nPreview: {}", server.local_url(&name));
    if let Some(code) = server.share_code() {
        println!("Sharing on this network on port {}. Reviewers open http://<this computer's IP>:{}/ and enter code {code}", server.port, server.port);
    }
    println!("Watching for changes. Press Ctrl+C to stop.");

    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
        if let Ok(ev) = ev {
            // Reading files is not a change; only creating, editing, renaming or deleting is.
            let is_change = matches!(ev.kind, notify::EventKind::Create(_) | notify::EventKind::Modify(_) | notify::EventKind::Remove(_));
            if !is_change {
                return;
            }
            let ours = ev.paths.iter().all(|p| p.components().any(|c| c.as_os_str() == ".spiderwebs"));
            if !ours {
                let _ = tx.send(());
            }
        }
    })
    .map_err(|e| e.to_string())?;
    watcher.watch(f, RecursiveMode::Recursive).map_err(|e| e.to_string())?;

    while rx.recv().is_ok() {
        // Let a burst of saves settle before rebuilding.
        while rx.recv_timeout(Duration::from_millis(300)).is_ok() {}
        match build_site(f) {
            Ok(_) => server.site_rebuilt(&name),
            Err(e) => eprintln!("rebuild failed: {e}"),
        }
    }
    Ok(())
}

fn new_site(f: PathBuf) -> Result<(), String> {
    spiderwebs_core::example::create(&f).map_err(|e| e.to_string())?;
    println!("Created an example site in {}", f.display());
    println!("Next: spiderwebs check {0}   then   spiderwebs serve {0}", f.display());
    Ok(())
}
