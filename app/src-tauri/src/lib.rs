//! SpiderWebs desktop app: the bridge between the interface (HTML/JS in `ui/`) and the
//! Rust core. Each `#[tauri::command]` below is something the interface can ask for.

use std::collections::HashSet;
use std::fs;
use std::net::UdpSocket;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use spiderwebs_core::frontmatter::{self, Status};
use spiderwebs_core::{Issue, Site, Target, build, example, inbox};
use spiderwebs_server::{PreviewServer, Reach};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

const PREVIEW_PORT: u16 = 8080;

#[derive(Default)]
struct AppState {
    site: Mutex<Option<OpenSite>>,
    server: Mutex<Option<PreviewServer>>,
}

struct OpenSite {
    root: PathBuf,
    name: String,
    _watcher: notify::RecommendedWatcher,
}

#[derive(Serialize)]
struct PageView {
    id: usize,
    title: String,
    path: String,
    url: String,
    folder: String,
    level: Option<usize>,
    parent: Option<usize>,
    status: &'static str,
    menu: bool,
    is_home: bool,
    links_in: usize,
    links_out: usize,
    clicks: Option<usize>,
    /// "ok", "orphan", "unwritten" (links to a page not written yet) or "error"
    health: &'static str,
}

#[derive(Serialize)]
struct LinkView {
    from: usize,
    /// The page linked to, or `None` when it isn't written yet.
    to: Option<usize>,
    name: String,
}

#[derive(Serialize)]
struct ShareView {
    code: String,
    address: String,
    /// The address with the code included. `None` if this computer isn't on a network.
    link: Option<String>,
    /// The same link as a QR code.
    qr: Option<QrView>,
}

#[derive(Serialize)]
struct QrView {
    /// Width and height in squares, including the blank margin scanners need.
    size: i32,
    /// SVG path data for the dark squares.
    path: String,
}

#[derive(Serialize)]
struct SiteView {
    root: String,
    name: String,
    /// The site's own name, for people to read.
    title: String,
    home: Option<usize>,
    pages: Vec<PageView>,
    links: Vec<LinkView>,
    issues: Vec<String>,
    preview_url: String,
    share: Option<ShareView>,
}

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Load and build the site, returning what the interface shows.
fn rebuild(root: &Path) -> Res<Site> {
    let site = Site::load(root).map_err(err)?;
    build::build(&site, &build::default_output(&site)).map_err(err)?;
    Ok(site)
}

fn view(site: &Site, name: &str, server: &PreviewServer) -> SiteView {
    let title = site.config.name.clone().unwrap_or_else(|| site.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let issues = site.issues();
    let clicks = site.click_distance();
    let orphans: HashSet<usize> = issues.iter().filter_map(|i| if let Issue::Orphan { page } = i { Some(*page) } else { None }).collect();
    let unwritten: HashSet<usize> = issues.iter().filter_map(|i| if let Issue::Unwritten { from, .. } = i { Some(*from) } else { None }).collect();
    let pages = site
        .pages
        .iter()
        .map(|p| PageView {
            id: p.id,
            title: p.title.clone(),
            path: p.path.clone(),
            url: p.url.clone(),
            folder: p.path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default(),
            level: site.level(p.id),
            parent: site.parents[p.id],
            status: if p.settings_error.is_some() { "error" } else if p.is_draft() { "draft" } else { "ready" },
            menu: p.settings.menu,
            is_home: Some(p.id) == site.home,
            links_in: site.links_in(p.id),
            links_out: site.links_out(p.id),
            clicks: clicks[p.id],
            health: if p.settings_error.is_some() {
                "error"
            } else if orphans.contains(&p.id) {
                "orphan"
            } else if unwritten.contains(&p.id) {
                "unwritten"
            } else {
                "ok"
            },
        })
        .collect();
    let links = site
        .links
        .iter()
        .map(|l| match &l.to {
            Target::Page(id) => LinkView { from: l.from, to: Some(*id), name: site.pages[*id].title.clone() },
            Target::Unwritten(n) => LinkView { from: l.from, to: None, name: n.clone() },
        })
        .collect();
    SiteView {
        root: site.root.display().to_string(),
        name: name.to_string(),
        title,
        home: site.home,
        pages,
        links,
        issues: issues.iter().map(|i| site.describe(i)).collect(),
        preview_url: server.local_url(name),
        share: server.share_code().map(|code| {
            let ip = lan_ip();
            let link = ip.as_ref().map(|ip| format!("http://{ip}:{}/?code={code}", server.port));
            ShareView {
                code: code.to_string(),
                address: format!("http://{}:{}/", ip.as_deref().unwrap_or("<this computer's address>"), server.port),
                qr: link.as_deref().and_then(qr),
                link,
            }
        }),
    }
}

/// Draw text as a QR code, with the standard margin of four squares.
fn qr(text: &str) -> Option<QrView> {
    const MARGIN: i32 = 4;
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let mut path = String::new();
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                path.push_str(&format!("M{},{}h1v1h-1z", x + MARGIN, y + MARGIN));
            }
        }
    }
    Some(QrView { size: code.size() + 2 * MARGIN, path })
}

/// This computer's address on the local network (no data is sent).
fn lan_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.1.1:80").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

fn ensure_server(state: &AppState, reach: Reach) -> Res<()> {
    let mut server = state.server.lock().unwrap();
    if server.as_ref().is_some_and(|s| s.reach == reach) {
        return Ok(());
    }
    let old_port = server.take().map(|old| {
        let port = old.port;
        old.stop();
        port
    });
    let mut start = PreviewServer::start(reach, PREVIEW_PORT);
    if old_port == Some(PREVIEW_PORT) {
        // The old server can take a moment to let go of the port. Wait for it, so the address
        // (and any firewall rule for it) stays the same when sharing starts or stops.
        for _ in 0..30 {
            if start.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
            start = PreviewServer::start(reach, PREVIEW_PORT);
        }
    }
    let s = start
        .or_else(|_| PreviewServer::start(reach, 0))
        .map_err(|e| format!("could not start the preview server: {e}"))?;
    *server = Some(s);
    Ok(())
}

/// The open site's folder, or an error if none is open.
fn root_of(state: &AppState) -> Res<PathBuf> {
    state.site.lock().unwrap().as_ref().map(|s| s.root.clone()).ok_or_else(|| "no site is open".into())
}

/// A page path from the interface, checked to stay inside the site folder.
fn page_file(root: &Path, rel: &str) -> Res<PathBuf> {
    let p = Path::new(rel);
    if !rel.ends_with(".md") || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("not a page path: {rel}"));
    }
    Ok(root.join(p))
}

fn current_view(state: &AppState) -> Res<SiteView> {
    let (root, name) = {
        let g = state.site.lock().unwrap();
        let s = g.as_ref().ok_or("no site is open")?;
        (s.root.clone(), s.name.clone())
    };
    let site = Site::load(&root).map_err(err)?;
    let server = state.server.lock().unwrap();
    Ok(view(&site, &name, server.as_ref().ok_or("preview server is not running")?))
}

#[tauri::command]
fn open_site(app: AppHandle, state: State<AppState>, path: String) -> Res<SiteView> {
    let root = PathBuf::from(&path).canonicalize().map_err(|e| format!("{path}: {e}"))?;
    let site = rebuild(&root)?;
    // Sharing is a choice made for one site, so opening a different one stops it.
    let same_site = state.site.lock().unwrap().as_ref().is_some_and(|s| s.root == root);
    let reach = if same_site { state.server.lock().unwrap().as_ref().map(|s| s.reach) } else { None };
    ensure_server(&state, reach.unwrap_or(Reach::ThisComputer))?;
    let name_source = site
        .config
        .name
        .clone()
        .unwrap_or_else(|| root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "site".into()));
    let name = state.server.lock().unwrap().as_ref().unwrap().add_site(&name_source, build::default_output(&site));
    let watcher = watch(app, root.clone(), name.clone())?;
    *state.site.lock().unwrap() = Some(OpenSite { root, name, _watcher: watcher });
    current_view(&state)
}

#[tauri::command]
fn new_site(app: AppHandle, state: State<AppState>, path: String) -> Res<SiteView> {
    example::create(Path::new(&path)).map_err(err)?;
    open_site(app, state, path)
}

#[tauri::command]
fn site_view(state: State<AppState>) -> Res<SiteView> {
    current_view(&state)
}

#[tauri::command]
fn read_page(state: State<AppState>, path: String) -> Res<String> {
    fs::read_to_string(page_file(&root_of(&state)?, &path)?).map_err(err)
}

#[tauri::command]
fn save_page(state: State<AppState>, path: String, text: String) -> Res<()> {
    let file = page_file(&root_of(&state)?, &path)?;
    // Write to a temporary file first, so a crash never leaves half a page.
    let tmp = file.with_extension("md.sw-tmp");
    fs::write(&tmp, text).map_err(err)?;
    fs::rename(&tmp, &file).map_err(err)
}

/// Create a page for a title (e.g. from an unwritten [[link]]). Returns its path.
#[tauri::command]
fn create_page(state: State<AppState>, title: String, folder: Option<String>) -> Res<String> {
    let root = root_of(&state)?;
    let site = Site::load(&root).map_err(err)?;
    if let Some(id) = site.find(&title) {
        return Ok(site.pages[id].path.clone());
    }
    let slug = spiderwebs_core::site::url_from_path(&format!("{title}.md")).trim_end_matches('/').to_string();
    let slug = if slug.is_empty() { "new-page".to_string() } else { slug };
    let rel = match folder.filter(|f| !f.is_empty()) {
        Some(f) => format!("{f}/{slug}.md"),
        None => format!("{slug}.md"),
    };
    let file = page_file(&root, &rel)?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(err)?;
    }
    if !file.exists() {
        fs::write(&file, format!("# {title}\n\n")).map_err(err)?;
        // Build now, so the preview finds the new page straight away. The page exists even if this
        // fails, and the watcher then reports the build problem.
        let _ = rebuild(&root);
    }
    Ok(rel)
}

/// Mark a page ready (it goes on the site) or draft (it doesn't). Returns the page's new text.
#[tauri::command]
fn set_status(state: State<AppState>, path: String, ready: bool) -> Res<String> {
    let root = root_of(&state)?;
    let text = fs::read_to_string(page_file(&root, &path)?).map_err(err)?;
    let text = frontmatter::with_status(&text, if ready { Status::Ready } else { Status::Draft })?;
    save_page(state, path, text.clone())?;
    // Build now, so the preview is right straight away.
    rebuild(&root)?;
    Ok(text)
}

// ---------- inbox ----------

/// The folder the Fernie Daily Telegram keeps its notes in.
const NOTES_FOLDER: &str = "Fernie Daily Telegram";

#[derive(Serialize)]
struct InboxView {
    folder: String,
    found: bool,
    notes: Vec<inbox::NoteView>,
}

fn notes_setting(app: &AppHandle) -> Res<PathBuf> {
    Ok(app.path().app_config_dir().map_err(err)?.join("notes-folder.txt"))
}

/// The folder the user chose, or the Telegram's own.
fn notes_folder(app: &AppHandle) -> Res<PathBuf> {
    if let Ok(chosen) = fs::read_to_string(notes_setting(app)?)
        && !chosen.trim().is_empty() {
            return Ok(PathBuf::from(chosen.trim()));
        }
    Ok(app.path().document_dir().or_else(|_| app.path().home_dir()).map_err(err)?.join(NOTES_FOLDER))
}

#[tauri::command]
fn inbox_list(app: AppHandle, state: State<AppState>) -> Res<InboxView> {
    let folder = notes_folder(&app)?;
    let found = folder.is_dir();
    let notes = if found { inbox::list(&folder, &root_of(&state)?).map_err(err)? } else { Vec::new() };
    Ok(InboxView { folder: folder.display().to_string(), found, notes })
}

#[tauri::command]
fn inbox_set_folder(app: AppHandle, path: String) -> Res<()> {
    let file = notes_setting(&app)?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(err)?;
    }
    fs::write(file, path).map_err(err)
}

#[tauri::command]
fn inbox_note(app: AppHandle, state: State<AppState>, id: String) -> Res<Vec<inbox::Part>> {
    inbox::read(&notes_folder(&app)?, &root_of(&state)?, &id).map_err(err)
}

#[tauri::command]
fn inbox_aside(app: AppHandle, state: State<AppState>, id: String, aside: bool) -> Res<()> {
    inbox::set_aside(&notes_folder(&app)?, &root_of(&state)?, &id, aside).map_err(err)
}

/// Open the note itself, in whatever program the user has for it.
#[tauri::command]
fn inbox_open(app: AppHandle, id: String) -> Res<()> {
    let file = inbox::locate_file(&notes_folder(&app)?, &id).map_err(err)?;
    app.opener().open_path(file.to_string_lossy(), None::<&str>).map_err(err)
}

/// Copy parts of a note into a new draft page or post, or onto the end of a page. Returns the page's path.
#[tauri::command]
fn inbox_use(app: AppHandle, state: State<AppState>, id: String, parts: Vec<String>, to: String, target: String) -> Res<String> {
    let root = root_of(&state)?;
    let to = match to.as_str() {
        "page" => inbox::Destination::Page(target),
        "post" => inbox::Destination::Post(target),
        _ => inbox::Destination::Append(target),
    };
    let path = inbox::use_parts(&notes_folder(&app)?, &Site::load(&root).map_err(err)?, &id, &parts, to).map_err(err)?;
    let _ = rebuild(&root);
    Ok(path)
}

/// Turn same-network sharing on or off.
#[tauri::command]
fn set_sharing(state: State<AppState>, on: bool) -> Res<SiteView> {
    let reach = if on { Reach::Network } else { Reach::ThisComputer };
    ensure_server(&state, reach)?;
    let (root, name) = {
        let g = state.site.lock().unwrap();
        let s = g.as_ref().ok_or("no site is open")?;
        (s.root.clone(), s.name.clone())
    };
    let site = rebuild(&root)?;
    state.server.lock().unwrap().as_ref().unwrap().add_site(&name, build::default_output(&site));
    current_view(&state)
}

/// Rebuild and tell the interface and open browsers whenever files in the site change,
/// whether edited here or in another program.
fn watch(app: AppHandle, root: PathBuf, name: String) -> Res<notify::RecommendedWatcher> {
    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
        let Ok(ev) = ev else { return };
        let is_change = matches!(ev.kind, notify::EventKind::Create(_) | notify::EventKind::Modify(_) | notify::EventKind::Remove(_));
        let ours = ev.paths.iter().all(|p| {
            p.components().any(|c| c.as_os_str() == ".spiderwebs") || p.to_string_lossy().ends_with(".sw-tmp")
        });
        if is_change && !ours {
            let _ = tx.send(());
        }
    })
    .map_err(err)?;
    watcher.watch(&root, RecursiveMode::Recursive).map_err(err)?;
    thread::spawn(move || {
        while rx.recv().is_ok() {
            while rx.recv_timeout(Duration::from_millis(300)).is_ok() {}
            let state = app.state::<AppState>();
            // Stop if another site was opened meanwhile.
            if state.site.lock().unwrap().as_ref().map(|s| &s.root) != Some(&root) {
                return;
            }
            match rebuild(&root) {
                Ok(_) => {
                    if let Some(s) = state.server.lock().unwrap().as_ref() {
                        s.site_rebuilt(&name);
                    }
                    let _ = app.emit("site-changed", ());
                }
                Err(e) => {
                    let _ = app.emit("build-error", e);
                }
            }
        }
    });
    Ok(watcher)
}

/// A site folder given on the command line (`spiderwebs-app ~/my-site`), if any.
#[tauri::command]
fn startup_site() -> Option<String> {
    std::env::args().nth(1).filter(|a| !a.starts_with('-'))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            open_site, new_site, site_view, read_page, save_page, create_page, set_status, set_sharing, startup_site,
            inbox_list, inbox_set_folder, inbox_note, inbox_aside, inbox_open, inbox_use
        ])
        .run(tauri::generate_context!())
        .expect("error while running SpiderWebs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_paths_stay_inside() {
        let root = Path::new("/site");
        assert!(page_file(root, "about.md").is_ok());
        assert!(page_file(root, "projects/x.md").is_ok());
        assert!(page_file(root, "../etc/passwd.md").is_err());
        assert!(page_file(root, "/etc/x.md").is_err());
        assert!(page_file(root, "notes.txt").is_err());
    }
}
