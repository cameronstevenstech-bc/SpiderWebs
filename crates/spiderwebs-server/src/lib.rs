//! SpiderWebs local preview server.
//!
//! Serves each site's built HTML at `http://<site>.localhost:<port>/`, behaving like a
//! simple web host: clean URLs, a 404 page, correct file types. Pages reload in the
//! browser when the site is rebuilt.
//!
//! Optional same-network sharing: when started with `Reach::Network`, other devices on
//! the same Wi-Fi can view the sites, but only after entering a short share code.
//! Everything is view-only; the server never writes files.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use tiny_http::{Header, Method, Request, Response, Server};

/// Who can reach the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Only this computer.
    ThisComputer,
    /// This computer, plus devices on the same network that have the share code.
    Network,
}

struct SiteEntry {
    dir: PathBuf,
    version: u64,
}

struct Inner {
    sites: RwLock<BTreeMap<String, SiteEntry>>,
    share_code: Option<String>,
}

pub struct PreviewServer {
    inner: Arc<Inner>,
    server: Arc<Server>,
    workers: Vec<JoinHandle<()>>,
    pub port: u16,
    pub reach: Reach,
}

const RELOAD_SCRIPT: &str = "<script>(function(){var v=null;setInterval(function(){fetch('/__spiderwebs/version',{cache:'no-store'}).then(function(r){return r.text()}).then(function(t){if(v!==null&&t!==v)location.reload();v=t}).catch(function(){})},1000)})();</script>";

impl PreviewServer {
    /// Start the server. `port` 0 picks any free port.
    pub fn start(reach: Reach, port: u16) -> io::Result<PreviewServer> {
        let host = match reach {
            Reach::ThisComputer => "127.0.0.1",
            Reach::Network => "0.0.0.0",
        };
        let server = Server::http(format!("{host}:{port}")).map_err(io::Error::other)?;
        let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(port);
        let share_code = (reach == Reach::Network).then(new_share_code);
        let inner = Arc::new(Inner { sites: RwLock::new(BTreeMap::new()), share_code });
        let server = Arc::new(server);
        let workers = (0..4)
            .map(|_| {
                let server = Arc::clone(&server);
                let inner = Arc::clone(&inner);
                thread::spawn(move || {
                    for request in server.incoming_requests() {
                        let _ = handle(&inner, request);
                    }
                })
            })
            .collect();
        Ok(PreviewServer { inner, server, workers, port, reach })
    }

    /// Serve a built site under a short name (becomes `<name>.localhost`).
    pub fn add_site(&self, name: &str, built_dir: impl Into<PathBuf>) -> String {
        let name = site_name(name);
        let mut sites = self.inner.sites.write().unwrap();
        let version = sites.get(&name).map(|s| s.version + 1).unwrap_or(1);
        sites.insert(name.clone(), SiteEntry { dir: built_dir.into(), version });
        name
    }

    /// Tell open browsers that a site was rebuilt, so they reload.
    pub fn site_rebuilt(&self, name: &str) {
        if let Some(s) = self.inner.sites.write().unwrap().get_mut(&site_name(name)) {
            s.version += 1;
        }
    }

    /// The address to open on this computer.
    pub fn local_url(&self, name: &str) -> String {
        format!("http://{}.localhost:{}/", site_name(name), self.port)
    }

    /// The share code reviewers must enter, when sharing on the network.
    pub fn share_code(&self) -> Option<&str> {
        self.inner.share_code.as_deref()
    }

    /// Stop serving and wait for the workers to finish.
    pub fn stop(self) {
        self.server.unblock();
        for _ in 1..self.workers.len() {
            self.server.unblock();
        }
        for w in self.workers {
            let _ = w.join();
        }
    }
}

/// `My Site!` → `my-site`
pub fn site_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s = s.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "site".into() } else { s }
}

fn new_share_code() -> String {
    format!("{:06}", rand::random_range(0..1_000_000u32))
}

fn handle(inner: &Inner, request: Request) -> io::Result<()> {
    if *request.method() != Method::Get && *request.method() != Method::Head {
        return request.respond(Response::from_string("Read-only preview").with_status_code(405));
    }
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));

    // Visitors from other devices need the share code.
    if !is_local(request.remote_addr()) {
        let Some(code) = &inner.share_code else {
            return request.respond(Response::from_string("Not shared").with_status_code(403));
        };
        let has_cookie = header(&request, "Cookie").is_some_and(|c| c.split(';').any(|p| p.trim() == format!("sw_share={code}")));
        let given = query.split('&').find_map(|kv| kv.strip_prefix("code=")).map(|c| c.trim());
        if given == Some(code.as_str()) {
            // `Lax`, not `Strict`: a scanned QR code opens the link from another app, and browsers
            // can hold back a `Strict` cookie then, which would ask for the code again.
            let resp = Response::empty(303)
                .with_header(hdr("Location", path))
                .with_header(hdr("Set-Cookie", &format!("sw_share={code}; Path=/; HttpOnly; SameSite=Lax")));
            return request.respond(resp);
        }
        if !has_cookie {
            let wrong = given.is_some();
            return request.respond(html_response(code_page(wrong), 401));
        }
    }

    let host = header(&request, "Host").unwrap_or_default();
    let (dir, version) = {
        let sites = inner.sites.read().unwrap();
        let wanted = host.split(':').next().unwrap_or("").strip_suffix(".localhost").map(site_name);
        let entry = match wanted.as_deref().and_then(|n| sites.get(n)) {
            Some(e) => Some(e),
            // Plain localhost or an IP address (other devices): the only site, or the first.
            None => sites.values().next(),
        };
        match entry {
            Some(e) => (e.dir.clone(), e.version),
            None => return request.respond(html_response(simple_page("No site is being previewed."), 404)),
        }
    };

    if path == "/__spiderwebs/version" {
        return request.respond(Response::from_string(version.to_string()).with_header(hdr("Cache-Control", "no-store")));
    }

    match resolve(&dir, path) {
        Resolved::File(file) => serve_file(request, &file, 200),
        Resolved::Redirect(to) => request.respond(Response::empty(301).with_header(hdr("Location", &to))),
        Resolved::NotFound => {
            let page = dir.join("404.html");
            if page.is_file() {
                serve_file(request, &page, 404)
            } else {
                request.respond(html_response(simple_page("Page not found."), 404))
            }
        }
    }
}

enum Resolved {
    File(PathBuf),
    Redirect(String),
    NotFound,
}

/// Map a URL path to a file inside `dir`, never outside it.
fn resolve(dir: &Path, url_path: &str) -> Resolved {
    let decoded = percent_decode(url_path);
    let rel = Path::new(decoded.trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Resolved::NotFound;
    }
    let candidate = dir.join(rel);
    let Ok(root) = dir.canonicalize() else { return Resolved::NotFound };
    let inside = |p: &Path| p.canonicalize().map(|c| c.starts_with(&root)).unwrap_or(false);
    if candidate.is_file() && inside(&candidate) {
        return Resolved::File(candidate);
    }
    if candidate.is_dir() && inside(&candidate) {
        if !url_path.ends_with('/') {
            return Resolved::Redirect(format!("{url_path}/"));
        }
        let index = candidate.join("index.html");
        if index.is_file() {
            return Resolved::File(index);
        }
    }
    Resolved::NotFound
}

fn serve_file(request: Request, file: &Path, status: u16) -> io::Result<()> {
    let bytes = fs::read(file)?;
    let mime = mime_for(file);
    let body = if mime.starts_with("text/html") {
        let text = String::from_utf8_lossy(&bytes);
        let injected = match text.rfind("</body>") {
            Some(i) => format!("{}{}{}", &text[..i], RELOAD_SCRIPT, &text[i..]),
            None => format!("{text}{RELOAD_SCRIPT}"),
        };
        injected.into_bytes()
    } else {
        bytes
    };
    let resp = Response::from_data(body)
        .with_status_code(status)
        .with_header(hdr("Content-Type", mime))
        .with_header(hdr("Cache-Control", "no-store"))
        .with_header(hdr("X-Content-Type-Options", "nosniff"));
    request.respond(resp)
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn is_local(addr: Option<&SocketAddr>) -> bool {
    match addr.map(|a| a.ip()) {
        Some(IpAddr::V4(ip)) => ip.is_loopback(),
        Some(IpAddr::V6(ip)) => ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
        None => false,
    }
}

fn header(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}

fn hdr(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn html_response(body: String, status: u16) -> Response<io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(status)
        .with_header(hdr("Content-Type", "text/html; charset=utf-8"))
}

fn simple_page(message: &str) -> String {
    format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>SpiderWebs preview</title><body style=\"font-family:system-ui;max-width:32rem;margin:4rem auto;padding:0 1rem\"><p>{message}</p></body></html>")
}

fn code_page(wrong: bool) -> String {
    let note = if wrong { "<p style=\"color:#A23E00\">That code didn't match. Check it and try again.</p>" } else { "" };
    format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Enter share code</title><body style=\"font-family:system-ui;max-width:28rem;margin:4rem auto;padding:0 1rem\"><h1>SpiderWebs preview</h1><p>Enter the 6-digit share code shown on the owner's screen.</p>{note}<form method=\"get\"><label for=\"code\">Share code</label><br><input id=\"code\" name=\"code\" inputmode=\"numeric\" autocomplete=\"one-time-code\" maxlength=\"6\" style=\"font-size:1.5rem;width:9rem;padding:.4rem;margin:.5rem 0\"> <button style=\"font-size:1rem;padding:.6rem 1rem\">View site</button></form></body></html>")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    fn get(port: u16, host: &str, path: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
        let mut buf = String::new();
        s.read_to_string(&mut buf).unwrap();
        let status = buf[9..12].parse().unwrap();
        (status, buf)
    }

    fn sample_dir() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("index.html"), "<html><body>Home</body></html>").unwrap();
        fs::create_dir(d.path().join("about")).unwrap();
        fs::write(d.path().join("about/index.html"), "<html><body>About</body></html>").unwrap();
        fs::write(d.path().join("404.html"), "<html><body>Missing</body></html>").unwrap();
        fs::write(d.path().join("style.css"), "body{}").unwrap();
        d
    }

    #[test]
    fn serves_clean_urls_and_404() {
        let d = sample_dir();
        let srv = PreviewServer::start(Reach::ThisComputer, 0).unwrap();
        srv.add_site("My Site", d.path());
        let p = srv.port;
        let (s, body) = get(p, &format!("my-site.localhost:{p}"), "/");
        assert_eq!(s, 200);
        assert!(body.contains("Home") && body.contains("__spiderwebs/version"));
        assert_eq!(get(p, "my-site.localhost", "/about").0, 301);
        assert!(get(p, "my-site.localhost", "/about/").1.contains("About"));
        let (s, body) = get(p, "my-site.localhost", "/nope/");
        assert_eq!(s, 404);
        assert!(body.contains("Missing"));
        assert!(get(p, "my-site.localhost", "/style.css").1.contains("text/css"));
        assert_eq!(get(p, "my-site.localhost", "/../../etc/passwd").0, 404);
        assert_eq!(get(p, "my-site.localhost", "/%2e%2e/%2e%2e/etc/passwd").0, 404);
        srv.stop();
    }

    #[test]
    fn version_changes_on_rebuild() {
        let d = sample_dir();
        let srv = PreviewServer::start(Reach::ThisComputer, 0).unwrap();
        srv.add_site("a", d.path());
        let v1 = get(srv.port, "a.localhost", "/__spiderwebs/version").1;
        srv.site_rebuilt("a");
        let v2 = get(srv.port, "a.localhost", "/__spiderwebs/version").1;
        assert_ne!(v1.lines().last(), v2.lines().last());
        srv.stop();
    }

    #[test]
    fn network_mode_has_a_code() {
        let srv = PreviewServer::start(Reach::Network, 0).unwrap();
        let code = srv.share_code().unwrap().to_string();
        assert_eq!(code.len(), 6);
        srv.stop();
    }

    #[test]
    fn names() {
        assert_eq!(site_name("cstevens.ca"), "cstevens-ca");
        assert_eq!(site_name("!!"), "site");
    }
}
