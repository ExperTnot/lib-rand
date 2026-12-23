/* lib·rand web — vanilla JS single page (compact redesign). */
"use strict";

/* ================================================================== icons */

const ICONS = {
  search: '<circle cx="7" cy="7" r="4.5"/><path d="M10.4 10.4 14 14"/>',
  dice: '<rect x="2.5" y="2.5" width="11" height="11" rx="2.6"/><circle class="f" cx="5.6" cy="5.6" r=".95"/><circle class="f" cx="10.4" cy="5.6" r=".95"/><circle class="f" cx="8" cy="8" r=".95"/><circle class="f" cx="5.6" cy="10.4" r=".95"/><circle class="f" cx="10.4" cy="10.4" r=".95"/>',
  grid: '<rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="9" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="2.5" y="9" width="4.5" height="4.5" rx="1"/><rect x="9" y="9" width="4.5" height="4.5" rx="1"/>',
  "chevron-left": '<path d="M10 3.5 5.5 8 10 12.5"/>',
  "chevron-right": '<path d="M6 3.5 10.5 8 6 12.5"/>',
  "chevron-down": '<path d="M4 6l4 4 4-4"/>',
  "chevron-up": '<path d="M4 10l4-4 4 4"/>',
  filter: '<path d="M2.5 4h11M4.5 8h7M6.5 12h3"/>',
  feed: '<rect x="2.5" y="2" width="5" height="7" rx="1"/><rect x="2.5" y="11" width="5" height="3" rx="1"/><rect x="8.5" y="2" width="5" height="3.5" rx="1"/><rect x="8.5" y="7.5" width="5" height="6.5" rx="1"/>',
  info: '<circle cx="8" cy="8" r="6"/><path d="M8 7.3V11"/><circle class="f" cx="8" cy="5" r=".9"/>',
  play: '<path class="f" d="M5 3.3v9.4a.5.5 0 0 0 .76.43l7.4-4.7a.5.5 0 0 0 0-.86l-7.4-4.7A.5.5 0 0 0 5 3.3Z"/>',
  folder: '<path d="M2 4.6c0-.6.5-1.1 1.1-1.1h3.1l1.5 1.6h5.2c.6 0 1.1.5 1.1 1.1v5.8c0 .6-.5 1.1-1.1 1.1H3.1c-.6 0-1.1-.5-1.1-1.1Z"/>',
  "folder-plus": '<path d="M2 4.6c0-.6.5-1.1 1.1-1.1h3.1l1.5 1.6h5.2c.6 0 1.1.5 1.1 1.1v5.8c0 .6-.5 1.1-1.1 1.1H3.1c-.6 0-1.1-.5-1.1-1.1Z"/><path d="M8 7.4v3.6M6.2 9.2h3.6"/>',
  copy: '<rect x="5.5" y="5.5" width="8" height="8" rx="1.6"/><path d="M10.5 3.6V3.4c0-.8-.6-1.4-1.4-1.4H3.4C2.6 2 2 2.6 2 3.4v5.7c0 .8.6 1.4 1.4 1.4h.6"/>',
  trash: '<path d="M2.8 4.5h10.4M6.3 4.5V3c0-.3.2-.5.5-.5h2.4c.3 0 .5.2.5.5v1.5M4.4 4.5l.7 8.3c0 .4.4.7.8.7h4.2c.4 0 .8-.3.8-.7l.7-8.3"/>',
  settings: '<path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11"/><circle class="bgf" cx="5.8" cy="4.5" r="1.7"/><circle class="bgf" cx="10.4" cy="8" r="1.7"/><circle class="bgf" cx="6.6" cy="11.5" r="1.7"/>',
  refresh: '<path d="M13.2 8a5.2 5.2 0 1 1-1.5-3.7"/><path d="M12.2 2.2v2.6H9.6"/>',
  video: '<rect x="1.7" y="4" width="9.3" height="8" rx="1.7"/><path d="m11 7.1 3.3-1.9v5.6L11 8.9"/>',
  audio: '<path d="M6.2 11.8V3.6l7-1.4v8.2"/><circle cx="4.4" cy="11.8" r="1.8"/><circle cx="11.4" cy="10.4" r="1.8"/>',
  close: '<path d="M4 4l8 8M12 4l-8 8"/>',
  check: '<path d="M3.5 8.5 6.6 11.6 12.6 4.6"/>',
  external: '<path d="M9.2 2.5h4.3v4.3M13.5 2.5 7.6 8.4M12 9.6v3.1c0 .5-.4.8-.8.8H3.3c-.5 0-.8-.4-.8-.8V4.8c0-.5.4-.8.8-.8h3.1"/>',
  more: '<circle class="f" cx="3.6" cy="8" r="1.15"/><circle class="f" cx="8" cy="8" r="1.15"/><circle class="f" cx="12.4" cy="8" r="1.15"/>',
  download: '<path d="M8 2.5v8M4.6 7.3 8 10.7l3.4-3.4M2.8 13.5h10.4"/>',
  link: '<path d="M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2.2-2.2a2.6 2.6 0 0 0-3.7-3.7l-.6.6"/><path d="M9.2 6.8a2.6 2.6 0 0 0-3.7 0L3.3 9a2.6 2.6 0 0 0 3.7 3.7l.6-.6"/>',
  keyboard: '<rect x="1.8" y="4" width="12.4" height="8" rx="1.6"/><path d="M4.4 6.7h.1M6.8 6.7h.1M9.2 6.7h.1M11.6 6.7h.1M5.4 9.4h5.2"/>',
  logout: '<path d="M6.5 2.8H4c-.6 0-1 .4-1 1v8.4c0 .6.4 1 1 1h2.5M10.2 5.2 13 8l-2.8 2.8M13 8H6.4"/>',
  warning: '<path d="M8 2.6 14 13H2Z"/><path d="M8 6.6v3"/><circle class="f" cx="8" cy="11.3" r=".8"/>',
};

function icon(name) {
  const body = ICONS[name] || "";
  return `<svg class="ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body
    .replace(/class="f"/g, 'fill="currentColor" stroke="none"')
    .replace(/class="bgf"/g, 'fill="var(--surface)"')}</svg>`;
}

function hydrateIcons(root) {
  if (root.matches && root.matches("[data-icon]") && !root.querySelector("svg")) {
    root.insertAdjacentHTML("afterbegin", icon(root.dataset.icon));
  }
  root.querySelectorAll("[data-icon]").forEach((node) => {
    if (!node.querySelector("svg")) node.insertAdjacentHTML("afterbegin", icon(node.dataset.icon));
  });
}

/* ================================================================ helpers */

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

function el(html) {
  const tpl = document.createElement("template");
  tpl.innerHTML = html.trim();
  const node = tpl.content.firstElementChild;
  hydrateIcons(node);
  return node;
}

function fmtSize(bytes) {
  if (!bytes) return "";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes, i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
}

const nf = new Intl.NumberFormat();
const fmtNum = (n) => nf.format(n || 0);
const plural = (n, word) => `${fmtNum(n)} ${n === 1 ? word : word + "s"}`;

function hueOf(text) {
  let h = 0;
  for (let i = 0; i < text.length; i++) h = (h * 31 + text.charCodeAt(i)) >>> 0;
  return h % 360;
}

function placeholderStyle(item) {
  const hue = hueOf(item.folder + "/" + item.name);
  return `background:linear-gradient(135deg,hsl(${hue} 45% 34%),hsl(${(hue + 28) % 360} 50% 24%))`;
}

function debounce(fn, ms) {
  let t = 0;
  return (...args) => { clearTimeout(t); t = setTimeout(() => fn(...args), ms); };
}

function storeSet(key, value) {
  try { localStorage.setItem("librand." + key, value); } catch { /* storage unavailable */ }
}

const isTouch = matchMedia("(hover: none)").matches;
const phoneQuery = matchMedia("(max-width: 759.98px)");
const isPhone = () => phoneQuery.matches;
const itemPath = (it) => (it.folder ? `${it.folder}/${it.name}` : it.name);
const itemSub = (it) => `${it.folder || "/"} · ${it.ext.toUpperCase()}${it.size ? " · " + fmtSize(it.size) : ""}`;
const thumbUrl = (it) => `/api/media/${it.id}/thumb?v=${encodeURIComponent(it.v)}-${S.settings.thumb_width}`;

/* ==================================================================== api */

class ApiError extends Error {
  constructor(status, message) { super(message); this.status = status; }
}

async function api(method, url, body) {
  const opts = { method, headers: {}, credentials: "same-origin" };
  if (body !== undefined) {
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch(url, opts);
  } catch {
    throw new ApiError(0, "Cannot reach the server");
  }
  if (res.status === 401 && url !== "/api/login") {
    showLogin();
    throw new ApiError(401, "Login required");
  }
  let data = null;
  const text = await res.text();
  if (text) { try { data = JSON.parse(text); } catch { data = null; } }
  if (!res.ok) {
    const detail = data && (typeof data.detail === "string" ? data.detail : null);
    throw new ApiError(res.status, detail || `Request failed (${res.status})`);
  }
  return data;
}

/* ================================================================== state */

const S = {
  server: null,          // /api/state payload
  settings: {},
  filters: { query: "", ignore_case: true, video: true, audio: true },
  roll: null,            // /api/history/{i} payload; its rows/cols are the shown layout
  page: 0,
  selected: -1,
  matched: null,
  cols: 3,               // columns currently on screen (keyboard navigation)
  pollTimer: 0,
  rollLoadedAt: 0,       // player links in a roll expire after 24 h
  lastScanRunning: false,
  emptyKind: "",
  view: "grid",          // "grid" (rolls) or "feed" (endless shuffle)
};

const D = {}; // DOM refs

/* Update every element bound to `name` (the top bar and the phone dock share binds). */
function bind(name, fn) { $$(`[data-bind="${name}"]`).forEach(fn); }

/* ================================================================== toast */

let toastTimer = 0;
function toast(text, ms = 3000) {
  const t = D.toast;
  t.textContent = text;
  t.hidden = false;
  t.style.animation = "none";
  void t.offsetWidth;
  t.style.animation = "";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, ms);
}

function fail(err) {
  if (err && err.status === 401) return;
  console.error(err);
  toast(err && err.message ? err.message : "Something went wrong", 5000);
}

/* ================================================================= layers */

const layers = [];
const FOCUSABLE = 'button:not([disabled]), a[href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function focusables(node) {
  return $$(FOCUSABLE, node).filter((n) => n.offsetParent !== null || n === document.activeElement);
}

function openLayer(node, { onClose, focus } = {}) {
  const entry = { node, onClose, restore: document.activeElement };
  D.layer.appendChild(node);
  layers.push(entry);
  D.app.inert = true;
  const target = focus || $("[autofocus]", node) || focusables(node)[0];
  if (target) target.focus({ preventScroll: true });
  return () => closeLayer(entry);
}

function closeLayer(entry) {
  const i = layers.indexOf(entry);
  if (i < 0) return;
  layers.splice(i, 1);
  entry.node.remove();
  if (!layers.length) D.app.inert = false;
  if (entry.onClose) entry.onClose();
  const back = entry.restore;
  if (back && back.isConnected && typeof back.focus === "function") back.focus({ preventScroll: true });
}

function closeTopLayer() {
  const top = layers[layers.length - 1];
  if (top) { closeLayer(top); return true; }
  return false;
}

function trapTab(e) {
  const top = layers[layers.length - 1];
  if (!top) return;
  const items = focusables(top.node);
  if (!items.length) { e.preventDefault(); return; }
  const first = items[0], last = items[items.length - 1];
  const inside = top.node.contains(document.activeElement);
  if (e.shiftKey && (document.activeElement === first || !inside)) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && (document.activeElement === last || !inside)) { e.preventDefault(); first.focus(); }
}

function sheet({ title, sub = "", body, foot = "", wide = false, tall = false, bottom = true, focus }) {
  const node = el(`
    <div class="scrim ${bottom ? "bottom-sheet" : ""}">
      <div class="sheet ${wide ? "wide" : ""} ${tall ? "tall" : ""}" role="dialog" aria-modal="true" aria-label="${esc(title)}">
        <div class="sheet-head">
          <h3>${esc(title)}${sub ? `<div class="sheet-sub">${esc(sub)}</div>` : ""}</h3>
          <button class="ibtn" type="button" data-close aria-label="Close" data-icon="close"></button>
        </div>
        <div class="sheet-body"></div>
        ${foot ? `<div class="sheet-foot"></div>` : ""}
      </div>
    </div>`);
  const bodyEl = $(".sheet-body", node);
  if (typeof body === "string") bodyEl.innerHTML = body; else if (body) bodyEl.appendChild(body);
  if (foot) {
    const footEl = $(".sheet-foot", node);
    if (typeof foot === "string") footEl.innerHTML = foot; else footEl.appendChild(foot);
  }
  hydrateIcons(node);
  let close = () => {};
  node.addEventListener("click", (e) => {
    if (e.target === node || e.target.closest("[data-close]")) close();
  });
  const entryFocus = typeof focus === "string" ? $(focus, node) : focus;
  close = openLayer(node, { focus: entryFocus || $(".sheet-body " + FOCUSABLE, node) || $("[data-close]", node) });
  return { node, body: bodyEl, close, entry: layers[layers.length - 1] };
}

function confirmBox(title, text, okText, danger = false) {
  return new Promise((resolve) => {
    let answered = false;
    const s = sheet({
      title,
      body: `<p style="margin:0">${esc(text)}</p>`,
      foot: `<button class="gbtn" type="button" data-close>Cancel</button>
             <button class="${danger ? "dbtn solid" : "pbtn"}" type="button" data-ok>${esc(okText)}</button>`,
      bottom: false,
      focus: "[data-ok]",
    });
    s.entry.onClose = () => { if (!answered) resolve(false); };
    $("[data-ok]", s.node).addEventListener("click", () => { answered = true; s.close(); resolve(true); });
  });
}

/* Menu anchored to a button (desktop). Arrow keys move between items. */
function popover(anchor, items) {
  const catcher = el(`<div class="popover-catch"></div>`);
  const pop = el(`<div class="popover" role="menu"></div>`);
  let close = () => {};
  items.forEach((it) => {
    if (it === "-") { pop.appendChild(el(`<div class="menu-sep"></div>`)); return; }
    const b = el(`<button class="menu-item ${it.checked ? "checked" : ""}" type="button" role="menuitemradio" aria-checked="${Boolean(it.checked)}">${it.checked ? icon("check") : `<span style="width:16px"></span>`}<span>${esc(it.label)}</span>${it.hint ? `<span class="hint">${esc(it.hint)}</span>` : ""}</button>`);
    b.addEventListener("click", () => { close(); it.action(); });
    pop.appendChild(b);
  });
  const wrap = document.createElement("div");
  wrap.append(catcher, pop);
  D.layer.appendChild(wrap);
  const r = anchor.getBoundingClientRect();
  const pw = pop.offsetWidth, ph = pop.offsetHeight;
  const left = Math.min(window.innerWidth - pw - 8, Math.max(8, r.right - pw));
  let top = r.bottom + 6;
  if (top + ph > window.innerHeight - 8) top = Math.max(8, Math.min(r.top - ph - 6, window.innerHeight - ph - 8));
  pop.style.left = `${left}px`;
  pop.style.top = `${top}px`;
  wrap.remove();
  close = openLayer(wrap, { focus: $(".menu-item.checked", pop) || $(".menu-item", pop) });
  catcher.addEventListener("click", close);
  pop.addEventListener("keydown", (e) => {
    const list = $$(".menu-item", pop);
    const i = list.indexOf(document.activeElement);
    const go = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: list.length - 1 }[e.key];
    if (go === undefined) return;
    e.preventDefault();
    list[(go + list.length) % list.length].focus();
  });
  return close;
}

/* ================================================================ theming */

function applyTheme(theme) {
  const root = document.documentElement;
  if (theme === "dark" || theme === "light") root.dataset.theme = theme;
  else delete root.dataset.theme;
  storeSet("theme", theme || "system");
  const dark = theme === "dark" || (theme !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  $('meta[name="theme-color"]').setAttribute("content", dark ? "#17181d" : "#ffffff");
}

/* ============================================================== settings */

async function saveSettings(values) {
  Object.assign(S.settings, values);
  try {
    await api("POST", "/api/settings", values);
  } catch (err) { fail(err); }
}

/* ================================================================ filters */

function filtersDirty() {
  const f = S.filters;
  return Boolean(f.query || !f.video || !f.audio || !f.ignore_case);
}

function syncFilterUI() {
  const f = S.filters;
  if (D.search.value !== f.query) D.search.value = f.query;
  $$('[data-act="toggle-case"]').forEach((b) => b.setAttribute("aria-pressed", String(!f.ignore_case)));
  $$('[data-act="toggle-video"]').forEach((b) => b.setAttribute("aria-pressed", String(f.video)));
  $$('[data-act="toggle-audio"]').forEach((b) => b.setAttribute("aria-pressed", String(f.audio)));
  $$('[data-act="clear-filters"]').forEach((b) => { if (b.classList.contains("search-clear")) b.hidden = !filtersDirty(); });
  bind("filter-dot", (n) => { n.hidden = !(f.query || !f.video || !f.audio || !f.ignore_case); });
  if (D.filterSheet) D.filterSheet.refresh();
}

let countSeq = 0;
const refreshCount = debounce(async () => {
  if (!S.server) return;
  const seq = ++countSeq;
  try {
    const r = await api("POST", "/api/count", S.filters);
    if (seq !== countSeq) return; // an older answer arriving late
    S.matched = r.matched;
    S.server.total = r.total;
    renderChrome();
    if (D.filterSheet) D.filterSheet.refresh();
  } catch (err) { fail(err); }
}, 160);

function setKind(kind, on) {
  const other = kind === "video" ? "audio" : "video";
  if (!on && !S.filters[other]) {
    toast("At least one media type must stay selected");
    return;
  }
  S.filters[kind] = on;
  syncFilterUI();
  saveSettings({ [`filter_${kind}`]: on });
  refreshCount();
  feedFiltersChanged();
}

function setCase(matchCase) {
  S.filters.ignore_case = !matchCase;
  syncFilterUI();
  saveSettings({ ignore_case: !matchCase });
  refreshCount();
  feedFiltersChanged();
}

function resetFilters(quiet = false) {
  S.filters = { query: "", ignore_case: true, video: true, audio: true };
  syncFilterUI();
  saveSettings({ ignore_case: true, filter_video: true, filter_audio: true });
  refreshCount();
  feedFiltersChanged();
  if (!quiet) toast("Search and filters cleared.");
}

/* ================================================================= layout */

/* The roll on screen keeps its own layout; the setting is the layout for new rolls. */
function shownLayout() {
  if (S.roll) return { rows: S.roll.rows, cols: S.roll.cols };
  return newRollLayout();
}
function newRollLayout() { return { rows: S.settings.grid_rows || 2, cols: S.settings.grid_cols || 3 }; }
const fixedMemory = () => S.settings.layout_memory === "creation";

function isPortraitPhone() {
  return window.innerWidth < 700 && window.innerHeight > window.innerWidth;
}

function layoutLabel() {
  if (S.view === "feed") return "Feed";
  const l = fixedMemory() ? newRollLayout() : shownLayout();
  return String(l.rows * l.cols);
}

function openLayoutPicker(anchor) {
  const presets = (S.server && S.server.presets) || [];
  const cur = fixedMemory() ? newRollLayout() : shownLayout();
  const grid = S.view === "grid";
  const pickPreset = (r, c) => { setView("grid"); changeLayout(r, c); };
  if (!isPhone()) {
    popover(anchor, [
      ...presets.map(([r, c]) => ({
        label: String(r * c),
        checked: grid && r === cur.rows && c === cur.cols,
        action: () => pickPreset(r, c),
      })),
      "-",
      { label: "Feed", hint: "endless", checked: !grid, action: () => setView("feed") },
    ]);
    return;
  }
  const room = gridRoom();
  const tiles = presets.map(([r, c]) => {
    const n = r * c;
    const fit = fitCards(room, n);
    const rows = Math.min(fit.rows, 10); // more would not be visible in so small a picture
    const on = grid && r === cur.rows && c === cur.cols;
    return `<button class="preset" type="button" data-r="${r}" data-c="${c}" aria-pressed="${on}" aria-label="${plural(n, "item")}">
      <span class="mini" style="gap:${rows > 6 ? 1 : 2}px;grid-template-columns:repeat(${fit.cols},1fr);grid-template-rows:repeat(${rows},1fr)">${"<i></i>".repeat(Math.min(n, rows * fit.cols))}</span>
      <b>${n}</b></button>`;
  }).join("");
  const notes = fixedMemory() ? '<p class="note">Fixed layouts: this applies to new rolls.</p>' : "";
  const feedTile = `<button class="preset" type="button" data-feed-view aria-pressed="${!grid}" aria-label="Feed, endless scrolling">
      <span class="mini feed-mini">${icon("feed")}</span><b>Feed</b><small>endless</small></button>`;
  const s = sheet({ title: "Layout", body: `<div class="presets">${tiles}${feedTile}</div>${notes}`, focus: '.preset[aria-pressed="true"]' });
  s.body.addEventListener("click", (e) => {
    const b = e.target.closest(".preset");
    if (!b) return;
    s.close();
    if (b.hasAttribute("data-feed-view")) setView("feed");
    else pickPreset(Number(b.dataset.r), Number(b.dataset.c));
  });
}

async function changeLayout(rows, cols) {
  const fixed = fixedMemory();
  S.settings.grid_rows = rows;
  S.settings.grid_cols = cols;
  if (S.roll && !fixed && (rows !== S.roll.rows || cols !== S.roll.cols)) {
    const anchor = S.page * S.roll.rows * S.roll.cols;
    S.roll.rows = rows;
    S.roll.cols = cols;
    S.page = Math.floor(anchor / (rows * cols));
    S.selected = -1;
    renderRoll();
  } else if (!S.roll) {
    render();
  }
  renderChrome();
  if (fixed && S.roll) toast(`New rolls will show ${plural(rows * cols, "item")}.`, 2200);
  try {
    await api("POST", "/api/layout", { rows, cols, batch: S.roll ? S.roll.index : -1 });
  } catch (err) { fail(err); }
}

/* =================================================================== grid */

function capacity() { const l = shownLayout(); return l.rows * l.cols; }

function pageCount() {
  if (!S.roll) return 1;
  return Math.max(1, Math.ceil(S.roll.items.length / capacity()));
}

function pageItems() {
  if (!S.roll) return [];
  const cap = capacity();
  return S.roll.items.slice(S.page * cap, (S.page + 1) * cap);
}

function syncBottomHeight() {
  let h = 0;
  if (isPhone() && !D.app.hidden && !document.body.classList.contains("searching")) {
    h = D.dock.offsetHeight;
    const pill = $(".page-pill", D.dock);
    if (pill && !pill.hidden) h += pill.offsetHeight + 8;
  }
  document.documentElement.style.setProperty("--bottom-h", `${h}px`);
}

/* The space the grid may use, and the smallest card that is still usable in it. */
function gridRoom() {
  const cs = getComputedStyle(D.main);
  return {
    w: D.main.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight),
    h: window.innerHeight - D.topbar.offsetHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom),
    gap: parseFloat(getComputedStyle(D.grid).rowGap) || 6,
    min: isPortraitPhone() ? 150 : 112,
  };
}

/* The rows and columns that make `count` cards biggest. Cards may be anything from 4:3 to
   2:1; a part-empty last row must make them 25% bigger. When not even the smallest card
   fits, the grid fills the width and scrolls. Same rule as layout.rs in librand-core. */
function fitCards({ w, h, gap, min }, count) {
  const cell = (room, n) => (room - gap * (n - 1)) / n;
  const maxCols = Math.min(count, Math.max(1, Math.floor((w + gap) / (min + gap))));
  let best = null;
  for (let cols = 1; cols <= maxCols; cols++) {
    const rows = Math.ceil(count / cols);
    const cw = cell(w, cols), ch = cell(h, rows);
    const cardW = Math.min(cw, ch * 2), cardH = Math.min(ch, cw * 3 / 4);
    if (cardW < min) continue;
    const score = cardW * cardH * (count % cols ? 1 : 1.25);
    if (!best || score > best.score) best = { score, cols, rows, cardW, cardH };
  }
  if (best) return best;
  // A single row that is too flat for its cards stays as small as allowed.
  const cardW = maxCols === count ? Math.min(min, cell(w, maxCols)) : cell(w, maxCols);
  return { cols: maxCols, rows: Math.ceil(count / maxCols), cardW, cardH: cardW * 9 / 16 };
}

/* Size cards so the whole page fits the viewport. A short last page keeps the card size. */
function fitGrid() {
  if (S.view === "feed") return;
  const room = gridRoom();
  const count = Math.max(1, Math.min(capacity(), S.roll ? S.roll.items.length : capacity()));
  const { cols, cardW, cardH } = fitCards(room, count);
  S.cols = cols;
  D.grid.style.setProperty("--cols", cols);
  D.grid.style.setProperty("--card-ratio", cardW / cardH);
  D.grid.style.setProperty("--grid-width", `${Math.floor(cardW * cols + room.gap * (cols - 1))}px`);
}

function cardHTML(item, index) {
  const glyph = item.kind === "video" ? "video" : "audio";
  const hint = item.playable ? "" : ` title="Safari can't play .${esc(item.ext)} — opens in VLC or Infuse"`;
  return `
    <div class="card" role="option" tabindex="-1" aria-selected="false" data-index="${index}" aria-label="${esc(item.title)}">
      <div class="ph" style="${placeholderStyle(item)}">${icon(glyph)}</div>
      <img alt="" decoding="async" loading="lazy" src="${thumbUrl(item)}">
      <span class="badge ${item.playable ? "" : "ext-ext"}"${hint}>${esc(item.ext)}<span class="sz">${fmtSize(item.size)}</span></span>
      <button class="more" type="button" aria-label="More actions" tabindex="-1">${icon("more")}</button>
      <div class="shade"><div class="title">${esc(item.title)}</div><div class="sub">${esc(item.folder || "/")}</div></div>
    </div>`;
}

function renderRoll() {
  if (S.view === "feed") { renderChrome(); return; }
  const items = pageItems();
  D.empty.hidden = true;
  S.emptyKind = "";
  D.grid.hidden = false;
  D.grid.className = `grid details-${S.settings.card_details || "hover"}`;
  D.grid.innerHTML = items.map((it, i) => cardHTML(it, i)).join("");
  $$(".card", D.grid).forEach((card, i) => {
    card.style.animationDelay = `${Math.min(i, 24) * 14}ms`;
    const img = $("img", card);
    img.addEventListener("load", () => { if (img.naturalWidth > 0) img.classList.add("loaded"); });
    img.addEventListener("error", () => img.remove());
  });
  if (S.selected >= items.length) S.selected = items.length - 1;
  markSelected();
  renderChrome();
  fitGrid();
}

/* The cards on screen: the roll's page, or the placed feed cards (in feed order). */
function ctxList() { return S.view === "feed" ? (F ? F.placed : []) : pageItems(); }
function cardAt(i) { return S.view === "feed" ? (F && F.els[i]) || null : D.grid.children[i] || null; }

/* Roving tabindex: exactly one card is in the tab order. */
let markedCard = null;
function markSelected() {
  if (S.view === "feed") {
    // Only touch the cards that change; the feed can hold many.
    if (markedCard) { markedCard.classList.remove("selected"); markedCard.setAttribute("aria-selected", "false"); markedCard.tabIndex = -1; }
    const cur = cardAt(S.selected >= 0 ? S.selected : 0);
    markedCard = cur;
    if (cur) {
      cur.tabIndex = 0;
      if (S.selected >= 0) { cur.classList.add("selected"); cur.setAttribute("aria-selected", "true"); }
    }
    return;
  }
  const cards = $$(".card", D.grid);
  cards.forEach((c, i) => {
    const on = i === S.selected;
    c.classList.toggle("selected", on);
    c.setAttribute("aria-selected", String(on));
    c.tabIndex = on || (S.selected < 0 && i === 0) ? 0 : -1;
  });
}

function select(index, focus = true) {
  const n = ctxList().length;
  if (!n) { S.selected = -1; return; }
  S.selected = Math.max(0, Math.min(n - 1, index));
  markSelected();
  const card = cardAt(S.selected);
  if (card && focus) { card.focus({ preventScroll: true }); card.scrollIntoView({ block: "nearest" }); }
}

/* ================================================================ empties */

function emptyConfig(kind) {
  const total = S.server ? S.server.total : 0;
  return {
    no_folders: ["folder-plus", "Build your library", "Add a folder with videos or music to get started.", "Add folder…", () => openFolderBrowser()],
    scanning: ["refresh", "Indexing your library…", "This can take a minute for big folders. Progress is shown at the top.", null, null],
    no_media: ["folder", "No media found", "None of your folders contain supported audio or video files.", "Open settings", () => openSettings("library")],
    no_rolls: ["dice", "Ready when you are", `${plural(total, "item")} in your library. Roll the dice for a random set.`, "Roll", () => doRoll()],
    empty_roll: ["warning", "This roll is empty", "None of its items are in your library any more.", "Roll again", () => doRoll()],
    no_match: ["search", "Nothing matches", "No items match the search and filters.", "Clear filters", () => resetFilters()],
    offline: ["warning", "Cannot reach lib·rand", "The server did not answer. Check that the container is running.", "Retry", () => location.reload()],
  }[kind];
}

function showEmpty(kind) {
  const cfg = emptyConfig(kind);
  D.grid.hidden = true;
  D.grid.innerHTML = "";
  D.empty.hidden = false;
  if (S.emptyKind !== kind) {
    $(".empty-icon", D.empty).innerHTML = icon(cfg[0]);
    S.emptyKind = kind;
  }
  D.empty.classList.toggle("spin", kind === "scanning");
  D.emptyTitle.textContent = cfg[1];
  D.emptyText.textContent = cfg[2];
  D.emptyAction.hidden = !cfg[3];
  D.emptyAction.textContent = cfg[3] || "";
  D.emptyAction.onclick = cfg[4];
}

function emptyKind() {
  const srv = S.server;
  if (S.roll) return S.roll.items.length ? "" : "empty_roll";
  if (!srv.folders.length) return "no_folders";
  if (srv.scan.running && srv.total === 0) return "scanning";
  if (srv.total === 0) return "no_media";
  return "no_rolls";
}

function render() {
  if (!S.server) return;
  if (S.view === "feed") { renderChrome(); return; }
  const kind = emptyKind();
  if (kind) showEmpty(kind); else renderRoll();
  renderChrome();
}

/* Everything outside the grid: counts, buttons, nav, scan line. Cheap; safe to call often. */
function renderChrome() {
  const srv = S.server;
  if (!srv) return;
  const total = srv.total || 0;
  const matched = S.matched ?? total;

  bind("count", (n) => {
    n.hidden = !total;
    n.textContent = matched === total ? plural(total, "item") : `${fmtNum(matched)} of ${fmtNum(total)}`;
  });
  bind("count-short", (n) => {
    const show = total && filtersDirty();
    n.hidden = !show;
    n.textContent = show ? fmtNum(matched) : "";
  });

  const feed = S.view === "feed";
  const canRoll = total > 0 && matched > 0;
  const rollTitle = canRoll ? (feed ? "Shuffle the feed (Ctrl+R)" : "Roll a new set (Ctrl+R)")
    : total === 0 ? (srv.scan.running ? "Waiting for the library to finish indexing" : "The library is empty. Add a folder first.")
      : "Nothing matches the search and filters";
  bind("roll-btn", (b) => {
    b.disabled = !canRoll;
    b.title = rollTitle;
    b.setAttribute("aria-label", feed ? "Shuffle" : "Randomize");
    const label = $(".roll-label", b);
    if (label) label.textContent = feed ? "Shuffle" : "Roll";
  });

  bind("layout-text", (n) => { n.textContent = layoutLabel(); });
  bind("layout-btn", (b) => {
    b.title = `Items per page${fixedMemory() ? " for new rolls" : ""}`;
    b.setAttribute("aria-label", `Layout ${layoutLabel()}`);
  });

  const n = feed ? 0 : srv.rolls || 0;
  const idx = S.roll ? S.roll.index : n - 1;
  bind("nav", (node) => {
    if (node.closest(".dock")) node.style.visibility = n ? "" : "hidden";
    else node.hidden = !n;
  });
  bind("roll-label", (b) => {
    b.textContent = n ? `${idx + 1} / ${n}` : "";
    b.setAttribute("aria-label", n ? `Roll ${idx + 1} of ${n}, details` : "Roll details");
    if (S.roll && S.roll.info && S.roll.info.rolled) b.title = `Roll ${idx + 1} of ${n} · ${S.roll.info.rolled}\nDetails (Ctrl+I)`;
  });
  $$('[data-act="prev-roll"]').forEach((b) => { b.disabled = idx <= 0; });
  $$('[data-act="next-roll"]').forEach((b) => { b.disabled = idx >= n - 1; });

  const pages = feed ? 1 : pageCount();
  bind("pages", (node) => { node.hidden = pages <= 1; });
  bind("page-label", (node) => { node.textContent = `${isPhone() ? "Page " : ""}${S.page + 1} / ${pages}`; });
  $$('[data-act="prev-page"]').forEach((b) => { b.disabled = S.page <= 0; });
  $$('[data-act="next-page"]').forEach((b) => { b.disabled = S.page >= pages - 1; });

  const scan = srv.scan || {};
  bind("scan", (node) => { node.hidden = !scan.running; });
  bind("scan-text", (node) => { node.textContent = scan.running ? (scan.message || "Scanning…") : ""; });

  syncBottomHeight();
}

/* ================================================================== rolls */

async function loadRoll(index, { keepPage = false } = {}) {
  try {
    const roll = await api("GET", `/api/history/${index}`);
    S.roll = roll;
    S.rollLoadedAt = Date.now();
    S.server.rolls = roll.count;
    if (!keepPage) { S.page = 0; S.selected = -1; }
    // Sticky layouts: browsing to a roll adopts its layout for new rolls too, like the
    // desktop app. Fixed layouts leave the chosen layout for new rolls alone.
    if (!fixedMemory() && (roll.rows !== S.settings.grid_rows || roll.cols !== S.settings.grid_cols)) {
      saveSettings({ grid_rows: roll.rows, grid_cols: roll.cols });
    }
    S.page = Math.min(S.page, pageCount() - 1);
    render();
  } catch (err) {
    if (err.status === 404) { S.roll = null; S.server.rolls = 0; render(); return; }
    fail(err);
  }
}

let rolling = false;
async function doRoll() {
  if (S.view === "feed") { reshuffleFeed(); return; }
  if (rolling || !S.server) return;
  if (!S.server.total || S.matched === 0) return;
  rolling = true;
  $$('[data-bind="roll-btn"]').forEach((b) => b.classList.add("busy"));
  try {
    const r = await api("POST", "/api/roll", S.filters);
    S.server.rolls = r.index + 1;
    await loadRoll(r.index);
    window.scrollTo({ top: 0 });
  } catch (err) {
    fail(err);
  } finally {
    rolling = false;
    setTimeout(() => $$('[data-bind="roll-btn"]').forEach((b) => b.classList.remove("busy")), 500);
  }
}

function changeRoll(delta) {
  if (!S.roll) return;
  const target = S.roll.index + delta;
  if (target < 0 || target >= S.server.rolls) return;
  loadRoll(target);
}

function changePage(delta) {
  const target = S.page + delta;
  if (target < 0 || target >= pageCount()) return;
  S.page = target;
  S.selected = -1;
  renderRoll();
  window.scrollTo({ top: 0 });
}

function rollInfoHTML() {
  const i = S.roll.info || {};
  const types = [i.video !== false ? "Video" : null, i.audio !== false ? "Audio" : null].filter(Boolean).join(" + ");
  return `
    <dl class="kv">
      <dt>Search</dt><dd>${i.query ? esc(i.query) : '<span class="faint">none</span>'}</dd>
      <dt>Match case</dt><dd>${i.ignore_case === false ? "On" : "Off"}</dd>
      <dt>Types</dt><dd>${esc(types || "—")}</dd>
      <dt>Randomness</dt><dd>${esc(i.randomness || "—")}</dd>
      <dt>Per page</dt><dd>${S.roll.rows * S.roll.cols}</dd>
      <dt>Pool</dt><dd>${i.pool_size != null ? `${fmtNum(i.pool_size)} matching items` : "—"}</dd>
      <dt>Rolled</dt><dd>${esc(i.rolled || "—")}</dd>
      ${S.roll.missing ? `<dt>Missing</dt><dd>${S.roll.missing} no longer in the library</dd>` : ""}
    </dl>`;
}

function applyRollFilters() {
  const i = S.roll.info || {};
  let video = i.video !== false, audio = i.audio !== false;
  if (!video && !audio) video = audio = true;
  S.filters = { query: String(i.query || ""), ignore_case: i.ignore_case !== false, video, audio };
  syncFilterUI();
  saveSettings({ ignore_case: S.filters.ignore_case, filter_video: video, filter_audio: audio });
  refreshCount();
  feedFiltersChanged();
  toast("Applied the search and filters from that roll.");
}

function showRollInfo() {
  if (!S.roll) return;
  const s = sheet({
    title: `Roll ${S.roll.index + 1} of ${S.server.rolls}`,
    body: rollInfoHTML(),
    foot: `<button class="gbtn" type="button" data-close>Close</button>
           <button class="pbtn" type="button" data-apply>Use these filters</button>`,
  });
  $("[data-apply]", s.node).addEventListener("click", () => { s.close(); applyRollFilters(); });
}

/* Phone: types, case and roll details in one sheet (desktop has them in the toolbar). */
function openFilters() {
  const body = el(`<div>
      <div class="section"><h4>Media types</h4>
        <div class="filter-types">
          <button class="toggle-card" type="button" data-act="toggle-video">${icon("video")}Video</button>
          <button class="toggle-card" type="button" data-act="toggle-audio">${icon("audio")}Audio</button>
        </div>
      </div>
      <div class="section"><h4>Search</h4>
        <label class="row"><span class="label">Match case<small>Off: "beach" also finds "Beach"</small></span>
          <span class="switch"><input type="checkbox" data-case><span></span></span></label>
        <p class="note">Space between words = all must match. <b>|</b> = either one.</p>
      </div>
      <p class="note" data-matches></p>
    </div>`);
  const foot = el(`<div style="display:contents">
      <button class="gbtn" type="button" data-reset>Clear all</button>
      <button class="pbtn" type="button" data-close>Done</button>
    </div>`);
  const s = sheet({ title: "Filters", body, foot });
  const caseInput = $("[data-case]", body);
  caseInput.addEventListener("change", () => setCase(caseInput.checked));
  $("[data-reset]", s.node).addEventListener("click", () => resetFilters(true));
  if (S.roll) {
    const info = el(`<div class="section"><h4>This roll</h4>${rollInfoHTML()}
      <div class="stack" style="margin-top:10px"><button class="gbtn" type="button" data-apply>Use this roll's filters</button></div></div>`);
    $("[data-apply]", info).addEventListener("click", () => { applyRollFilters(); });
    body.appendChild(info);
  }
  const refresh = () => {
    const f = S.filters;
    $$('[data-act="toggle-video"]', body).forEach((b) => b.setAttribute("aria-pressed", String(f.video)));
    $$('[data-act="toggle-audio"]', body).forEach((b) => b.setAttribute("aria-pressed", String(f.audio)));
    caseInput.checked = !f.ignore_case;
    const total = S.server.total || 0;
    const matched = S.matched ?? total;
    $("[data-matches]", body).textContent = `${fmtNum(matched)} of ${plural(total, "item")} match${f.query ? ` “${f.query}”` : ""}.`;
  };
  D.filterSheet = { refresh };
  s.entry.onClose = () => { D.filterSheet = null; };
  refresh();
}

/* ================================================================= media */

function absoluteUrl(path) { return new URL(path, location.href).href; }
function vlcUrl(item) { return `vlc-x-callback://x-callback-url/stream?url=${encodeURIComponent(absoluteUrl(item.file))}`; }
function infuseUrl(item) { return `infuse://x-callback-url/play?url=${encodeURIComponent(absoluteUrl(item.file))}`; }
function downloadUrl(item) { return `${item.file}${item.file.includes("?") ? "&" : "?"}download=1`; }

function copyText(text, label) {
  const done = () => toast(`${label} copied.`, 2200);
  const fallback = () => { if (legacyCopy(text)) done(); else showCopyFallback(text, label); };
  if (navigator.clipboard && window.isSecureContext) {
    navigator.clipboard.writeText(text).then(done, fallback);
    return;
  }
  fallback();
}

/* execCommand copy; the contentEditable dance is what iOS Safari needs over plain http. */
const isIOS = /iP(hone|ad|od)/.test(navigator.userAgent)
  || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);

/* Plain-http fallback (no Clipboard API there): copy from a focused, selected textarea. */
function legacyCopy(text) {
  const before = document.activeElement;
  const ta = document.createElement("textarea");
  ta.value = text;
  ta.setAttribute("aria-hidden", "true");
  // Inside the viewport but invisible; 16px stops iOS from zooming in on focus.
  ta.style.cssText = "position:fixed;top:0;left:0;width:2em;height:2em;padding:0;border:0;outline:0;box-shadow:none;background:transparent;opacity:0;font-size:16px";
  document.body.appendChild(ta);
  if (isIOS) {
    // iOS Safari only copies a contentEditable selection made with a Range.
    ta.contentEditable = "true";
    const range = document.createRange();
    range.selectNodeContents(ta);
    const sel = window.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
  } else {
    ta.readOnly = true;
    ta.focus({ preventScroll: true });
    ta.select();
  }
  ta.setSelectionRange(0, text.length);
  let ok = false;
  try { ok = document.execCommand("copy"); } catch { ok = false; }
  window.getSelection().removeAllRanges();
  ta.remove();
  if (before && before.isConnected && typeof before.focus === "function") before.focus({ preventScroll: true });
  return ok;
}

function showCopyFallback(text, label) {
  const s = sheet({
    title: `Copy ${label.toLowerCase()}`,
    body: `<p class="note" style="margin:0 0 8px">Copying is blocked here. Select the text and copy it yourself.</p>
           <textarea class="field" rows="4" readonly>${esc(text)}</textarea>`,
    bottom: false,
    focus: "textarea",
  });
  const ta = $("textarea", s.node);
  ta.select();
  ta.setSelectionRange(0, text.length);
}

/* Player links are signed for 24 h; a home-screen app can stay open for days. */
const LINK_REFRESH_MS = 6 * 3600 * 1000;
function linksStale() { return S.roll && Date.now() - S.rollLoadedAt > LINK_REFRESH_MS; }
function withFreshLinks(fn) {
  if (!linksStale()) { fn(); return; }
  loadRoll(S.roll.index, { keepPage: true }).then(() => { if (!linksStale()) fn(); });
}

function activate(index) {
  if (S.view === "feed") {
    freshFeedItem(index).then((it) => it && activateItem(index, it), fail);
    return;
  }
  if (linksStale()) { withFreshLinks(() => activate(index)); return; }
  activateItem(index, pageItems()[index]);
}

function activateItem(index, item) {
  if (!item) return;
  S.selected = index;
  markSelected();
  const action = S.settings.tap_action || "browser";
  if (action === "vlc") { window.location.href = vlcUrl(item); return; }
  if (action === "infuse") { window.location.href = infuseUrl(item); return; }
  if (action === "menu" || !item.playable) { openCardMenu(index); return; }
  openPlayer(index);
}

function openCardMenu(index) {
  if (S.view === "feed") {
    freshFeedItem(index).then((it) => it && cardMenu(index, it), fail);
    return;
  }
  if (linksStale()) { withFreshLinks(() => openCardMenu(index)); return; }
  cardMenu(index, pageItems()[index]);
}

function cardMenu(index, item) {
  if (!item) return;
  S.selected = index;
  markSelected();
  const list = el(`<div class="menu-list"></div>`);
  let s = null;
  const add = (html, fn) => {
    const node = el(html);
    if (fn) node.addEventListener("click", fn);
    list.appendChild(node);
    return node;
  };
  const closeThen = (fn) => () => { s.close(); fn(); };
  if (item.playable) add(`<button class="menu-item strong" type="button">${icon("play")}Play here</button>`, closeThen(() => openPlayer(index)));
  else add(`<p class="menu-note" style="color:var(--warning)">Safari can't play .${esc(item.ext)} files. Open it in VLC or Infuse.</p>`);
  add(`<a class="menu-item ${item.playable ? "" : "strong"}" href="${esc(vlcUrl(item))}">${icon("external")}Open in VLC</a>`, () => s.close());
  add(`<a class="menu-item" href="${esc(infuseUrl(item))}">${icon("external")}Open in Infuse</a>`, () => s.close());
  add(`<p class="menu-note">These need the VLC or Infuse app on this device.</p>`);
  add(`<div class="menu-sep"></div>`);
  add(`<button class="menu-item" type="button">${icon("link")}Copy link<span class="hint">for other players</span></button>`, closeThen(() => copyText(absoluteUrl(item.file), "Link")));
  add(`<button class="menu-item" type="button">${icon("copy")}Copy path</button>`, closeThen(() => copyText(itemPath(item), "Path")));
  add(`<button class="menu-item" type="button">${icon("copy")}Copy file name</button>`, closeThen(() => copyText(item.name, "File name")));
  add(`<a class="menu-item" href="${esc(downloadUrl(item))}" download>${icon("download")}Download</a>`, () => s.close());
  add(`<div class="menu-sep"></div>`);
  add(`<button class="menu-item danger" type="button">${icon("trash")}Remove from library</button>`, closeThen(() => removeItem(item)));
  s = sheet({ title: item.title, sub: itemSub(item), body: list });
  s.body.style.padding = "0";
}

async function removeItem(item) {
  const ok = await confirmBox("Remove from library",
    `Remove “${item.title}” from the library index? The file itself stays untouched; a rescan brings it back.`,
    "Remove", true);
  if (!ok) return;
  try {
    await api("DELETE", `/api/media/${item.id}`);
    feedRemove(item.id);
    if (S.roll) {
      S.roll.items = S.roll.items.filter((it) => it.id !== item.id);
      S.roll.missing = (S.roll.missing || 0) + 1;
      S.page = Math.min(S.page, pageCount() - 1);
    }
    S.server.total = Math.max(0, S.server.total - 1);
    render();
    refreshCount();
    toast("Removed from the library index. Rescan to bring it back.", 4000);
  } catch (err) { fail(err); }
}

/* ================================================================= player */

function openPlayer(index) {
  let current = index;
  const node = el(`
    <div class="player" role="dialog" aria-modal="true" aria-label="Player">
      <div class="player-head">
        <button class="ibtn" type="button" data-close aria-label="Close player" data-icon="close"></button>
        <div class="t"><b></b><span></span></div>
        <button class="ibtn" type="button" data-prev aria-label="Previous item" data-icon="chevron-left"></button>
        <button class="ibtn" type="button" data-next aria-label="Next item" data-icon="chevron-right"></button>
        <button class="ibtn" type="button" data-more aria-label="More actions" data-icon="more"></button>
      </div>
      <div class="player-stage"></div>
      <div class="player-foot">
        <a class="gbtn" data-vlc>${icon("external")}VLC</a>
        <a class="gbtn" data-infuse>${icon("external")}Infuse</a>
      </div>
    </div>`);
  const stage = $(".player-stage", node);

  function show(i) {
    const items = ctxList();
    const item = items[i];
    if (!item) return;
    current = i;
    S.selected = i;
    markSelected();
    $(".t b", node).textContent = item.title;
    $(".t span", node).textContent = itemSub(item);
    $("[data-prev]", node).disabled = i <= 0;
    $("[data-next]", node).disabled = i >= items.length - 1;
    $("[data-vlc]", node).href = vlcUrl(item);
    $("[data-infuse]", node).href = infuseUrl(item);
    stage.innerHTML = "";
    if (!item.playable) {
      stage.appendChild(el(`<div class="player-error"><h3>Can't play .${esc(item.ext)} here</h3><p>The browser can't decode this format. Open it in VLC or Infuse instead.</p></div>`));
      return;
    }
    let media;
    if (item.kind === "video") {
      media = document.createElement("video");
      media.setAttribute("playsinline", "");
      media.poster = thumbUrl(item);
      stage.appendChild(media);
    } else {
      const wrap = el(`<div class="player-audio"><div class="cover" style="${placeholderStyle(item)}"><div class="ph">${icon("audio")}</div><img alt=""></div></div>`);
      const img = $("img", wrap);
      img.addEventListener("error", () => img.remove());
      img.src = thumbUrl(item);
      media = document.createElement("audio");
      wrap.appendChild(media);
      stage.appendChild(wrap);
    }
    media.controls = true;
    media.preload = "auto";
    media.src = item.file;
    media.addEventListener("error", () => {
      if (!stage.contains(media)) return;
      stage.innerHTML = "";
      stage.appendChild(el(`<div class="player-error"><h3>Playback failed</h3><p>The browser could not play this file (codec not supported). Try VLC or Infuse.</p></div>`));
    });
    const p = media.play();
    if (p && p.catch) p.catch(() => { /* autoplay blocked; controls stay */ });
  }

  const close = openLayer(node, { onClose: () => { stage.innerHTML = ""; }, focus: $("[data-close]", node) });
  $("[data-close]", node).addEventListener("click", close);
  $("[data-prev]", node).addEventListener("click", () => show(current - 1));
  $("[data-next]", node).addEventListener("click", () => show(current + 1));
  $("[data-more]", node).addEventListener("click", () => { close(); openCardMenu(current); });
  node.playerShow = (delta) => show(current + delta);
  show(index);
}

/* ================================================================== scans */

async function refreshState({ quiet = true } = {}) {
  try {
    const prevRunning = S.lastScanRunning;
    const prevTotal = S.server ? S.server.total : null;
    const prevRolls = S.server ? S.server.rolls : null;
    S.server = await api("GET", "/api/state");
    S.settings = { ...S.server.settings };
    applyTheme(S.settings.theme);
    const running = S.server.scan.running;
    S.lastScanRunning = running;
    if (prevTotal !== null && prevTotal !== S.server.total) { refreshCount(); feedLibraryChanged(); }
    else if (S.matched !== null && !filtersDirty()) S.matched = S.server.total;
    if (prevRunning && !running) {
      const sc = S.server.scan;
      toast(`Library updated: ${plural(sc.total >= 0 ? sc.total : S.server.total, "item")}.`, 3500);
      refreshCount();
      feedLibraryChanged();
      if (S.roll) await loadRoll(S.roll.index, { keepPage: true });
    } else if (prevRolls !== null && S.roll && S.server.rolls !== prevRolls && S.roll.index >= S.server.rolls) {
      S.roll = null; // history cleared elsewhere
    }
    schedulePoll();
    return S.server;
  } catch (err) {
    if (!quiet) fail(err);
    return null;
  }
}

function schedulePoll() {
  clearTimeout(S.pollTimer);
  const running = S.server && S.server.scan.running;
  S.pollTimer = setTimeout(async () => {
    await refreshState();
    // Never rebuild a roll's grid from the poll: only empty states and chrome change.
    if (!S.roll) render(); else renderChrome();
    updateSettingsLive();
  }, running ? 1000 : 30000);
}

async function startScan() {
  try {
    S.server.scan = await api("POST", "/api/scan");
    S.lastScanRunning = true;
    render();
    schedulePoll();
    updateSettingsLive();
    toast("Rescanning the library…", 2000);
  } catch (err) { fail(err); }
}

async function foldersChanged() {
  await refreshState();
  render();
  refreshCount();
  redrawSettings();
}

/* ========================================================= folder browser */

async function openFolderBrowser(startPath = "") {
  const body = el(`<div><div class="crumbs"></div><div class="dir-list"></div><p class="note" data-note></p></div>`);
  const foot = el(`<div style="display:contents">
      <button class="gbtn" type="button" data-close>Cancel</button>
      <button class="pbtn" type="button" data-add>${icon("folder-plus")}Add this folder</button>
    </div>`);
  const s = sheet({ title: "Add folder", sub: "Inside the container's media folder", body, foot, wide: true, tall: true });
  const addBtn = $("[data-add]", s.node);
  let current = "";

  async function go(path) {
    try {
      const r = await api("GET", `/api/browse?path=${encodeURIComponent(path)}`);
      current = r.path;
      const crumbs = $(".crumbs", body);
      const parts = r.path ? r.path.split("/") : [];
      crumbs.innerHTML = "";
      const rootBtn = el(`<button type="button">media</button>`);
      rootBtn.addEventListener("click", () => go(""));
      crumbs.appendChild(rootBtn);
      parts.forEach((part, i) => {
        crumbs.appendChild(el(`<span class="sep">/</span>`));
        const b = el(`<button type="button">${esc(part)}</button>`);
        b.addEventListener("click", () => go(parts.slice(0, i + 1).join("/")));
        crumbs.appendChild(b);
      });
      const list = $(".dir-list", body);
      list.innerHTML = "";
      if (r.parent !== null) {
        const up = el(`<button class="dir" type="button">${icon("chevron-left")}<span class="name">Up</span></button>`);
        up.addEventListener("click", () => go(r.parent));
        list.appendChild(up);
      }
      if (!r.dirs.length) list.appendChild(el(`<div class="dir-empty">No subfolders</div>`));
      r.dirs.forEach((d) => {
        const b = el(`<button class="dir" type="button">${icon("folder")}<span class="name">${esc(d.name)}</span>${d.in_library ? '<span class="tag">IN LIBRARY</span>' : ""}${icon("chevron-right")}</button>`);
        b.addEventListener("click", () => go(d.path));
        list.appendChild(b);
      });
      addBtn.disabled = r.in_library;
      $("[data-note]", body).textContent = r.in_library
        ? "This folder is already in your library."
        : `Adds /${r.path} and all its subfolders to the pool.`;
      s.body.scrollTop = 0;
    } catch (err) { fail(err); }
  }

  addBtn.addEventListener("click", async () => {
    try {
      await api("POST", "/api/folders", { path: current });
      s.close();
      toast(`Added /${current} — scanning…`, 3000);
      await foldersChanged();
    } catch (err) { fail(err); }
  });
  await go(startPath);
}

/* =============================================================== settings */

let settingsTab = "library";
let settingsView = null; // { body, tabs } while the settings sheet is open

const TABS = [["library", "Library"], ["random", "Dice"], ["look", "Look"], ["play", "Play"], ["about", "About"]];

function openSettings(tab) {
  if (tab) settingsTab = tab;
  const body = el(`<div></div>`);
  const tabs = el(`<div class="tabs" role="tablist">${TABS.map(([k, t]) => `<button class="tab" type="button" role="tab" data-tab="${k}">${t}</button>`).join("")}</div>`);
  const s = sheet({ title: "Settings", body, wide: true, tall: true });
  s.body.before(tabs);
  settingsView = { body, tabs };
  s.entry.onClose = () => { settingsView = null; };
  const pick = (b) => { settingsTab = b.dataset.tab; redrawSettings(); s.body.scrollTop = 0; };
  tabs.addEventListener("click", (e) => { const b = e.target.closest("[data-tab]"); if (b) pick(b); });
  tabs.addEventListener("keydown", (e) => {
    const list = $$("[data-tab]", tabs);
    const i = list.indexOf(document.activeElement);
    const go = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: list.length - 1 }[e.key];
    if (i < 0 || go === undefined) return;
    e.preventDefault();
    const b = list[(go + list.length) % list.length];
    pick(b);
    b.focus();
  });
  redrawSettings();
  const active = $(`[data-tab="${settingsTab}"]`, tabs);
  if (active) active.focus({ preventScroll: true });
}

function redrawSettings() {
  if (!settingsView) return;
  const scroller = settingsView.body.parentElement;
  const top = scroller.scrollTop;
  drawSettings(settingsView.body, settingsView.tabs);
  scroller.scrollTop = top;
}

/* Called from the poll: only touches the live bits, so focus and scroll stay put. */
function updateSettingsLive() {
  if (!settingsView || settingsTab !== "library") return;
  const srv = S.server;
  const stats = $("[data-live=stats]", settingsView.body);
  if (stats) stats.textContent = libraryStats();
  const scanBtn = $("[data-live=scan]", settingsView.body);
  if (scanBtn) {
    scanBtn.disabled = !srv.folders.length || srv.scan.running;
    scanBtn.lastChild.textContent = srv.scan.running ? "Scanning…" : "Rescan now";
  }
}

function libraryStats() {
  const srv = S.server;
  const kinds = srv.kinds || {};
  return `${plural(srv.total, "item")} — ${fmtNum(kinds.video || 0)} video, ${fmtNum(kinds.audio || 0)} audio.${srv.scan.running ? " Scanning…" : ""}`;
}

function switchRow(label, hint, key, onChange) {
  const row = el(`<label class="row"><span class="label">${esc(label)}${hint ? `<small>${esc(hint)}</small>` : ""}</span>
    <span class="switch"><input type="checkbox" ${S.settings[key] ? "checked" : ""}><span></span></span></label>`);
  $("input", row).addEventListener("change", (e) => { saveSettings({ [key]: e.target.checked }); if (onChange) onChange(e.target.checked); });
  return row;
}

function selectRow(label, hint, key, options, onChange) {
  const row = el(`<div class="row"><span class="label">${esc(label)}${hint ? `<small>${esc(hint)}</small>` : ""}</span>
    <select class="field" aria-label="${esc(label)}">${options.map(([v, t]) => `<option value="${esc(v)}" ${String(S.settings[key]) === String(v) ? "selected" : ""}>${esc(t)}</option>`).join("")}</select></div>`);
  $("select", row).addEventListener("change", (e) => {
    const raw = e.target.value;
    const value = typeof options[0][0] === "number" ? Number(raw) : raw;
    saveSettings({ [key]: value });
    if (onChange) onChange(value);
  });
  return row;
}

function section(title, ...children) {
  const sec = el(`<div class="section">${title ? `<h4>${esc(title)}</h4>` : ""}</div>`);
  children.filter(Boolean).forEach((c) => sec.appendChild(c));
  return sec;
}

function drawSettings(body, tabs) {
  tabs.querySelectorAll("[data-tab]").forEach((b) => {
    const on = b.dataset.tab === settingsTab;
    b.setAttribute("aria-selected", String(on));
    b.tabIndex = on ? 0 : -1;
  });
  body.innerHTML = "";
  const srv = S.server;
  const st = S.settings;

  if (settingsTab === "library") {
    const folders = el(`<div></div>`);
    if (!srv.folders.length) folders.appendChild(el(`<p class="muted" style="margin:4px 0 8px">No folders yet.</p>`));
    srv.folders.forEach((f) => {
      const row = el(`<div class="folder-row">${icon("folder")}<span class="path">/${esc(f.path)}${f.exists ? "" : "<small>Folder not found</small>"}</span>
        <button class="ibtn" type="button" aria-label="Remove /${esc(f.path)}" title="Remove folder" data-icon="trash"></button></div>`);
      $("button", row).addEventListener("click", async () => {
        const ok = await confirmBox("Remove folder", `Remove /${f.path} from the library? Its files leave the pool; nothing on disk is touched.`, "Remove", true);
        if (!ok) return;
        try {
          await api("POST", "/api/folders/remove", { path: f.path });
          await foldersChanged();
        } catch (err) { fail(err); }
      });
      folders.appendChild(row);
    });
    const actions = el(`<div class="stack" style="margin-top:10px">
        <button class="pbtn" type="button" data-add>${icon("folder-plus")}Add folder…</button>
        <button class="gbtn" type="button" data-live="scan" ${srv.folders.length && !srv.scan.running ? "" : "disabled"}>${icon("refresh")}<span>${srv.scan.running ? "Scanning…" : "Rescan now"}</span></button>
      </div>`);
    $("[data-add]", actions).addEventListener("click", () => openFolderBrowser());
    $("[data-live=scan]", actions).addEventListener("click", () => startScan());
    const stats = el(`<p class="note" data-live="stats">${esc(libraryStats())}</p>`);
    body.appendChild(section("Folders", folders, actions, stats));
    body.appendChild(section("Scanning",
      switchRow("Rescan on start", "Re-index when the container starts", "rescan_on_start"),
      selectRow("Automatic rescan", "Pick up new files in the background", "rescan_interval_sec", srv.rescan_intervals.map(([t, v]) => [v, t])),
    ));
    const danger = el(`<div class="stack">
        <button class="dbtn" type="button" data-karma>${icon("dice")}Reset karmic dice</button>
        <button class="dbtn" type="button" data-history ${srv.rolls ? "" : "disabled"}>${icon("trash")}Clear roll history</button>
      </div>`);
    $("[data-karma]", danger).addEventListener("click", async () => {
      if (!await confirmBox("Reset karmic dice", "Every item returns to full weight in the pool.", "Reset", true)) return;
      try { await api("POST", "/api/karma/reset"); toast("Karmic dice reset. Every item has full weight again.", 4000); } catch (err) { fail(err); }
    });
    $("[data-history]", danger).addEventListener("click", async () => {
      if (!await confirmBox("Clear roll history", "Every past roll is removed. Your library is not affected.", "Clear history", true)) return;
      try {
        await api("DELETE", "/api/history");
        S.roll = null; S.server.rolls = 0; S.page = 0;
        render();
        redrawSettings();
        toast("Roll history cleared.");
      } catch (err) { fail(err); }
    });
    body.appendChild(section("Reset", danger));
  }

  if (settingsTab === "random") {
    const modes = el(`<div>
      <label class="radio-card"><input type="radio" name="karma" value="pool" ${st.karma_mode !== "time" ? "checked" : ""}><div><b>Pool window</b><span>The last N picks are pushed out — the newest at ~0% chance, ramping back to full at the window edge.</span></div></label>
      <label class="radio-card"><input type="radio" name="karma" value="time" ${st.karma_mode === "time" ? "checked" : ""}><div><b>Time-based cooldown</b><span>Weight recovers over time around a half-life; items picked often get a small extra penalty.</span></div></label>
    </div>`);
    const poolRow = el(`<div class="row"><span class="label">Window size<small>How many recent picks are pushed out</small></span>
      <input class="field" type="number" min="1" step="1" value="${esc(st.pool_window_value)}" inputmode="numeric" aria-label="Window size">
      <select class="field" aria-label="Window unit"><option value="percent" ${st.pool_window_unit !== "count" ? "selected" : ""}>% of library</option><option value="count" ${st.pool_window_unit === "count" ? "selected" : ""}>rolls</option></select></div>`);
    const timeRow = el(`<div class="row"><span class="label">Half-life (hours)<small>When an item is back at ~50% weight</small></span>
      <input class="field" type="number" min="0.05" step="0.5" value="${esc(st.half_life_hours)}" inputmode="decimal" aria-label="Half-life in hours"></div>`);
    const sync = () => { poolRow.hidden = st.karma_mode === "time"; timeRow.hidden = st.karma_mode !== "time"; };
    modes.addEventListener("change", (e) => { if (e.target.name === "karma") { saveSettings({ karma_mode: e.target.value }); sync(); } });
    const [poolInput, poolUnit] = [$("input", poolRow), $("select", poolRow)];
    poolInput.addEventListener("change", () => {
      const v = Math.max(1, Math.round(Number(poolInput.value) || 1));
      poolInput.value = v;
      saveSettings({ pool_window_value: v });
    });
    poolUnit.addEventListener("change", () => saveSettings({ pool_window_unit: poolUnit.value }));
    const hlInput = $("input", timeRow);
    hlInput.addEventListener("change", () => {
      const v = Math.max(0.05, Number(hlInput.value) || 6);
      hlInput.value = v;
      saveSettings({ half_life_hours: v });
    });
    sync();
    body.appendChild(section("Karmic dice", modes, poolRow, timeRow,
      el(`<p class="note">No item repeats within a single roll either way.</p>`)));
  }

  if (settingsTab === "look") {
    body.appendChild(section("Theme",
      selectRow("Theme", "", "theme", [["system", "System"], ["dark", "Dark"], ["light", "Light"]], (v) => applyTheme(v))));
    const memory = el(`<div>
      <label class="radio-card"><input type="radio" name="mem" value="sticky" ${st.layout_memory !== "creation" ? "checked" : ""}><div><b>Sticky</b><span>Changing the layout also changes the roll you are looking at.</span></div></label>
      <label class="radio-card"><input type="radio" name="mem" value="creation" ${st.layout_memory === "creation" ? "checked" : ""}><div><b>Fixed</b><span>Each roll keeps the layout it was made with; changes apply to new rolls.</span></div></label>
    </div>`);
    memory.addEventListener("change", (e) => { saveSettings({ layout_memory: e.target.value }); renderChrome(); });
    body.appendChild(section("Layout changes", memory));
    body.appendChild(section("Cards",
      selectRow("File type & size", "", "card_details", [["hover", isTouch ? "Show (hover on desktop)" : "Show on hover"], ["always", "Always show"], ["never", "Hide"]], () => S.roll && renderRoll()),
      selectRow("Thumbnail quality", "Larger = sharper, slower first load", "thumb_width", srv.thumb_quality.map(([t, w]) => [w, `${t} (${w}px)`]), () => S.roll && renderRoll()),
    ));
    const thumbs = el(`<div class="row"><span class="label">Thumbnail cache<small><span data-cache>…</span> · ffmpeg ${srv.ffmpeg ? "found" : "missing — only audio covers"}</small></span>
      <button class="gbtn" type="button">Clear</button></div>`);
    api("GET", "/api/thumbs/stats").then((cache) => {
      const target = $("[data-cache]", thumbs);
      if (target) target.textContent = `${plural(cache.count, "file")}, ${fmtSize(cache.bytes) || "0 B"}`;
    }).catch(() => {});
    $("button", thumbs).addEventListener("click", async () => {
      try {
        const r = await api("POST", "/api/thumbs/clear");
        toast(`Cleared ${plural(r.removed, "thumbnail")}.`);
        redrawSettings();
        if (S.roll) renderRoll();
      } catch (err) { fail(err); }
    });
    const prepare = switchRow("Prepare all thumbnails", "Makes missing ones in the background when nothing else needs the server. Uses disk space and can take hours on a big library.", "thumb_prepare", () => redrawSettings());
    api("GET", "/api/thumbs/stats").then((cache) => {
      const hint = $("small", prepare);
      const note = { working: "Working on it…", done: "All done.", "disk full": "Paused: the disk is almost full.", error: "Stopped after an error (see the container log)." }[cache.prepare];
      if (hint && note && S.settings.thumb_prepare) hint.textContent = note;
    }).catch(() => {});
    body.appendChild(section("Thumbnails", thumbs, prepare));
  }

  if (settingsTab === "play") {
    body.appendChild(section("Tapping a card",
      selectRow("Action", "Formats Safari can't play always open the menu", "tap_action", [
        ["browser", "Play in the browser"], ["vlc", "Open in VLC"], ["infuse", "Open in Infuse"], ["menu", "Show the menu"],
      ]),
    ));
    body.appendChild(section("Players", el(`<div class="note" style="margin:0">
      <p style="margin:0 0 8px">The browser plays MP4, MOV, M4V, MP3, M4A, AAC, WAV and FLAC. For MKV, AVI, WMV and other formats use the free <b>VLC</b> app (or <b>Infuse</b>); the card menu hands the file over as a stream.</p>
      <p style="margin:0">Player links stay valid for 24 hours${srv.auth ? " and work without the password" : ""}.</p></div>`)));
  }

  if (settingsTab === "about") {
    const about = el(`<div><dl class="kv">
        <dt>Version</dt><dd>${esc(srv.version)}</dd>
        <dt>Library</dt><dd>${plural(srv.total, "item")}</dd>
        <dt>Rolls</dt><dd>${fmtNum(srv.rolls)}</dd>
        <dt>ffmpeg</dt><dd>${srv.ffmpeg ? "available" : "not found"}</dd>
      </dl>
      <div class="stack" style="margin-top:14px">
        ${isTouch ? "" : `<button class="gbtn" type="button" data-keys>${icon("keyboard")}Keyboard shortcuts</button>`}
        ${srv.auth ? `<button class="gbtn" type="button" data-logout>${icon("logout")}Log out</button>` : ""}
      </div></div>`);
    const keys = $("[data-keys]", about);
    if (keys) keys.addEventListener("click", showShortcuts);
    const lo = $("[data-logout]", about);
    if (lo) lo.addEventListener("click", async () => { await api("POST", "/api/logout").catch(() => {}); location.reload(); });
    body.appendChild(section("lib·rand", about));
  }
  hydrateIcons(body);
}

function showShortcuts() {
  const rows = [
    ["Ctrl+R", "Roll"], ["Alt+← / Alt+→", "Previous / next roll"], ["PgUp / PgDn", "Previous / next page of a roll"],
    ["Ctrl+I", "Roll details"], ["Ctrl+F or /", "Search"], ["Esc", "Clear search, then filters, then selection"],
    ["Arrow keys, Home, End", "Move the card selection"], ["Enter", "Play the selected card"],
    ["Ctrl+C", "Copy the selected card's path"], ["Menu key / Shift+F10", "Card menu"],
    ["L", "Layout"], ["Ctrl+O", "Add folder"], ["F5", "Rescan library"], ["Ctrl+,", "Settings"], ["F1 or ?", "Keyboard shortcuts"],
  ];
  sheet({
    title: "Keyboard shortcuts",
    body: `<table class="kbd-table">${rows.map(([k, v]) => `<tr><td>${k.split(" / ").map((p) => p.split(" or ").map((x) => `<kbd>${esc(x)}</kbd>`).join(" or ")).join(" / ")}</td><td>${esc(v)}</td></tr>`).join("")}</table>`,
    bottom: false,
  });
}

/* =================================================================== feed */
/* Endless shuffle of the matching items, in masonry columns. Cards are the grid's cards,
   only their height follows the thumbnail's own ratio (nothing is cropped). The shuffle
   and position survive a reload ("like TikTok") until reshuffled, filters change or the
   feed sat idle for FEED_IDLE_MS. The server side is read-only: no history, no karma. */

const FEED_PAGE = 24;
const FEED_IDLE_MS = 2 * 3600 * 1000; // long enough to watch a film without losing the feed
const FEED_KEEP = 120;          // cards remembered for a reload
const FEED_DOM_MAX = 600;       // cards in the page before the oldest are let go
const FEED_TRIM = 200;          // cards let go at once (all far above the view)
const FEED_AHEAD = 8;           // screens of cards kept ready below the view
const FEED_PENDING = 12;        // fetched cards waiting to be placed before the next page
const FEED_MEASURE_AHEAD = 8;   // waiting cards of unknown shape whose thumbnails load early
const FEED_RUNWAY = 2;          // screens: closer to the end than this, nothing waits for a shape
// Images stay loaded from 6 screens above to 4 below on one column (fewer with more
// columns, which show more cards per screen); further away they are released (iOS memory).
const FEED_IMG_ABOVE = 6;
const FEED_IMG_BELOW = 4;
const FEED_WAIT_MS = 1500;      // longest a card waits for its thumbnail's shape
const THUMB_SLOTS = 4;          // image loads at once (Safari: 6 connections per server)
const THUMB_SLOTS_NEW = 2;      // ... of which thumbnails the server may still be making (2 at once)
const FEED_STORE = "feed";

let F = null; // feed state while the feed is shown

function feedFiltersKey(f = S.filters) {
  return JSON.stringify([f.query, f.ignore_case, f.video, f.audio]);
}

function newSeed() { return Math.random().toString(36).slice(2, 12); }

function storeGet(key) {
  try { return localStorage.getItem("librand." + key); } catch { return null; }
}
function storeDel(key) {
  try { localStorage.removeItem("librand." + key); } catch { /* storage unavailable */ }
}

/* --- thumbnails: one queue for showing (nearest card first) and measuring ------------ */

/* A job: { fresh, priority(), start(), done() }. fresh = the server may still have to
   make it (unknown shape): at most THUMB_SLOTS_NEW of those at once, so they can't take
   every connection while the server works through them two at a time. */
const thumbJobs = new Set();
let thumbBusy = 0, thumbBusyFresh = 0, thumbSeq = 0;

function queueThumb(job) {
  thumbJobs.add(job);
  pumpThumbs();
}

function pumpThumbs() {
  while (thumbBusy < THUMB_SLOTS && thumbJobs.size) {
    let best = null, bestP = Infinity;
    for (const job of thumbJobs) {
      if (job.fresh && thumbBusyFresh >= THUMB_SLOTS_NEW) continue;
      const p = job.priority();
      if (p < bestP) { best = job; bestP = p; }
    }
    if (!best) return;
    thumbJobs.delete(best);
    thumbBusy++;
    if (best.fresh) thumbBusyFresh++;
    let finished = false;
    best.running = true;
    best.finish = () => {
      if (finished) return;
      finished = true;
      thumbBusy--;
      if (best.fresh) thumbBusyFresh--;
      best.done();
      pumpThumbs();
    };
    best.start();
  }
}

function dropThumbQueue() {
  for (const job of thumbJobs) job.done();
  thumbJobs.clear();
}

/* --- lifecycle ----------------------------------------------------------------------- */

function feedSaved() {
  try {
    const saved = JSON.parse(storeGet(FEED_STORE) || "null");
    if (!saved || saved.v !== 1 || Date.now() - saved.savedAt > FEED_IDLE_MS) return null;
    return saved;
  } catch { return null; }
}

/* boot: the page just loaded, so a remembered feed may bring its search back. */
function startFeed({ fresh = false, boot = false } = {}) {
  stopFeed();
  const saved = fresh ? null : feedSaved();
  if (boot && saved && saved.filters) {
    const f = saved.filters; // type/case filters come from settings and must still match
    if (f.video === S.filters.video && f.audio === S.filters.audio && f.ignore_case === S.filters.ignore_case) {
      S.filters.query = String(f.query || "");
      syncFilterUI();
      refreshCount();
    }
  }
  const restore = saved && saved.key === feedFiltersKey() ? saved : null;
  F = {
    gen: (F && F.gen + 1) || 1,
    filters: { ...S.filters },
    key: feedFiltersKey(),
    seed: restore ? restore.seed : newSeed(),
    fetchCycle: restore ? restore.cycle : 0,
    fetchAfter: restore ? restore.after : null,
    pool: null,
    pending: [],
    placed: [],
    els: [],
    recent: [],
    loading: false,
    failed: false,
    measured: new Map(),   // item id -> shape measured here (0 = no thumbnail)
    measuring: new Map(),
    waiting: false, waitTimer: 0, waitId: null, waitSince: 0, scrolledAt: 0,
    lastActive: Date.now(),
    cols: [], h: [], colW: 0, maxH: 0, gap: 0,
  };
  if (!restore) storeDel(FEED_STORE);
  D.grid.hidden = true;
  D.empty.hidden = true;
  D.feed.hidden = false;
  D.feedFoot.hidden = true;
  buildColumns();
  // Width changes without a resize event too (the scrollbar appears): re-measure then.
  let width = 0;
  F.ro = new ResizeObserver(([e]) => {
    if (Math.abs(e.contentRect.width - width) < 0.5) return;
    width = e.contentRect.width;
    relayoutFeed();
  });
  F.ro.observe(D.feed);
  if (!restore) window.scrollTo({ top: 0 });
  renderChrome();
  if (restore && restore.recent && restore.recent.length) restoreFeed(restore, F.gen);
  else maybeLoadMore();
}

function stopFeed() {
  if (!F) return;
  F.gen = -F.gen; // any late async work sees a stale generation
  if (F.io) F.io.disconnect();
  if (F.ro) F.ro.disconnect();
  clearTimeout(F.waitTimer);
  dropThumbQueue();
  D.feed.innerHTML = "";
  D.feedFoot.hidden = true;
  markedCard = null;
  F = null;
}

const feedAlive = (gen) => F && F.gen === gen;

async function restoreFeed(saved, gen) {
  try {
    const r = await api("POST", "/api/items", { ids: saved.recent.map((x) => x.id) });
    if (!feedAlive(gen)) return;
    // /api/items keeps the order and drops removed ids; walk both lists to map positions.
    let k = 0, anchor = null;
    saved.recent.forEach((entry, j) => {
      const item = r.items[k];
      if (!item || item.id !== entry.id) return; // removed from the library since
      k++;
      item.loadedAt = Date.now();
      item.key = entry.k;
      item.cycle = entry.c;
      item.known = item.ar != null;
      placeCard(item, entry.ar || fallbackRatio(item), item.ar === 0);
      if (j <= saved.anchorPos) anchor = F.els[F.els.length - 1];
    });
    if (anchor) window.scrollTo({ top: window.scrollY + anchor.getBoundingClientRect().top - saved.anchorDelta });
  } catch (err) {
    if (feedAlive(gen)) fail(err);
  }
  if (feedAlive(gen)) maybeLoadMore();
  if (feedAlive(gen) && F.placed.length) markSelected();
}

function setView(view) {
  if (view === S.view) return;
  S.view = view;
  storeSet("view", view);
  S.selected = -1;
  if (view === "feed") {
    startFeed();
  } else {
    stopFeed();
    D.feed.hidden = true;
    render();
  }
  renderChrome();
}

function reshuffleFeed() {
  if (!F) return;
  startFeed({ fresh: true });
}

const feedFiltersChanged = debounce(() => {
  if (S.view === "feed" && F && F.key !== feedFiltersKey()) startFeed({ fresh: true });
}, 400);

/* --- loading --------------------------------------------------------------------------- */

/* Px of placed cards below the bottom of the screen. Numbers only (no layout): this runs
   on every scroll event and after every placed card. */
function feedRunway() {
  return F.feedTop + Math.min(...F.h) - window.scrollY - window.innerHeight;
}

/* Called after placing, pages and every scroll: place and fetch while the end is near. */
function maybeLoadMore() {
  if (!F || !S.server) return;
  trimFeed();
  if (F.pending.length && F.waiting && feedRunway() < window.innerHeight * FEED_RUNWAY) placeReady();
  if (F.loading || F.failed || F.pending.length >= FEED_PENDING) return;
  if (F.placed.length && feedRunway() > window.innerHeight * (FEED_AHEAD - 1)) return;
  loadFeedPage(F.gen);
}

async function loadFeedPage(gen) {
  F.loading = true;
  if (!F.placed.length) showFeedFoot("loading");
  try {
    const body = { ...F.filters, seed: F.seed, cycle: F.fetchCycle, after: F.fetchAfter, limit: FEED_PAGE };
    const r = await api("POST", "/api/feed", body);
    if (!feedAlive(gen)) return;
    F.loading = false;
    F.pool = r.pool;
    if (!r.pool) { feedEmpty(); return; }
    D.empty.hidden = true;
    const cycle = F.fetchCycle;
    r.items.forEach((it) => { it.cycle = cycle; it.loadedAt = Date.now(); });
    F.pending.push(...r.items);
    if (r.more) F.fetchAfter = r.items[r.items.length - 1].key;
    else { F.fetchCycle += 1; F.fetchAfter = null; } // all shown: next shuffle, forever
    placeReady();
    maybeLoadMore();
  } catch (err) {
    if (!feedAlive(gen)) return;
    F.loading = false;
    F.failed = true; // until Retry: no hammering a server that is down
    showFeedFoot("error");
    fail(err);
  }
}

/* A pending card's thumbnail shape: from the server, or measured here; 0 = it has no
   thumbnail; undefined = not known yet (the server is probably still making it). */
function shapeOf(item) {
  if (item.ar != null) return item.ar;
  return F.measured.get(item.id);
}

/* Places every pending card that can go now. Cards whose shape is known go at once; one
   whose thumbnail is still being made doesn't hold back the others, and waits at most
   FEED_WAIT_MS (less when the feed's end comes close), then takes a default shape.
   Feed order otherwise, never ahead of the previous shuffle's leftovers (the memory
   resumes after the furthest card), and cards just shown wait out a cycle change. */
function placeReady() {
  if (!F) return;
  clearTimeout(F.waitTimer);
  F.waiting = false;
  let placed = 0;
  for (;;) {
    const i = nextPlaceable();
    if (i < 0) break;
    const [item] = F.pending.splice(i, 1);
    const shape = shapeOf(item);
    item.known = shape !== undefined;
    placeCard(item, shape > 0 ? shape : fallbackRatio(item), shape === 0);
    placed++;
  }
  measureAhead();
  if (placed) maybeLoadMore();
  if (F.placed.length && !F.failed) showFeedFoot(F.loading && !F.pending.length ? "loading" : "");
}

function nextPlaceable() {
  if (!F.pending.length) return -1;
  const hold = Math.min(30, Math.floor((F.pool || 0) / 2));
  const recent = new Set(hold ? F.recent.slice(-hold) : []);
  const cycle = Math.min(...F.pending.map((it) => it.cycle));
  let head = -1;
  for (let i = 0; i < F.pending.length; i++) {
    const it = F.pending[i];
    if (it.cycle !== cycle || recent.has(it.id)) continue;
    if (head < 0) head = i;
    if (shapeOf(it) !== undefined) return i;
  }
  if (head < 0) head = F.pending.findIndex((it) => it.cycle === cycle); // all just shown
  const it = F.pending[head];
  if (shapeOf(it) !== undefined) return head;
  const now = performance.now();
  if (F.waitId !== it.id) { F.waitId = it.id; F.waitSince = now; }
  const waited = now - F.waitSince;
  // While scrolling, nothing waits near the end (the flick must not hit the bottom);
  // standing still, a card waits a moment for its real shape.
  const moving = now - F.scrolledAt < 1000;
  if (waited >= FEED_WAIT_MS || (moving && feedRunway() < window.innerHeight * FEED_RUNWAY)) return head;
  F.waiting = true;
  F.waitTimer = setTimeout(placeReady, FEED_WAIT_MS - waited + 10);
  return -1;
}

/* Loads the thumbnails of the next few cards of unknown shape (after anything on screen). */
function measureAhead() {
  let n = 0;
  for (const item of F.pending) {
    if (n >= FEED_MEASURE_AHEAD) break;
    if (shapeOf(item) !== undefined) continue;
    n++;
    if (F.measuring.has(item.id)) continue;
    const gen = F.gen;
    const img = new Image();
    const job = {
      fresh: true,
      seq: ++thumbSeq,
      priority: () => 1e12 + job.seq,
      start() {
        const end = (ratio) => {
          img.onload = img.onerror = null;
          job.finish();
          if (!feedAlive(gen)) return;
          F.measuring.delete(item.id);
          F.measured.set(item.id, ratio);
          placeReady();
        };
        img.onload = () => end(img.naturalWidth && img.naturalHeight ? img.naturalWidth / img.naturalHeight : 0);
        img.onerror = () => end(0); // 204: no thumbnail
        try { img.fetchPriority = "low"; } catch { /* older Safari */ }
        img.src = thumbUrl(item);
      },
      done() {},
    };
    F.measuring.set(item.id, job);
    queueThumb(job);
  }
}

function fallbackRatio(item) { return item.kind === "audio" ? 1 : 16 / 9; }

/* --- layout ------------------------------------------------------------------------------ */

function feedColumnCount() {
  const cs = getComputedStyle(D.main);
  const w = D.main.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
  if (isPhone() && window.innerHeight >= window.innerWidth) return 1;
  return Math.max(1, Math.min(6, Math.floor((w + 6) / 306)));
}

function buildColumns() {
  const n = feedColumnCount();
  D.feed.innerHTML = "";
  F.cols = [];
  for (let i = 0; i < n; i++) {
    const col = document.createElement("div");
    col.className = "feed-col";
    D.feed.appendChild(col);
    F.cols.push(col);
  }
  F.h = F.cols.map(() => 0);
  measureColumns();
  F.anchorW = D.feed.clientWidth;
  // Fewer screens of images with more columns: each screen shows more cards.
  const above = Math.max(2, FEED_IMG_ABOVE / n), below = Math.max(2, FEED_IMG_BELOW / n);
  if (F.io) F.io.disconnect();
  F.io = new IntersectionObserver(onCardsSeen, { rootMargin: `${above * 100}% 0px ${below * 100}% 0px` });
}

/* Column heights are tracked as numbers (reading offsetHeight per card would make
   placing n cards cost n² layout work). A card is colW / ratio tall, capped at 85svh. */
function measureColumns() {
  const probe = document.createElement("div");
  probe.style.cssText = "position:absolute;visibility:hidden;height:85vh;height:85svh";
  document.body.appendChild(probe);
  F.maxH = probe.offsetHeight;
  probe.remove();
  F.colW = F.cols[0].getBoundingClientRect().width;
  F.gap = parseFloat(getComputedStyle(F.cols[0]).rowGap) || 0;
  F.feedTop = D.feed.getBoundingClientRect().top + window.scrollY;
}

function syncColumnHeights() {
  F.h = F.cols.map((col) => col.getBoundingClientRect().height);
}

function addToShortest(node, ratio) {
  let c = 0;
  for (let i = 1; i < F.h.length; i++) if (F.h[i] < F.h[c] - 1) c = i;
  F.cols[c].appendChild(node);
  F.h[c] += (F.cols[c].children.length > 1 ? F.gap : 0) + Math.min(F.colW / ratio, F.maxH);
}

function placeCard(item, ratio, noThumb = false) {
  const index = F.placed.length;
  const node = el(cardHTML(item, index));
  node.classList.add("feed");
  node.dataset.id = item.id;
  node.style.setProperty("--ar", ratio.toFixed(4));
  const img = $("img", node);
  img.removeAttribute("src");
  img.removeAttribute("loading");
  if (noThumb) img.remove(); // the card's placeholder shows
  item.ar = ratio;
  F.placed.push(item);
  F.els.push(node);
  F.recent.push(item.id);
  if (F.recent.length > 60) F.recent.shift();
  addToShortest(node, ratio);
  F.io.observe(node);
  if (S.selected < 0 && index === 0) markSelected();
  saveFeedSoon();
}

/* Images near the view load through the thumbnail queue, nearest first; further away
   they are released again (iOS memory). */
function onCardsSeen(entries) {
  for (const e of entries) {
    const node = e.target;
    const img = $("img", node);
    if (!img) continue;
    if (e.isIntersecting) {
      if (!node._job && !img.getAttribute("src")) showThumb(node, img);
    } else {
      releaseThumb(node, img);
    }
  }
}

function showThumb(node, img) {
  const item = F.placed[Number(node.dataset.index)];
  if (!item) return;
  const job = {
    fresh: !item.known,
    priority() {
      const r = node.getBoundingClientRect();
      return Math.abs(r.top + r.height / 2 - window.innerHeight / 2);
    },
    start() {
      img.onload = () => {
        img.onload = img.onerror = null;
        if (img.naturalWidth > 0) img.classList.add("loaded");
        job.finish();
      };
      img.onerror = () => {
        img.onload = img.onerror = null;
        img.remove(); // no thumbnail: the card's placeholder shows
        job.finish();
      };
      img.src = thumbUrl(item);
    },
    done() { if (node._job === job) node._job = null; },
  };
  node._job = job;
  queueThumb(job);
}

function releaseThumb(node, img) {
  const job = node._job;
  node._job = null;
  if (job && job.running) {
    img.onload = img.onerror = null;
    img.removeAttribute("src"); // cancels the download
    job.finish();
  } else if (job) {
    thumbJobs.delete(job);
  }
  if (img.getAttribute("src")) img.removeAttribute("src");
  img.classList.remove("loaded");
}

/* Column count changed (rotation, resize): re-deal the same cards, keep the top card. */
function relayoutFeed() {
  if (!F) return;
  // By now the browser has already reflowed (and maybe clamped the scroll), so the card
  // at the top is taken from before the width changed when there is one.
  const sameCols = feedColumnCount() === F.cols.length;
  if (sameCols && F.anchorW && Math.abs(D.feed.clientWidth - F.anchorW) < 0.5) {
    // Only the height changed (Safari's toolbar while scrolling): nothing moves, and a
    // scrollTo here would stop the flick.
    const colW = F.colW;
    measureColumns();
    if (Math.abs(F.colW - colW) > 0.5) syncColumnHeights();
    return;
  }
  const saved = F.lastAnchor && F.lastAnchor.node.isConnected ? F.lastAnchor : null;
  const anchor = saved || feedAnchor();
  if (sameCols) {
    measureColumns();
    syncColumnHeights();
  } else {
    buildColumns();
    F.els.forEach((node, i) => { addToShortest(node, F.placed[i].ar); F.io.observe(node); });
    // The columns were measured empty: if the scrollbar came back with the cards, they
    // are narrower now. Measure again and take the real heights.
    measureColumns();
    syncColumnHeights();
  }
  if (anchor) window.scrollTo({ top: window.scrollY + anchor.node.getBoundingClientRect().top - anchor.delta });
  F.anchorW = D.feed.clientWidth;
  F.lastAnchor = feedAnchor();
}

/* Remembers the card at the top while scrolling, for relayoutFeed. Scrolls caused by a
   width change (the browser clamping) are ignored, so the card from before it is kept. */
let anchorQueued = false;
function noteFeedAnchor() {
  if (anchorQueued) return;
  anchorQueued = true;
  requestAnimationFrame(() => {
    anchorQueued = false;
    if (!F || S.view !== "feed") return;
    const w = D.feed.clientWidth;
    if (F.anchorW && Math.abs(w - F.anchorW) > 0.5) return;
    F.anchorW = w;
    F.lastAnchor = feedAnchor();
  });
}

/* The earliest card at the top of the screen (below the top bar), by geometry. */
function feedAnchor() {
  const line = D.topbar.getBoundingClientRect().bottom;
  let best = null;
  for (const col of F.cols) {
    const kids = col.children;
    let lo = 0, hi = kids.length - 1, hit = -1;
    while (lo <= hi) { // first card whose bottom is below the line
      const m = (lo + hi) >> 1;
      if (kids[m].getBoundingClientRect().bottom > line) { hit = m; hi = m - 1; } else lo = m + 1;
    }
    if (hit < 0) continue;
    let node = kids[hit];
    while (node && !isCard(node)) node = node.nextElementSibling; // skip spacers and gaps
    if (!node) continue;
    if (!best || Number(node.dataset.index) < Number(best.dataset.index)) best = node;
  }
  return best ? { node: best, delta: best.getBoundingClientRect().top } : null;
}

function showFeedFoot(kind) {
  const foot = D.feedFoot;
  const text = {
    loading: "Loading…",
    error: "Couldn't load more.",
  }[kind];
  foot.hidden = !text;
  if (!text) return;
  foot.innerHTML = `<span>${esc(text)}</span>${kind === "error" ? '<button class="gbtn" type="button" data-act="feed-retry">Retry</button>' : ""}`;
}

/* Endless without growing: once the page holds FEED_DOM_MAX cards, the oldest FEED_TRIM
   (all far above the view) are removed. A spacer at the top of each column takes their
   place, so nothing below moves and the scroll position stays exact. */
function trimFeed() {
  if (F.els.length < FEED_DOM_MAX) return;
  if (F.els[FEED_TRIM - 1].getBoundingClientRect().bottom > -7 * window.innerHeight) return; // past the kept images
  // Measure first (one layout), then write.
  const heights = F.cols.map((col) => {
    const top = col.getBoundingClientRect().top;
    const keep = [...col.children].find((n) => n.classList.contains("card") && Number(n.dataset.index) >= FEED_TRIM);
    return keep ? keep.getBoundingClientRect().top - top - F.gap : col.getBoundingClientRect().height;
  });
  const gone = F.els.splice(0, FEED_TRIM);
  F.placed.splice(0, FEED_TRIM);
  for (const node of gone) {
    F.io.unobserve(node);
    const img = $("img", node);
    if (img) releaseThumb(node, img);
    node.remove();
  }
  for (const col of F.cols) { // gaps left by removed cards above the first kept one: in the spacer now
    for (const node of [...col.children]) {
      if (isCard(node)) break;
      if (node.classList.contains("feed-gap")) node.remove();
    }
  }
  if (gone.includes(markedCard)) markedCard = null;
  F.cols.forEach((col, i) => {
    let spacer = col.firstElementChild;
    if (!spacer || !spacer.classList.contains("feed-spacer")) {
      spacer = document.createElement("div");
      spacer.className = "feed-spacer";
      spacer.setAttribute("aria-hidden", "true");
      if (i === 0) spacer.textContent = "Earlier cards were let go to keep the feed fast.";
      col.prepend(spacer);
    }
    spacer.style.height = `${Math.max(0, heights[i])}px`;
  });
  syncColumnHeights();
  F.els.forEach((node, j) => { node.dataset.index = j; });
  S.selected = S.selected >= FEED_TRIM ? S.selected - FEED_TRIM : -1;
  markSelected();
}

const isCard = (node) => node && node.classList.contains("card");

function feedEmpty() {
  D.feedFoot.hidden = true;
  const srv = S.server;
  let kind = "no_match";
  if (!srv.folders.length) kind = "no_folders";
  else if (srv.scan.running && srv.total === 0) kind = "scanning";
  else if (srv.total === 0) kind = "no_media";
  showEmpty(kind);
  D.grid.hidden = true;
}

/* The library changed (scan, removal elsewhere): an empty feed tries again. */
function feedLibraryChanged() {
  if (!F || F.placed.length || F.loading) return;
  F.failed = false;
  maybeLoadMore();
}

/* --- memory --------------------------------------------------------------------------- */

function saveFeed() {
  if (!F || !F.placed.length) return;
  // Remember a window of cards around the one at the top; the shuffle resumes after it.
  const anchor = feedAnchor();
  const at = anchor ? Number(anchor.node.dataset.index) : F.placed.length - 1;
  const start = Math.max(0, Math.min(at - 20, F.placed.length - FEED_KEEP));
  const kept = F.placed.slice(start, start + FEED_KEEP);
  // Resume after the furthest card kept (held-back cards can come slightly out of order).
  let last = kept[0];
  for (const it of kept) if (it.cycle > last.cycle || (it.cycle === last.cycle && it.key > last.key)) last = it;
  const data = {
    v: 1, seed: F.seed, cycle: last.cycle, after: last.key, key: F.key,
    filters: { ...F.filters },
    savedAt: F.lastActive,
    recent: kept.map((it) => ({ id: it.id, ar: Number(it.ar.toFixed(4)), k: it.key, c: it.cycle })),
    anchorPos: anchor ? at - start : -1, anchorDelta: anchor ? anchor.delta : 0,
  };
  storeSet(FEED_STORE, JSON.stringify(data));
}
const saveFeedSoon = debounce(saveFeed, 1000);

/* Any scroll, tap, key or playing video counts as activity. */
function feedTouched() {
  if (!F) return;
  F.lastActive = Date.now();
  saveFeedSoon();
}

/* Back after a long break (tab or home-screen app kept alive): fresh shuffle. */
function feedResume() {
  if (F && Date.now() - F.lastActive > FEED_IDLE_MS) startFeed({ fresh: true });
}

/* --- items and keyboard ------------------------------------------------------------ */

/* An item removed from the library leaves the feed everywhere it was shown. */
function feedRemove(id) {
  if (!F) return;
  F.pending = F.pending.filter((it) => it.id !== id);
  if (!F.placed.some((it) => it.id === id)) return;
  const hadFocus = F.els.some((node, i) => F.placed[i].id === id && node.contains(document.activeElement));
  const keep = [], els = [];
  const line = D.topbar.getBoundingClientRect().bottom;
  F.placed.forEach((it, i) => {
    if (it.id === id) {
      const node = F.els[i];
      F.io.unobserve(node);
      const img = $("img", node);
      if (img) releaseThumb(node, img);
      const r = node.getBoundingClientRect();
      if (r.bottom <= line) {
        // Above the view: a gap of the same height keeps everything on screen still
        // (iOS Safari has no scroll anchoring).
        const gap = document.createElement("div");
        gap.className = "feed-gap";
        gap.style.height = `${r.height}px`;
        node.replaceWith(gap);
      } else {
        node.remove();
      }
      return;
    }
    keep.push(it);
    els.push(F.els[i]);
  });
  F.placed = keep;
  F.els = els;
  F.els.forEach((node, j) => { node.dataset.index = j; });
  syncColumnHeights();
  if (S.selected >= F.placed.length) S.selected = F.placed.length - 1;
  markSelected();
  if (hadFocus && markedCard) markedCard.focus({ preventScroll: true });
  saveFeedSoon();
  if (!F.placed.length) maybeLoadMore();
}

/* Arrow keys in masonry: up/down within a column, left/right to the nearest card beside. */
function feedNeighbour(key) {
  const cur = F.els[S.selected];
  if (!cur) return 0;
  if (key === "ArrowUp" || key === "ArrowDown") {
    const step = (n) => (key === "ArrowUp" ? n.previousElementSibling : n.nextElementSibling);
    let sib = step(cur);
    while (sib && !isCard(sib)) sib = step(sib);
    return sib ? Number(sib.dataset.index) : S.selected;
  }
  const c = F.cols.indexOf(cur.parentElement) + (key === "ArrowLeft" ? -1 : 1);
  const col = F.cols[c];
  const cards = col ? [...col.children].filter(isCard) : [];
  if (!cards.length) return S.selected;
  const r = cur.getBoundingClientRect();
  const mid = r.top + r.height / 2;
  let best = cards[0], dist = Infinity;
  for (const node of cards) {
    const b = node.getBoundingClientRect();
    const d = Math.abs(b.top + b.height / 2 - mid);
    if (d < dist) { dist = d; best = node; }
  }
  return Number(best.dataset.index);
}

/* Player links are signed for 24 h and a busy feed can live longer: refresh before use. */
async function freshFeedItem(index) {
  const item = F.placed[index];
  if (!item || Date.now() - item.loadedAt < LINK_REFRESH_MS) return item;
  const gen = F.gen;
  const r = await api("POST", "/api/items", { ids: [item.id] });
  if (!feedAlive(gen) || !r.items.length) return null;
  Object.assign(item, r.items[0], { loadedAt: Date.now() });
  return item;
}

/* ================================================================ keyboard */

function onKey(e) {
  const ctrl = e.ctrlKey || e.metaKey;
  const t = e.target;
  const typing = t.matches && t.matches("input, select, textarea");
  if (e.key === "Tab" && layers.length) { trapTab(e); return; }
  if (e.key === "Escape") {
    if (closeTopLayer()) { e.preventDefault(); return; }
    if (S.filters.query) { S.filters.query = ""; syncFilterUI(); refreshCount(); renderChrome(); feedFiltersChanged(); D.search.blur(); return; }
    if (typing) { t.blur(); return; }
    if (filtersDirty()) { resetFilters(); return; }
    if (S.selected >= 0) { S.selected = -1; markSelected(); }
    return;
  }
  const top = layers.length ? layers[layers.length - 1].node : null;
  if (top && top.classList.contains("player")) {
    if (e.key === "ArrowLeft" && e.altKey) { top.playerShow(-1); e.preventDefault(); }
    if (e.key === "ArrowRight" && e.altKey) { top.playerShow(1); e.preventDefault(); }
    return;
  }
  if (layers.length) return;
  const k = e.key.toLowerCase();
  const feed = S.view === "feed";
  if (ctrl && k === "r") { e.preventDefault(); doRoll(); return; }
  if (ctrl && k === "i") { e.preventDefault(); if (!feed) showRollInfo(); return; }
  if (ctrl && k === "f") { e.preventDefault(); D.search.focus(); D.search.select(); return; }
  if (ctrl && k === "o") { e.preventDefault(); openFolderBrowser(); return; }
  if (ctrl && e.key === ",") { e.preventDefault(); openSettings(); return; }
  if (e.key === "F5" && !ctrl) { e.preventDefault(); if (S.server && S.server.folders.length) startScan(); return; }
  if (e.key === "F1") { e.preventDefault(); showShortcuts(); return; }
  if (e.altKey && e.key === "ArrowLeft") { e.preventDefault(); if (!feed) changeRoll(-1); return; }
  if (e.altKey && e.key === "ArrowRight") { e.preventDefault(); if (!feed) changeRoll(1); return; }
  if (typing) {
    if (e.key === "Enter" && t === D.search) D.search.blur();
    return;
  }
  // Buttons, links and tabs keep their own Enter/Space/arrow behaviour.
  const onControl = t.closest && t.closest("button, a, [role=tab]") && !t.classList.contains("card");
  if (ctrl || e.altKey) {
    if (ctrl && k === "c" && S.selected >= 0 && !String(window.getSelection())) {
      e.preventDefault();
      copyText(itemPath(ctxList()[S.selected]), "Path");
    }
    return;
  }
  if (e.key === "/") { e.preventDefault(); D.search.focus(); return; }
  if (e.key === "?") { showShortcuts(); return; }
  if (k === "l" && !onControl) { openLayoutPicker($('.desk-only[data-act="layout"]') || $('[data-act="layout"]')); return; }
  if (!feed && e.key === "PageUp") { e.preventDefault(); changePage(-1); return; }
  if (!feed && e.key === "PageDown") { e.preventDefault(); changePage(1); return; }
  if (onControl) return;
  const n = ctxList().length;
  if (!n) return;
  const cur = S.selected;
  const moves = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -S.cols, ArrowDown: S.cols };
  if (e.key in moves) {
    e.preventDefault();
    if (cur < 0) select(0);
    else select(feed ? feedNeighbour(e.key) : cur + moves[e.key]);
    return;
  }
  if (e.key === "Home") { e.preventDefault(); select(0); return; }
  if (e.key === "End") { e.preventDefault(); select(n - 1); return; }
  if (cur < 0) return;
  if (e.key === "Enter" || (e.key === " " && t.classList && t.classList.contains("card"))) { e.preventDefault(); activate(cur); return; }
  if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) { e.preventDefault(); openCardMenu(cur); }
}

/* ================================================================== login */

function showLogin() {
  D.app.hidden = true;
  D.login.hidden = false;
  while (layers.length) closeTopLayer();
  D.app.inert = false;
  clearTimeout(S.pollTimer);
  setTimeout(() => D.loginPassword.focus(), 50);
}

async function submitLogin(e) {
  e.preventDefault();
  D.loginError.textContent = "";
  const btn = $("button", D.loginForm);
  btn.disabled = true;
  btn.textContent = "Checking…";
  try {
    await api("POST", "/api/login", { password: D.loginPassword.value });
    D.loginPassword.value = "";
    D.login.hidden = true;
    await boot();
  } catch (err) {
    D.loginError.textContent = err.status === 401 ? "Wrong password." : err.message;
    D.loginPassword.select();
  } finally {
    btn.disabled = false;
    btn.textContent = "Unlock";
  }
}

/* =================================================================== boot */

const ACTIONS = {
  "toggle-case": () => setCase(S.filters.ignore_case),
  "toggle-video": () => setKind("video", !S.filters.video),
  "toggle-audio": () => setKind("audio", !S.filters.audio),
  "clear-filters": () => { resetFilters(); D.search.focus(); },
  "prev-roll": () => changeRoll(-1),
  "next-roll": () => changeRoll(1),
  "prev-page": () => changePage(-1),
  "next-page": () => changePage(1),
  "roll-info": () => showRollInfo(),
  layout: (b) => openLayoutPicker(b),
  roll: () => doRoll(),
  "feed-retry": () => { if (F) { F.failed = false; showFeedFoot(""); maybeLoadMore(); } },
  settings: () => openSettings(),
  filters: () => openFilters(),
};

function setPlaceholder() {
  D.search.placeholder = isPhone() ? "Search" : "Search titles and folders";
}

function bindDom() {
  Object.assign(D, {
    app: $("#app"), topbar: $("#topbar"), main: $("#main"), grid: $("#grid"), empty: $("#empty"), dock: $("#dock"),
    emptyTitle: $("#empty-title"), emptyText: $("#empty-text"), emptyAction: $("#empty-action"),
    search: $("#search"), layer: $("#layer"), toast: $("#toast"),
    feed: $("#feed"), feedFoot: $("#feed-foot"),
    login: $("#login"), loginForm: $("#login-form"), loginPassword: $("#login-password"), loginError: $("#login-error"),
    filterSheet: null,
  });
  hydrateIcons(document.body);
  setPlaceholder();

  document.addEventListener("click", (e) => {
    const b = e.target.closest("[data-act]");
    if (!b || b.disabled) return;
    const fn = ACTIONS[b.dataset.act];
    if (fn) fn(b);
  });

  D.search.addEventListener("input", () => {
    S.filters.query = D.search.value;
    syncFilterUI();
    refreshCount();
    feedFiltersChanged();
  });
  // Phones: the dock would ride on top of the keyboard while typing.
  D.search.addEventListener("focus", () => { if (isPhone()) { document.body.classList.add("searching"); syncBottomHeight(); } });
  D.search.addEventListener("blur", () => { document.body.classList.remove("searching"); syncBottomHeight(); });
  D.loginForm.addEventListener("submit", submitLogin);

  D.main.addEventListener("click", (e) => {
    const card = e.target.closest(".card");
    if (!card) return;
    const index = Number(card.dataset.index);
    if (e.target.closest(".more")) { openCardMenu(index); return; }
    if (Date.now() - lastLongPress < 800) return;
    if (isTouch || e.detail >= 2) { activate(index); return; }
    select(index);
  });
  D.main.addEventListener("dblclick", (e) => { if (!isTouch) e.preventDefault(); });
  D.main.addEventListener("contextmenu", (e) => {
    const card = e.target.closest(".card");
    if (!card) return;
    e.preventDefault();
    if (Date.now() - lastLongPress < 800) return; // the long-press already opened it
    openCardMenu(Number(card.dataset.index));
  });
  // Long-press on touch opens the card menu.
  let lastLongPress = 0, pressTimer = 0, pressStart = null;
  D.main.addEventListener("touchstart", (e) => {
    const card = e.target.closest(".card");
    if (!card || e.touches.length !== 1 || e.target.closest(".more")) return;
    pressStart = { x: e.touches[0].clientX, y: e.touches[0].clientY };
    pressTimer = setTimeout(() => {
      pressTimer = 0;
      lastLongPress = Date.now();
      if (navigator.vibrate) navigator.vibrate(10);
      openCardMenu(Number(card.dataset.index));
    }, 500);
  }, { passive: true });
  const cancelPress = () => { clearTimeout(pressTimer); pressTimer = 0; };
  D.main.addEventListener("touchmove", (e) => {
    if (!pressStart) return;
    const p = e.touches[0];
    if (Math.abs(p.clientX - pressStart.x) > 8 || Math.abs(p.clientY - pressStart.y) > 8) cancelPress();
  }, { passive: true });
  D.main.addEventListener("touchend", (e) => {
    cancelPress();
    if (Date.now() - lastLongPress < 800) e.preventDefault();
  });
  D.main.addEventListener("touchcancel", cancelPress);

  document.addEventListener("keydown", onKey);
  let lastWidth = window.innerWidth;
  window.addEventListener("resize", debounce(() => {
    setPlaceholder();
    renderChrome();
    // Safari resizes the window height while its toolbar slides during a scroll: the feed
    // ignores that (re-anchoring would stop the flick); width changes re-deal the columns.
    const widthChanged = window.innerWidth !== lastWidth;
    lastWidth = window.innerWidth;
    if (S.view === "feed") { if (widthChanged) relayoutFeed(); }
    else if (S.roll && S.roll.items.length) fitGrid();
  }, 80));
  window.addEventListener("scroll", () => {
    if (S.view !== "feed" || !F) return;
    F.scrolledAt = performance.now();
    feedTouched();
    maybeLoadMore();
    noteFeedAnchor();
  }, { passive: true });
  // Activity keeps the feed alive; media events don't bubble, so listen while capturing.
  for (const type of ["pointerdown", "keydown", "timeupdate"]) document.addEventListener(type, feedTouched, { capture: true, passive: true });
  window.addEventListener("pagehide", () => saveFeed());
  window.addEventListener("pageshow", (e) => { if (e.persisted) feedResume(); });
  document.addEventListener("visibilitychange", async () => {
    if (document.visibilityState === "hidden") { saveFeed(); return; }
    if (document.visibilityState === "visible" && S.server) {
      feedResume();
      await refreshState();
      if (S.view === "feed") renderChrome();
      else if (linksStale()) await loadRoll(S.roll.index, { keepPage: true });
      else if (!S.roll) render(); else renderChrome();
    }
  });
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => applyTheme(S.settings.theme));
}

async function boot() {
  const auth = await api("GET", "/api/auth").catch(() => null);
  if (!auth) { D.app.hidden = false; showEmpty("offline"); return; }
  if (auth.required && !auth.ok) { showLogin(); return; }
  D.login.hidden = true;
  D.app.hidden = false;
  const srv = await refreshState({ quiet: false });
  if (!srv) return;
  const st = S.settings;
  S.filters = { query: S.filters.query || "", ignore_case: st.ignore_case !== false, video: st.filter_video !== false, audio: st.filter_audio !== false };
  if (!S.filters.video && !S.filters.audio) S.filters.video = S.filters.audio = true;
  syncFilterUI();
  S.matched = null;
  S.view = storeGet("view") === "feed" ? "feed" : "grid";
  if (srv.rolls > 0) await loadRoll(srv.rolls - 1); else render();
  if (S.view === "feed") startFeed({ boot: true });
  refreshCount();
}

if ("scrollRestoration" in history) history.scrollRestoration = "manual";
bindDom();
boot();
