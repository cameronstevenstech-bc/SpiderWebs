// SpiderWebs interface. Talks to the Rust side through Tauri commands.
"use strict";

const T = window.__TAURI__;
const invoke = (cmd, args) => T.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

let site = null;          // SiteView from Rust
let current = null;       // path of the page in the editor
let dirty = false;
let saveTimer = null;
let view = "editor";
let suggest = { open: false, items: [], sel: 0, start: 0, range: null };
let mode = "visual";      // "visual" (what you see is what you get) or "markdown"
let visual = null;        // the visual editor, when its bundle loaded
let frontMatter = "";     // page settings block, kept aside while editing visually
let dismissedAt = -1;     // where Esc closed the [[ suggestions in visual mode

// Named in style.css, so they follow the light and dark themes.
const COLOURS = { ok: "var(--ok)", warn: "var(--warn)", bad: "var(--bad)", grey: "var(--muted)" };
const SECTION_COLOURS = ["var(--c1)", "var(--c2)", "var(--c3)", "var(--c4)", "var(--c5)", "var(--c6)", "var(--c7)"];
const LEVEL_COLOURS = ["var(--text)", "var(--c1)", "var(--c2)", "var(--c3)", "var(--c6)"];

// ---------- helpers ----------
function toast(msg, ms = 3200) {
  const t = $("toast");
  t.textContent = msg;
  t.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (t.hidden = true), ms);
}
function storage(key, value) {
  try {
    if (value === undefined) return localStorage.getItem(key);
    localStorage.setItem(key, value);
  } catch (_) { return null; }
}
const pageByPath = (p) => site?.pages.find((x) => x.path === p);
const pageById = (id) => site?.pages[id];
const previewPort = () => /:(\d+)\/?$/.exec(site?.preview_url || "")?.[1] ?? 8080;
const previewBase = () => `http://127.0.0.1:${previewPort()}/`;
const levelName = (l) => (l === 0 ? "Home" : ["", "Primary", "Secondary", "Tertiary"][l] || (l == null ? "Unlinked" : `${l} deep`));

// ---------- start ----------
async function openSite(path) {
  try {
    site = await invoke("open_site", { path });
    storage("lastSite", path);
    showWorkspace();
    const home = site.home != null ? pageById(site.home) : site.pages[0];
    if (home) await selectPage(home.path);
    render();
    loadInbox(false);
  } catch (e) {
    $("start-error").textContent = String(e);
  }
}

function showWorkspace() {
  $("start").hidden = true;
  $("workspace").hidden = false;
  $("tabs").hidden = false;
  $("topbar-right").hidden = false;
  $("site-button").hidden = false;
}

$("open-button").onclick = async () => {
  const path = await invoke("plugin:dialog|open", { options: { directory: true, title: "Open a site folder" } });
  if (path) openSite(path);
};
$("new-button").onclick = async () => {
  const path = await invoke("plugin:dialog|save", { options: { title: "Name the new site folder", defaultPath: "my-site" } });
  if (!path) return;
  try {
    site = await invoke("new_site", { path });
    storage("lastSite", path);
    showWorkspace();
    await selectPage(pageById(site.home ?? 0).path);
    render();
  } catch (e) {
    $("start-error").textContent = String(e);
  }
};
$("site-button").onclick = () => $("open-button").onclick();

// ---------- rendering ----------
function render() {
  if (!site) return;
  $("site-button").textContent = site.title + " ▾";
  const sharing = !!site.share;
  $("sitelink").classList.toggle("sharing", sharing);
  const shareLabel = sharing ? "Sharing on this network. Click to show the QR code, or to stop sharing" : "Share with people on the same Wi-Fi, using a QR code";
  $("share-button").title = shareLabel;
  $("share-button").setAttribute("aria-label", shareLabel);
  $("server-pill").title = "Open this page in your browser\n(Shift+click or right-click for sharing)";
  $("server-text").textContent = site.preview_url.replace(/^http:\/\//, "").replace(/\/$/, "") + (sharing ? " · Sharing" : " ↗");
  renderTree();
  renderSide();
  renderStatus();
  refreshChips();
  if (view === "files") renderFiles();
  if (view === "web") renderWeb();
}

function hierarchyOrder() {
  const kids = new Map();
  site.pages.forEach((p) => {
    const k = p.parent ?? -1;
    if (!kids.has(k)) kids.set(k, []);
    kids.get(k).push(p);
  });
  for (const list of kids.values()) list.sort((a, b) => a.title.localeCompare(b.title));
  const out = [];
  const seen = new Set();
  const walk = (p) => {
    if (seen.has(p.id)) return;
    seen.add(p.id);
    out.push(p);
    (kids.get(p.id) || []).forEach(walk);
  };
  if (site.home != null) walk(pageById(site.home));
  site.pages.forEach((p) => walk(p));
  return out;
}

function badge(p) {
  if (p.status === "error") return '<span class="badge error" title="The settings at the top of this page have a mistake">× settings</span>';
  if (p.health === "orphan") return '<span class="badge orphan" title="No other page links here, so visitors may not find it">! orphan</span>';
  if (p.status === "draft") return '<span class="badge draft" title="Still a draft, so it isn’t published or shared">draft</span>';
  if (p.health === "unwritten") return '<span class="badge unwritten" title="This page links to a page you haven’t written yet">gap</span>';
  return "";
}

function renderTree() {
  const ul = $("tree");
  ul.innerHTML = hierarchyOrder()
    .map((p) => {
      const indent = 8 + Math.min(p.level ?? 0, 4) * 16;
      const icon = p.is_home ? "⌂ " : "";
      return `<li><button data-path="${esc(p.path)}" class="${p.path === current ? "current" : ""}" style="padding-left:${indent}px" title="Open ${esc(p.title)} (${esc(p.path)})"><span class="t">${icon}${esc(p.title)}</span>${badge(p)}<span class="n" title="${p.links_in === 1 ? "1 link leads" : p.links_in + " links lead"} to this page">${p.links_in}</span></button></li>`;
    })
    .join("");
  ul.querySelectorAll("button").forEach((b) => (b.onclick = () => openPage(b.dataset.path)));
  const ready = site.pages.filter((p) => p.status === "ready").length;
  $("summary").innerHTML = `${site.pages.length} pages · ${site.links.length} links · ${ready} ready to publish` +
    (site.issues.length ? `<br><span style="color:var(--warn-text)">${site.issues.length} need attention</span>` : "");
}

function renderSide() {
  const p = pageByPath(current);
  const draft = p?.status === "draft";
  $("draft-note").hidden = !draft;
  $("preview").hidden = draft;
  const inList = $("links-in"), outList = $("links-out");
  if (!p) { inList.innerHTML = outList.innerHTML = ""; return; }
  const from = [...new Set(site.links.filter((l) => l.to === p.id && l.from !== p.id).map((l) => l.from))];
  inList.innerHTML = from.length
    ? from.map((id) => `<li><button data-path="${esc(pageById(id).path)}" title="Open this page">${esc(pageById(id).title)}</button></li>`).join("")
    : '<li class="empty">No page links here yet.</li>';
  const outs = site.links.filter((l) => l.from === p.id);
  const uniq = [];
  outs.forEach((l) => { if (!uniq.some((u) => u.to === l.to && u.name === l.name)) uniq.push(l); });
  outList.innerHTML = uniq.length
    ? uniq.map((l) => l.to != null
        ? `<li><button data-path="${esc(pageById(l.to).path)}" title="Open this page">${esc(pageById(l.to).title)}</button></li>`
        : `<li class="missing"><button data-create="${esc(l.name)}" title="This page isn’t written yet. Click to create it">${esc(l.name)} · create</button></li>`).join("")
    : '<li class="empty">This page links to no other page.</li>';
  document.querySelectorAll(".linklist button").forEach((b) => {
    b.onclick = () => (b.dataset.path ? openPage(b.dataset.path) : createPage(b.dataset.create));
  });
  $("issues").innerHTML = site.issues.length ? site.issues.map((i) => `<li>${esc(i)}</li>`).join("") : '<li class="empty" style="border:0;background:none">Nothing. Nice.</li>';
}

function renderStatus() {
  const p = pageByPath(current);
  if (!p) { $("statusbar").innerHTML = ""; $("crumbs").innerHTML = ""; return; }
  const text = $("editor").value;
  const words = (text.replace(/^---[\s\S]*?\n---\n/, "").match(/\S+/g) || []).length;
  const state = dirty ? '<span class="saving">Saving…</span>' : '<span class="saved">Saved</span>';
  $("statusbar").innerHTML = `<span>${levelName(p.level)}${p.parent != null ? " · parent: " + esc(pageById(p.parent).title) : ""}</span>${p.status === "error" ? "<span>Settings problem</span>" : `<button id="status-toggle" title="${p.status === "draft" ? "This page isn’t on your site. Click to put it there" : "This page is on your site. Click to take it off and keep it as a draft"}">${p.status === "draft" ? "Draft · mark as ready" : "Ready · make it a draft"}</button>`}<span>${words} words</span><span>${p.links_out} links out · ${p.links_in} in</span><span class="file">${esc(p.path)}</span>${state}`;
  if ($("status-toggle")) $("status-toggle").onclick = () => setStatus(p.status === "draft");
  const chain = [];
  let c = p;
  while (c && c.parent != null && chain.length < 8) { c = pageById(c.parent); chain.unshift(esc(c.title)); }
  $("crumbs").innerHTML = (chain.length ? `<span>${chain.join(" › ")} ›&nbsp;</span>` : "") + `<b>${esc(p.title)}</b>`;
  $("crumbs").title = $("crumbs").textContent;
}

async function setStatus(ready) {
  try {
    if (dirty) await saveNow();
    const path = current;
    $("editor").value = await invoke("set_status", { path, ready });
    [frontMatter] = splitFront($("editor").value);
    site = await invoke("site_view");
    const p = pageByPath(path);
    if (p) $("preview").src = previewBase() + p.url;
    render();
    toast(ready ? "Ready: this page is now on your site" : "Draft: this page is off your site");
  } catch (e) { toast(String(e), 6000); }
}
$("draft-ready").onclick = () => setStatus(true);

function renderFiles() {
  $("files-body").innerHTML = hierarchyOrder()
    .map((p) => `<tr data-path="${esc(p.path)}"><td>${p.is_home ? "⌂ " : ""}${esc(p.title)}</td><td class="file">${esc(p.path)}</td><td>${levelName(p.level)}</td><td>${p.status}</td><td>${p.menu ? "Yes" : "—"}</td><td class="num">${p.links_in}</td><td class="num">${p.links_out}</td><td class="num">${p.clicks ?? "—"}</td><td>${{ ok: "OK", orphan: "! Orphan", unwritten: "Links to unwritten", error: "× Settings problem" }[p.health]}</td></tr>`)
    .join("");
  $("files-body").querySelectorAll("tr").forEach((tr) => (tr.onclick = () => openPage(tr.dataset.path)));
}

// ---------- spiderweb ----------
function renderWeb() {
  const svg = $("web");
  const W = Math.max(svg.clientWidth, 600), H = Math.max(svg.clientHeight, 480);
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
  const colourBy = $("colour-by").value, arrange = $("arrange-by").value;

  // Nodes: real pages plus one ghost node per unwritten page name.
  const nodes = site.pages.map((p) => ({ ...p, ghost: false }));
  const ghostIndex = new Map();
  site.links.filter((l) => l.to == null).forEach((l) => {
    const key = l.name.toLowerCase();
    if (!ghostIndex.has(key)) {
      ghostIndex.set(key, nodes.length);
      nodes.push({ id: nodes.length, title: l.name, ghost: true, from: l.from });
    }
  });
  // Rings: real pages first, unreachable pages on the outer ring, then each ghost one ring beyond its source.
  nodes.forEach((n) => { if (!n.ghost) n.ring = (arrange === "clicks" ? n.clicks : n.level) ?? -1; });
  const maxReal = Math.max(0, ...nodes.filter((n) => !n.ghost).map((n) => n.ring));
  nodes.forEach((n) => { if (!n.ghost && n.ring < 0) n.ring = maxReal + 1; });
  nodes.forEach((n) => { if (n.ghost) n.ring = nodes[n.from].ring + 1; });
  const maxRing = Math.max(1, ...nodes.map((n) => n.ring));
  const cx = W / 2, cy = H / 2, step = (Math.min(W, H) / 2 - 50) / maxRing;

  // Place rings outward; each node sits near the node it hangs from.
  const anchor = (n) => {
    if (n.ghost) return nodes[n.from];
    if (arrange === "level" && n.parent != null) return nodes[n.parent];
    const src = site.links.find((l) => l.to === n.id && nodes[l.from].ring < n.ring);
    return src ? nodes[src.from] : null;
  };
  for (let r = 0; r <= maxRing; r++) {
    const ringNodes = nodes.filter((n) => n.ring === r);
    ringNodes.forEach((n) => { const a = anchor(n); n.sortAngle = a && a.angle != null ? a.angle : 0; });
    ringNodes.sort((a, b) => a.sortAngle - b.sortAngle || String(a.title).localeCompare(b.title));
    ringNodes.forEach((n, i) => {
      if (r === 0) { n.x = cx; n.y = cy; n.angle = 0; return; }
      n.angle = -Math.PI / 2 + (2 * Math.PI * i) / ringNodes.length + (r % 2 ? 0 : Math.PI / ringNodes.length);
      n.x = cx + Math.cos(n.angle) * step * r;
      n.y = cy + Math.sin(n.angle) * step * r;
    });
  }

  const folders = [...new Set(site.pages.map((p) => p.folder))].sort();
  const fill = (n) => {
    if (n.ghost) return "none";
    if (colourBy === "health") return { ok: COLOURS.ok, unwritten: COLOURS.ok, orphan: COLOURS.warn, error: COLOURS.bad }[n.health];
    if (colourBy === "status") return n.status === "draft" ? "none" : n.status === "error" ? COLOURS.bad : COLOURS.ok;
    if (colourBy === "level") return LEVEL_COLOURS[Math.min(n.level ?? 4, 4)];
    return SECTION_COLOURS[folders.indexOf(n.folder) % SECTION_COLOURS.length];
  };

  let s = "";
  for (let r = 1; r <= maxRing; r++) s += `<circle cx="${cx}" cy="${cy}" r="${step * r}" fill="none" stroke="var(--web-ring)"/>`;
  const drawn = new Set();
  site.links.forEach((l) => {
    const a = nodes[l.from];
    const b = l.to != null ? nodes[l.to] : nodes[ghostIndex.get(l.name.toLowerCase())];
    const key = [a.id, b.id].sort().join("-");
    if (a === b || drawn.has(key)) return;
    drawn.add(key);
    s += `<line x1="${a.x}" y1="${a.y}" x2="${b.x}" y2="${b.y}" stroke="var(--web-line)" stroke-width="1.4"${b.ghost ? ' stroke-dasharray="5 5"' : ""}/>`;
  });
  nodes.forEach((n) => {
    const r = n.is_home ? 16 : 9;
    const f = fill(n);
    const hollow = f === "none" || (n.status === "draft" && colourBy !== "status");
    const stroke = n.ghost ? COLOURS.grey : hollow ? (f === "none" ? COLOURS.grey : f) : f;
    const mark = !n.ghost && colourBy === "health" ? (n.health === "orphan" ? "!" : n.health === "error" ? "×" : "") : "";
    const below = n.y >= cy - 1;
    s += `<g class="node" data-id="${n.id}" data-ghost="${n.ghost}" tabindex="0" role="button" aria-label="${esc(n.title)}">` +
      `<circle class="main" cx="${n.x}" cy="${n.y}" r="${r}" fill="${hollow ? "var(--bg)" : f}" stroke="${stroke}" stroke-width="${n.ghost || hollow ? 2 : 1}"${n.ghost ? ' stroke-dasharray="3 3"' : ""}/>` +
      (n.health === "unwritten" && colourBy === "health" ? `<circle cx="${n.x}" cy="${n.y}" r="${r + 4}" fill="none" stroke="${COLOURS.warn}" stroke-width="1.5"/>` : "") +
      (mark ? `<text x="${n.x}" y="${n.y + 4}" text-anchor="middle" font-size="12" font-weight="700" fill="${hollow ? "var(--text)" : "var(--on-node)"}">${mark}</text>` : "") +
      `<text x="${n.x}" y="${below ? n.y + r + 15 : n.y - r - 7}" text-anchor="middle" font-size="12" fill="${n.ghost ? "var(--muted)" : "var(--text)"}"${n.is_home ? ' font-weight="700"' : ""}>${esc(n.title)}${n.ghost ? " (not written)" : ""}</text></g>`;
  });
  svg.innerHTML = s;
  svg.querySelectorAll(".node").forEach((g) => {
    const go = () => {
      const n = nodes[+g.dataset.id];
      if (n.ghost) createPage(n.title, pageById(n.from)?.folder);
      else { setView("editor"); openPage(n.path); }
    };
    g.onclick = go;
    g.onkeydown = (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); go(); } };
  });

  const L = (c, t, extra = "") => `<span><i style="background:${c};${extra}"></i>${t}</span>`;
  $("legend").innerHTML = {
    health: L(COLOURS.ok, "OK") + L(COLOURS.warn, "! Orphan") + L(COLOURS.bad, "× Settings problem") + L("transparent", "Not written", `border:2px dashed ${COLOURS.grey}`),
    status: L(COLOURS.ok, "Ready") + L("transparent", "Draft", `border:2px solid ${COLOURS.grey}`),
    level: ["Home", "Primary", "Secondary", "Tertiary"].map((t, i) => L(LEVEL_COLOURS[i], t)).join(""),
    section: folders.map((f, i) => L(SECTION_COLOURS[i % SECTION_COLOURS.length], f || "top level")).join(""),
  }[colourBy];
}
$("colour-by").onchange = renderWeb;
$("arrange-by").onchange = renderWeb;
window.addEventListener("resize", () => view === "web" && renderWeb());

// ---------- views ----------
function setView(v) {
  view = v;
  document.querySelectorAll(".tab").forEach((t) => t.classList.toggle("active", t.dataset.view === v));
  ["editor", "web", "files", "inbox"].forEach((x) => ($(`view-${x}`).hidden = x !== v));
  $("side").hidden = v === "inbox"; // the notes need the room
  if (v === "inbox") { if (dirty) saveNow(); loadInbox(); }
  render();
}
document.querySelectorAll(".tab").forEach((t) => (t.onclick = () => setView(t.dataset.view)));

// ---------- visual and Markdown modes ----------
// The textarea always holds the full page text (settings block + Markdown) and is what gets saved.
// In visual mode the settings block is kept aside and only the Markdown body is edited.
function splitFront(text) {
  const m = /^---\r?\n[\s\S]*?\r?\n---[ \t]*(?:\r?\n|$)(?:[ \t]*\r?\n)*/.exec(text);
  return m ? [m[0], text.slice(m[0].length)] : ["", text];
}

async function initVisual() {
  if (!window.SWEditor) { $("modes").hidden = true; return; }
  try {
    visual = await SWEditor.create($("visual"), {
      onChange: (md) => {
        $("editor").value = frontMatter + md;
        markDirty();
        if (!storage("tidyNoticeShown")) {
          storage("tidyNoticeShown", "1");
          toast("Visual mode writes the Markdown in a standard style (for example, * bullets become -). The published page looks the same.", 8000);
        }
      },
      onWikiQuery: visualSuggest,
      onActive: (on) => { if (mode === "visual") lightTools(on); },
      isWritten: (target) => !!findPage(target),
      onKey: handleKey,
    });
  } catch (e) {
    console.error(e);
    visual = null;
    $("modes").hidden = true;
    toast("The visual editor didn't start, so pages open as Markdown.", 6000);
  }
}

function loadVisual() {
  const [fm, body] = splitFront($("editor").value);
  frontMatter = fm;
  visual.setMarkdown(body);
}

function setMode(m) {
  if (m === "visual" && !visual) m = "markdown";
  mode = m;
  storage("editorMode", m);
  closeSuggest();
  $("editor").hidden = m !== "markdown";
  $("visual").hidden = m !== "visual";
  document.querySelectorAll("#modes button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.mode === m)));
  if (m === "visual") loadVisual();
  else lightTools(markdownTools());
}
document.querySelectorAll("#modes button").forEach((b) => (b.onclick = () => setMode(b.dataset.mode)));

// Same matching as the Rust side (links.rs key): case, spaces, dashes and underscores don't matter.
const linkKey = (s) => String(s).toLowerCase().replace(/[\s_-]+/g, " ").trim();
const findPage = (target) => {
  const k = linkKey(target);
  const stem = (p) => p.path.replace(/\.md$/, "");
  return site?.pages.find((p) => linkKey(p.title) === k) ||
    site?.pages.find((p) => linkKey(stem(p)) === k || linkKey(stem(p).split("/").pop()) === k);
};

const editorFocused = () => document.activeElement === $("editor") || !!visual?.hasFocus();

function markDirty() {
  dirty = true;
  renderStatus();
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveNow, 700);
}

// ---------- pages ----------
// `write` puts the cursor in the page, ready to type below the title.
async function selectPage(path, write = false) {
  const text = await invoke("read_page", { path });
  current = path;
  $("editor").value = text;
  dirty = false;
  dismissedAt = -1;
  if (mode === "visual" && visual) {
    loadVisual();
    $("visual").scrollTop = 0;
    if (write) visual.focus();
  } else {
    const [fm, body] = splitFront(text);
    const at = fm.length + (/^# .*(?:\r?\n)*/.exec(body)?.[0].length ?? 0);
    $("editor").setSelectionRange(at, at);
    $("editor").scrollTop = 0;
    if (write) $("editor").focus();
    lightTools(markdownTools());
  }
  const p = pageByPath(path);
  $("preview").src = previewBase() + (p ? p.url : "");
}

async function openPage(path, write = false) {
  if (dirty) await saveNow();
  await selectPage(path, write);
  if (view === "inbox") setView("editor");
  render();
}

async function createPage(title, folder) {
  try {
    if (dirty) await saveNow();
    const path = await invoke("create_page", { title, folder: folder ?? null });
    site = await invoke("site_view");
    setView("editor");
    await selectPage(path, true);
    render();
    toast(`Created "${title}"`);
  } catch (e) { toast(String(e)); }
}

async function saveNow() {
  clearTimeout(saveTimer);
  if (!current || !dirty) return;
  try {
    await invoke("save_page", { path: current, text: $("editor").value });
    dirty = false;
    renderStatus();
  } catch (e) { toast("Could not save: " + e, 6000); }
}

$("editor").addEventListener("input", () => {
  markDirty();
  updateSuggest();
});
$("editor").addEventListener("click", updateSuggest);
$("editor").addEventListener("keyup", (e) => { if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) updateSuggest(); });

// New page from the sidebar: an inline field instead of a pop-up.
$("new-page-button").onclick = () => {
  if (document.getElementById("new-page-input")) return;
  const li = document.createElement("li");
  li.innerHTML = '<input id="new-page-input" placeholder="New page title, then Enter" aria-label="New page title" style="width:100%;min-height:32px;margin:4px 0;padding:0 8px;border:1px solid var(--accent);border-radius:6px;font:inherit;background:var(--surface);color:var(--text)">';
  $("tree").prepend(li);
  const input = $("new-page-input");
  input.focus();
  input.onkeydown = (e) => {
    if (e.key === "Enter" && input.value.trim()) { e.preventDefault(); createPage(input.value.trim(), pageByPath(current)?.folder); li.remove(); }
    if (e.key === "Escape") li.remove();
  };
  input.onblur = () => setTimeout(() => li.remove(), 150);
};

// ---------- formatting toolbar ----------
function wrapSelection(before, after = before) {
  const ed = $("editor");
  const { selectionStart: a, selectionEnd: b, value } = ed;
  const inner = value.slice(a, b) || "text";
  ed.setRangeText(before + inner + after, a, b, "select");
  ed.setSelectionRange(a + before.length, a + before.length + inner.length);
  ed.focus();
  ed.dispatchEvent(new Event("input"));
}
function prefixLines(prefix) {
  const ed = $("editor");
  const start = ed.value.lastIndexOf("\n", ed.selectionStart - 1) + 1;
  const end = ed.value.indexOf("\n", ed.selectionEnd);
  const stop = end === -1 ? ed.value.length : end;
  const lines = ed.value.slice(start, stop).split("\n").map((l) => prefix + l.replace(/^(#{1,6} |- |> |\d+\. )/, ""));
  ed.setRangeText(lines.join("\n"), start, stop, "end");
  ed.focus();
  ed.dispatchEvent(new Event("input"));
}
function insertBlock(snippet) {
  const ed = $("editor");
  const at = ed.selectionEnd;
  const lead = at === 0 || ed.value.slice(0, at).endsWith("\n\n") ? "" : ed.value.slice(0, at).endsWith("\n") ? "\n" : "\n\n";
  ed.setRangeText(lead + snippet + "\n", at, at, "end");
  ed.focus();
  ed.dispatchEvent(new Event("input"));
}
const MARKDOWN_TOOLS = {
  text: () => prefixLines(""), h1: () => prefixLines("# "), h2: () => prefixLines("## "), h3: () => prefixLines("### "),
  list: () => prefixLines("- "), numbered: () => prefixLines("1. "), quote: () => prefixLines("> "),
  bold: () => wrapSelection("**"), italic: () => wrapSelection("*"), strike: () => wrapSelection("~~"),
  table: () => insertBlock("| Column | Column |\n| --- | --- |\n|  |  |\n"), rule: () => insertBlock("---\n"),
  wiki: () => { const ed = $("editor"); ed.setRangeText("[[", ed.selectionStart, ed.selectionEnd, "end"); ed.focus(); ed.dispatchEvent(new Event("input")); },
};
document.querySelectorAll(".tool").forEach((b) => {
  b.onmousedown = (e) => e.preventDefault(); // keep the cursor where it is in the page
  b.onclick = () => {
    const name = b.dataset.md;
    if (mode === "visual" && visual) {
      dismissedAt = -1;
      if (name === "wiki") visual.startWiki();
      else visual.command(name);
    } else MARKDOWN_TOOLS[name]();
  };
});

// Light the toolbar buttons that match the text at the cursor.
function lightTools(on) {
  document.querySelectorAll(".tool").forEach((b) => b.setAttribute("aria-pressed", String(on.has(b.dataset.md))));
}
function markdownTools() {
  const ed = $("editor"), at = ed.selectionStart, on = new Set();
  const start = ed.value.lastIndexOf("\n", at - 1) + 1;
  const end = ed.value.indexOf("\n", at);
  const line = ed.value.slice(start, end === -1 ? undefined : end), col = at - start;
  const h = /^(#{1,3}) /.exec(line);
  if (h) on.add("h" + h[1].length);
  else if (/^\s*[-*+] /.test(line)) on.add("list");
  else if (/^\s*\d+[.)] /.test(line)) on.add("numbered");
  else if (/^\s*>/.test(line)) on.add("quote");
  else if (/^\s*\|/.test(line)) on.add("table");
  else if (/^\s*(-{3,}|\*{3,}|_{3,})\s*$/.test(line)) on.add("rule");
  else on.add("text");
  const within = (re, name) => { for (const m of line.matchAll(re)) if (col > m.index && col < m.index + m[0].length) on.add(name); };
  within(/\*\*[^*]+\*\*/g, "bold");
  within(/(?<!\*)\*[^*\s][^*]*\*(?!\*)/g, "italic");
  within(/~~[^~]+~~/g, "strike");
  within(/\[\[[^\[\]]+\]\]/g, "wiki");
  return on;
}
document.addEventListener("selectionchange", () => {
  if (mode === "markdown" && document.activeElement === $("editor")) lightTools(markdownTools());
});

// ---------- [[ link suggestions ----------
function updateSuggest() {
  if (mode !== "markdown") return;
  const ed = $("editor");
  const before = ed.value.slice(0, ed.selectionStart);
  const m = /\[\[([^\[\]\n|]*)$/.exec(before);
  if (!m || !site) return closeSuggest();
  buildSuggest(m[1], before.length - m[1].length, null);
}
function visualSuggest(q) {
  if (!q || !site || q.from === dismissedAt) { if (suggest.open) closeSuggest(); return; }
  buildSuggest(q.query, 0, q);
}
function buildSuggest(typed, start, range) {
  const q = typed.trim().toLowerCase();
  const matches = site.pages
    .filter((p) => p.path !== current && (!q || p.title.toLowerCase().includes(q) || p.path.toLowerCase().includes(q)))
    .sort((a, b) => a.title.toLowerCase().indexOf(q) - b.title.toLowerCase().indexOf(q) || a.title.localeCompare(b.title))
    .slice(0, 6)
    .map((p) => ({ kind: "page", title: p.title, note: p.folder || "top level" }));
  // Pages linked somewhere but not written yet are offered too, so names stay consistent.
  const wanted = [...new Set(site.links.filter((l) => l.to == null).map((l) => l.name))]
    .filter((n) => !q || n.toLowerCase().includes(q))
    .slice(0, 3)
    .map((n) => ({ kind: "new", title: n, note: "not written yet" }));
  matches.push(...wanted);
  const exact = (t) => t.toLowerCase() === q;
  if (q && !site.pages.some((p) => exact(p.title)) && !wanted.some((w) => exact(w.title))) {
    matches.push({ kind: "new", title: typed.trim(), note: "new page" });
  }
  suggest = { open: matches.length > 0, items: matches, sel: Math.min(suggest.sel, Math.max(matches.length - 1, 0)), start, range };
  drawSuggest();
}
function drawSuggest() {
  const box = $("suggest");
  if (!suggest.open) { box.hidden = true; return; }
  box.hidden = false;
  box.innerHTML = '<div class="head label">Link to page</div>' +
    suggest.items.map((it, i) => `<button role="option" aria-selected="${i === suggest.sel}" class="${i === suggest.sel ? "sel" : ""}" data-i="${i}"><span>${it.kind === "new" ? "Create “" + esc(it.title) + "”" : esc(it.title)}</span><span class="muted small">${esc(it.note)}</span></button>`).join("") +
    '<div class="hint">Enter to link · ↑↓ to choose · Esc to keep typing</div>';
  box.querySelectorAll("button").forEach((b) => (b.onmousedown = (e) => { e.preventDefault(); suggest.sel = +b.dataset.i; acceptSuggest(); }));
}
function closeSuggest() { suggest.open = false; suggest.sel = 0; drawSuggest(); }
function acceptSuggest() {
  const it = suggest.items[suggest.sel];
  if (!it) return closeSuggest();
  if (mode === "visual" && visual) {
    const range = suggest.range;
    closeSuggest();
    visual.insertWiki(it.title, range);
  } else {
    const ed = $("editor");
    const after = ed.value.slice(ed.selectionStart);
    const closeLen = after.startsWith("]]") ? 2 : 0;
    ed.setRangeText(it.title + "]]", suggest.start, ed.selectionStart + closeLen, "end");
    closeSuggest();
    ed.dispatchEvent(new Event("input"));
  }
  if (it.kind === "new") {
    saveNow().then(() => invoke("create_page", { title: it.title, folder: pageByPath(current)?.folder ?? null }))
      .then(() => toast(`Created "${it.title}". It's in the page list, ready to write.`))
      .catch((e) => toast(String(e)));
  }
}
// Shared by both modes. Returns true when the key was handled here.
// (In visual mode the editor itself handles Ctrl+B, Ctrl+I, Ctrl+Z and Ctrl+Y.)
function handleKey(e) {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key === "s") { e.preventDefault(); saveNow(); return true; }
  if (mode === "markdown" && mod && e.key === "b") { e.preventDefault(); wrapSelection("**"); return true; }
  if (mode === "markdown" && mod && e.key === "i") { e.preventDefault(); wrapSelection("*"); return true; }
  if (!suggest.open) return false;
  if (e.key === "ArrowDown") { suggest.sel = (suggest.sel + 1) % suggest.items.length; drawSuggest(); }
  else if (e.key === "ArrowUp") { suggest.sel = (suggest.sel - 1 + suggest.items.length) % suggest.items.length; drawSuggest(); }
  else if (e.key === "Enter" || e.key === "Tab") acceptSuggest();
  else if (e.key === "Escape") { dismissedAt = suggest.range ? suggest.range.from : -1; closeSuggest(); }
  else return false;
  e.preventDefault();
  return true;
}
$("editor").addEventListener("keydown", handleKey);
$("editor").addEventListener("blur", () => setTimeout(closeSuggest, 150));
// Click a link chip for a small button that opens the page, or creates it if it isn't written yet.
// Ctrl+click (Cmd+click on a Mac) does the same in one step.
function followLink(target) {
  closeBubble();
  const page = findPage(target);
  if (page) openPage(page.path, true);
  else createPage(target, pageByPath(current)?.folder);
}
function closeBubble() { $("link-bubble").hidden = true; }
function openBubble(chip) {
  const box = $("link-bubble"), wrap = box.parentElement.getBoundingClientRect(), at = chip.getBoundingClientRect();
  const target = chip.dataset.target;
  const page = findPage(target);
  box.innerHTML = `<span class="muted small">${page ? "Page" : "Not written yet"}</span><button class="btn small primary">${page ? "Open" : "Create"} “${esc(page ? page.title : target)}”</button>`;
  box.querySelector("button").onclick = () => followLink(target);
  box.hidden = false;
  box.style.left = Math.max(8, Math.min(at.left - wrap.left, wrap.width - box.offsetWidth - 8)) + "px";
  const below = at.bottom - wrap.top + 6;
  box.style.top = (below + box.offsetHeight > wrap.height ? at.top - wrap.top - box.offsetHeight - 6 : below) + "px";
}
$("visual").addEventListener("click", (e) => {
  const chip = e.target.closest(".sw-wiki");
  if (!chip || !site) return closeBubble();
  if (!(e.ctrlKey || e.metaKey)) return openBubble(chip);
  e.preventDefault();
  followLink(chip.dataset.target);
});
$("visual").addEventListener("scroll", closeBubble);
document.addEventListener("keydown", closeBubble, true);
document.addEventListener("mousedown", (e) => { if (!e.target.closest("#link-bubble")) closeBubble(); });
// A link changes from amber to blue when its page is written, and back if the page goes away.
function refreshChips() {
  document.querySelectorAll("#visual .sw-wiki").forEach((c) => c.classList.toggle("sw-unwritten", !findPage(c.dataset.target)));
}
$("visual").addEventListener("focusout", () => setTimeout(() => { if (!visual?.hasFocus()) closeSuggest(); }, 150));

// ---------- preview, browser, sharing ----------
$("reload-preview").onclick = () => { const f = $("preview"); f.src = f.src; };
// The site link: click opens the page being edited in the browser, on this computer's own address.
// The icon beside it opens the sharing panel, and so does Shift+click or right-click on either.
const toggleSharePanel = () => { drawShare(); $("share-panel").hidden = !$("share-panel").hidden; };
$("share-button").onclick = toggleSharePanel;
$("sitelink").oncontextmenu = (e) => { e.preventDefault(); toggleSharePanel(); };
$("server-pill").onclick = (e) => {
  if (e.shiftKey) return toggleSharePanel();
  const p = pageByPath(current);
  invoke("plugin:opener|open_url", { url: site.preview_url + (p ? p.url : "") }).catch((e) => toast(String(e)));
};
function drawShare() {
  const on = !!site?.share;
  $("share-on").hidden = !on;
  $("share-off").hidden = on;
  document.querySelectorAll(".share-port").forEach((el) => (el.textContent = previewPort()));
  if (!on) return;
  const { address, code, qr } = site.share;
  $("share-address").textContent = address;
  $("share-address").disabled = !qr;
  $("share-mail").hidden = !qr;
  $("share-code").textContent = code;
  $("share-scan").hidden = !qr;
  $("share-qr").toggleAttribute("hidden", !qr);
  $("share-type").textContent = qr ? "No camera? Type this address, then the code:" : "This computer doesn't seem to be on a network. Connect it to Wi-Fi, then start sharing again.";
  if (qr) {
    $("share-qr").setAttribute("viewBox", `0 0 ${qr.size} ${qr.size}`);
    $("share-qr").innerHTML = `<path fill="#000" d="${qr.path}"/>`;
  }
}
// Opens the shared address, code included, so you see the site as a visitor does.
$("share-address").onclick = () => {
  if (site?.share?.link) invoke("plugin:opener|open_url", { url: site.share.link }).catch((e) => toast(String(e)));
};
// Starts an email holding the address alone. The code stays out, so a stray email lets nobody in.
$("share-mail").onclick = () => {
  const url = `mailto:?subject=${encodeURIComponent(site.title)}&body=${encodeURIComponent(site.share.address)}`;
  invoke("plugin:opener|open_url", { url }).catch((e) => toast("Couldn't open your email program: " + e, 6000));
};
$("share-close").onclick = () => ($("share-panel").hidden = true);
$("share-start").onclick = async () => {
  try { site = await invoke("set_sharing", { on: true }); drawShare(); render(); } catch (e) { toast(String(e), 6000); }
};
$("share-stop").onclick = async () => {
  try { site = await invoke("set_sharing", { on: false }); drawShare(); render(); } catch (e) { toast(String(e)); }
};

// ---------- inbox ----------
// Notes from the Fernie Daily Telegram. They're only ever read: choosing parts copies them into the site.
let inbox = { notes: [], folder: "", found: true };
let inboxFilter = "new";
let note = null;      // the open note
let noteParts = [];
let ticked = new Set();
let titleTyped = false; // once someone types a title, stop suggesting one
const noteId = () => note?.id;

async function loadInbox(keep = true) {
  try { inbox = await invoke("inbox_list"); } catch (e) { inbox = { notes: [], folder: "", found: false }; toast(String(e), 6000); }
  const n = inbox.notes.filter((x) => x.state === "new").length;
  $("inbox-count").textContent = n;
  $("inbox-count").hidden = !n;
  if (view !== "inbox") return;
  const shown = inbox.notes.filter((x) => x.state === inboxFilter);
  const next = (keep && shown.find((x) => x.id === noteId())) || shown[0] || null;
  await openNote(next);
}

function drawInboxList() {
  const shown = inbox.notes.filter((x) => x.state === inboxFilter);
  document.querySelectorAll("#inbox-filter button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.state === inboxFilter)));
  $("inbox-folder").innerHTML = inbox.found ? `<bdi dir="ltr">${esc(inbox.folder)}</bdi>` : "";
  $("inbox-folder").title = inbox.folder;
  let day = "";
  $("inbox-list").innerHTML = shown.map((x) => {
    const head = x.day !== day ? `<h3>${esc(x.day_name)}</h3>` : "";
    day = x.day;
    return `${head}<button data-id="${esc(x.id)}" class="${x.id === noteId() ? "current" : ""}" title="${esc(x.id)}"><span class="when">${esc(x.label)}</span><span class="what">${esc(x.title)}</span></button>`;
  }).join("");
  $("inbox-list").querySelectorAll("button").forEach((b) => (b.onclick = () => openNote(inbox.notes.find((x) => x.id === b.dataset.id))));
}

async function openNote(n) {
  const same = n && n.id === noteId();
  const title = same && titleTyped ? $("note-title")?.value : null;
  if (title == null) titleTyped = false;
  try { noteParts = n && !n.word ? await invoke("inbox_note", { id: n.id }) : []; } catch (e) { noteParts = []; toast(String(e), 6000); }
  note = n;
  const free = noteParts.filter((p) => !p.boilerplate && !p.used_in).map((p) => p.id);
  // A daily note often mixes public and private things, so nothing is ticked unless there's only one part.
  ticked = new Set(same ? free.filter((id) => ticked.has(id)) : free.length === 1 ? free : []);
  drawInboxList();
  drawNote(title);
}

const EMPTY_INBOX = {
  new: ["Nothing to sort", "Write a note in the Fernie Daily Telegram and it appears here."],
  done: ["No used notes yet", "A note moves here once you've used every part of it."],
  aside: ["Nothing set aside", "Put notes here when they aren't for your site."],
};
function drawNote(title) {
  const box = $("inbox-note");
  if (!inbox.found) {
    box.innerHTML = `<div class="inbox-empty"><h2>No notes folder yet</h2><p>SpiderWebs looks for notes from the Fernie Daily Telegram in:</p><p class="mono small">${esc(inbox.folder)}</p><button class="btn primary" id="inbox-choose-2">Choose the notes folder…</button></div>`;
    $("inbox-choose-2").onclick = chooseNotes;
    return;
  }
  if (!note) {
    const [h, t] = EMPTY_INBOX[inboxFilter];
    box.innerHTML = `<div class="inbox-empty"><h2>${h}</h2><p>${t}</p></div>`;
    return;
  }
  const aside = note.state === "aside";
  const parts = noteParts.filter((p) => !p.boilerplate).map((p) => {
    const page = p.used_in && pageByPath(p.used_in);
    const used = p.used_in ? `<span class="used" title="Already copied to ${esc(p.used_in)}. You can tick it to use it again">Used in ${esc(page ? page.title : p.used_in)}</span>` : "";
    return `<label class="part${p.used_in ? " was-used" : ""}"><input type="checkbox" data-part="${esc(p.id)}"${ticked.has(p.id) ? " checked" : ""}><div class="part-text">${p.html}${used}</div></label>`;
  }).join("");
  box.innerHTML = `
    <div class="note-head"><div><b>${esc(note.day_name)}</b> <span class="muted">${esc(note.label)}</span></div>
      <button class="btn small" id="note-open" title="Open the original note in your own editor">Open original</button>
      <button class="btn small" id="note-aside" title="${aside ? "Put this note back in To sort" : "Put this note away. It comes back by itself if you change it"}">${aside ? "Bring back" : "Set aside"}</button></div>
    ${note.word ? '<div class="inbox-empty"><p>SpiderWebs can’t read Word notes yet.</p><p class="muted small">Open the original to copy from it, or set the Telegram’s “New note type” to Markdown for new notes.</p></div>' : `
    <p class="muted small note-hint">Tick the parts you want on your site. <button class="linklike" id="tick-all"></button></p>
    <div class="parts visual">${parts}</div>
    <div class="note-actions">
      <label class="title-field"><span class="muted small">Title</span><input id="note-title" autocomplete="off" title="The title of the new post or page"></label>
      <button class="btn primary" id="make-post" title="Start a draft post dated ${esc(note.day)}. Posts are listed by date, newest first">New post</button>
      <button class="btn" id="make-page" title="Start a draft page">New page</button>
      <select class="btn" id="add-to" title="Copy the ticked parts to the end of a page you already have"><option value="">Add to a page…</option>${hierarchyOrder().map((p) => `<option value="${esc(p.path)}">${esc(p.title)}</option>`).join("")}</select>
    </div>
    <p class="muted small note-hint">New posts and pages start as drafts, off your site until you mark them ready. Adding to a page that’s already ready changes your site right away. Your notes themselves are never changed.</p>`}`;
  $("note-open").onclick = () => invoke("inbox_open", { id: note.id }).catch((e) => toast(String(e), 6000));
  $("note-aside").onclick = async () => {
    try { await invoke("inbox_aside", { id: note.id, aside: !aside }); await loadInbox(false); } catch (e) { toast(String(e), 6000); }
  };
  if (note.word) return;
  if (title != null) $("note-title").value = title;
  $("note-title").oninput = (e) => (titleTyped = !!e.target.value);
  box.querySelectorAll("[data-part]").forEach((c) => (c.onchange = () => { c.checked ? ticked.add(c.dataset.part) : ticked.delete(c.dataset.part); drawTicks(); }));
  // Links inside a note are for reading here, not for leaving the app.
  box.querySelectorAll(".part-text a").forEach((a) => (a.onclick = (e) => e.preventDefault()));
  $("tick-all").onclick = () => {
    const all = noteParts.filter((p) => !p.boilerplate).map((p) => p.id);
    ticked = new Set(ticked.size ? [] : all);
    box.querySelectorAll("[data-part]").forEach((c) => (c.checked = ticked.has(c.dataset.part)));
    drawTicks();
  };
  $("make-post").onclick = () => useNote("post", $("note-title").value);
  $("make-page").onclick = () => useNote("page", $("note-title").value);
  $("add-to").onchange = (e) => { if (e.target.value) useNote("append", e.target.value); };
  drawTicks();
}

function drawTicks() {
  if (!titleTyped) $("note-title").value = noteParts.find((p) => ticked.has(p.id))?.summary ?? "";
  $("tick-all").textContent = ticked.size ? "Untick all" : "Tick all";
  ["make-post", "make-page", "add-to"].forEach((id) => ($(id).disabled = !ticked.size));
}

async function useNote(to, target) {
  if (to !== "append" && !target.trim()) { $("note-title").focus(); return toast("Give it a title first."); }
  try {
    const path = await invoke("inbox_use", { id: note.id, parts: [...ticked], to, target });
    site = await invoke("site_view");
    const p = pageByPath(path);
    // Adding to a page leaves you here to carry on sorting; something new opens, ready to edit.
    if (to === "append") {
      if (path === current) await selectPage(path);
      ticked = new Set();
      await loadInbox();
      render();
    } else {
      await openPage(path);
      loadInbox();
    }
    toast(to === "append" ? `Added to "${p ? p.title : path}"` : `Draft ${to} created: "${p ? p.title : path}"`);
  } catch (e) {
    if (to === "append") $("add-to").value = "";
    toast(String(e), 6000);
  }
}

async function chooseNotes() {
  const path = await invoke("plugin:dialog|open", { options: { directory: true, title: "Choose the folder that holds your dated notes" } });
  if (!path) return;
  try { await invoke("inbox_set_folder", { path }); await loadInbox(false); } catch (e) { toast(String(e), 6000); }
}
$("inbox-choose").onclick = chooseNotes;
$("inbox-refresh").onclick = () => loadInbox();
document.querySelectorAll("#inbox-filter button").forEach((b) => (b.onclick = () => { inboxFilter = b.dataset.state; loadInbox(false); }));
// Coming back from writing a note: show it.
window.addEventListener("focus", () => { if (site) loadInbox(); });

// ---------- changes from disk ----------
T.event.listen("site-changed", async () => {
  try {
    site = await invoke("site_view");
    if (current && !pageByPath(current)) current = null; // the page was deleted or moved
    if (current && !dirty) {
      const text = await invoke("read_page", { path: current });
      if (text !== $("editor").value && !editorFocused()) {
        $("editor").value = text;
        if (mode === "visual" && visual) loadVisual();
      }
    }
    render();
  } catch (e) { toast(String(e)); }
});
T.event.listen("build-error", (e) => toast("Couldn't rebuild: " + e.payload, 6000));
window.addEventListener("beforeunload", () => { if (dirty) saveNow(); });

// ---------- light and dark ----------
// Follows the computer unless you choose. theme.js applies it before the page draws.
const THEMES = {
  auto: ["Matching your computer", '<circle cx="10" cy="10" r="7"/><path d="M10 3a7 7 0 0 1 0 14z" fill="currentColor"/>'],
  light: ["Light", '<circle cx="10" cy="10" r="3.6"/><path d="M10 1.8v2M10 16.200v2M1.800 10h2M16.200 10h2M4.200 4.200l1.400 1.400M14.400 14.400l1.400 1.400M4.200 15.800l1.400-1.400M14.400 5.600l1.400-1.400"/>'],
  dark: ["Dark", '<path d="M16.500 12.200A7 7 0 0 1 7.800 3.500a7 7 0 1 0 8.700 8.700z"/>'],
};
function drawTheme() {
  const now = window.swTheme.choice(), keys = Object.keys(THEMES), next = keys[(keys.indexOf(now) + 1) % keys.length];
  const b = $("theme-button");
  b.innerHTML = `<svg width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${THEMES[now][1]}</svg>`;
  b.title = `Colours: ${THEMES[now][0].toLowerCase()}. Click for ${THEMES[next][0].toLowerCase()}`;
  b.setAttribute("aria-label", b.title);
  b.onclick = () => { window.swTheme.choose(next); drawTheme(); };
}
drawTheme();

// ---------- go ----------
(async () => {
  await initVisual();
  setMode(storage("editorMode") || "visual");
  const given = await invoke("startup_site").catch(() => null);
  const last = given || storage("lastSite");
  if (last) await openSite(last);
})();
