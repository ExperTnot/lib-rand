/* lib-rand web: one page in plain JavaScript. */
"use strict";

/* ================================================================== icons */

const ICONS = {
  search: '<circle cx="7" cy="7" r="4.5"/><path d="M10.4 10.4 14 14"/>',
  left: '<path d="M10 3.5 5.5 8 10 12.5"/>',
  right: '<path d="M6 3.5 10.5 8 6 12.5"/>',
  settings: '<path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11"/><circle class="bgf" cx="5.8" cy="4.5" r="1.7"/><circle class="bgf" cx="10.4" cy="8" r="1.7"/><circle class="bgf" cx="6.6" cy="11.5" r="1.7"/>',
  video: '<rect x="1.7" y="4" width="9.3" height="8" rx="1.7"/><path d="m11 7.1 3.3-1.9v5.6L11 8.9"/>',
  audio: '<path d="M6.2 11.8V3.6l7-1.4v8.2"/><circle cx="4.4" cy="11.8" r="1.8"/><circle cx="11.4" cy="10.4" r="1.8"/>',
  close: '<path d="M4 4l8 8M12 4l-8 8"/>',
  folder: '<path d="M1.8 11.7V4.3A.9.9 0 0 1 2.7 3.4H6L7.6 5.2H13.3A.9.9 0 0 1 14.2 6.1V11.7A.9.9 0 0 1 13.3 12.6H2.7A.9.9 0 0 1 1.8 11.7Z"/>',
  more: '<circle class="f" cx="3.6" cy="8" r="1.15"/><circle class="f" cx="8" cy="8" r="1.15"/><circle class="f" cx="12.4" cy="8" r="1.15"/>',
};

function icon(name) {
  return `<svg class="ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]
    .replace(/class="f"/g, 'fill="currentColor" stroke="none"')
    .replace(/class="bgf"/g, 'fill="var(--surface)"')}</svg>`;
}

function hydrateIcons(root) {
  $$("[data-icon]:empty", root).forEach((node) => { node.innerHTML = icon(node.dataset.icon); });
}

/* ================================================================ helpers */

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

function el(html) {
  const tpl = document.createElement("template");
  tpl.innerHTML = html.trim();
  hydrateIcons(tpl.content);
  return tpl.content.firstElementChild;
}

function fmtSize(bytes) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes || 0, i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${v >= 100 || i === 0 ? fmtNum(Math.round(v)) : v.toFixed(1)} ${units[i]}`;
}

/* "12:34" or "1:02:03" for seconds; empty when they are not known. */
function fmtLength(seconds) {
  if (!seconds) return "";
  const s = Math.round(seconds), two = (n) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60;
  return h ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}

const fmtNum = (n) => (n || 0).toLocaleString();
const plural = (n, word) => `${fmtNum(n)} ${n === 1 ? word : word + "s"}`;

function debounce(fn, ms) {
  let t = 0;
  return (...args) => { clearTimeout(t); t = setTimeout(() => fn(...args), ms); };
}

/* localStorage may be switched off. */
function storeGet(key) {
  try { return localStorage.getItem("librand." + key); } catch { return null; }
}
function storeSet(key, value) {
  try { localStorage.setItem("librand." + key, value); } catch { /* not stored */ }
}

const isTouch = matchMedia("(hover: none)").matches;
const isIOS = /iP(hone|ad|od)/.test(navigator.userAgent)
  || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const phoneQuery = matchMedia("(max-width: 859.98px)");
const isPhone = () => phoneQuery.matches;
const itemPath = (it) => (it.folder ? `${it.folder}/${it.name}` : it.name);
const itemFacts = (it) => [
  [it.ext.toUpperCase(), fmtSize(it.size), fmtLength(it.length)].filter(Boolean).join(", "),
  it.mtime > 0 && `Changed ${new Date(it.mtime * 1000).toLocaleDateString([], { day: "numeric", month: "short", year: "numeric" })}`,
  it.folder && `In ${it.folder}`,
].filter(Boolean).join("\n");
const thumbUrl = (it) => `/api/media/${it.id}/thumb?v=${encodeURIComponent(it.v)}-${S.settings.thumb_width}`;

/* ==================================================================== api */

class ApiError extends Error {
  constructor(status, message) { super(message); this.status = status; }
}

async function api(method, url, body) {
  // keepalive: a removal is still sent when the page goes away.
  const opts = { method, headers: {}, credentials: "same-origin", keepalive: method === "DELETE" };
  if (body !== undefined) {
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  let res, text;
  try {
    res = await fetch(url, opts);
    text = await res.text();
  } catch { /* res or text stays empty */ }
  if (text === undefined || (res.status >= 502 && res.status <= 504)) { // the last ones: a proxy without its server
    setOnline(false);
    throw new ApiError(0, "No connection to the server.");
  }
  setOnline(true);
  if (res.status === 401 && url !== "/api/login") {
    showLogin();
    throw new ApiError(401, "Login required");
  }
  let data = null;
  try { data = JSON.parse(text); } catch { /* no JSON */ }
  if (!res.ok) throw new ApiError(res.status, data && typeof data.detail === "string" ? data.detail : `The server answered with error ${res.status}.`);
  return data;
}

/* ================================================================== state */

const S = {
  server: null,          // /api/state payload
  settings: {},
  filters: { query: "", ignore_case: true, video: true, audio: true },
  view: "grid",          // "grid" (rolls) or "feed" (endless shuffle)
  roll: null,            // /api/history/{i} payload
  rollLoadedAt: 0,       // player links in a roll expire after 24 h
  current: 0,            // the card in the tab order
  matched: null,         // items that the filters let through; null = not counted yet
  cols: 3,               // columns of the grid
  online: true,
};

const D = {}; // DOM refs
for (const id of ["app", "topbar", "main", "grid", "feed", "empty", "dock", "search", "count", "clear", "case", "filters", "video",
  "audio", "cards", "scan", "login", "password", "layer", "message"]) D[id] = document.getElementById(id);
D.feedFoot = $("#feed-foot");
D.filtersHome = D.filters.parentElement;
const acts = (name) => $$(`[data-act="${name}"]`, D.app);

/* ================================================================ message */

/* One line at the bottom. `ms: 0` stays until something replaces it. */
let messageTimer = 0;
function message(text, { ms = 4000, action = "", run } = {}) {
  clearTimeout(messageTimer);
  const [line, button] = D.message.children;
  line.textContent = text;
  button.hidden = !action;
  button.textContent = action;
  button.onclick = () => { D.message.hidden = true; if (run) run(); };
  D.message.hidden = !text;
  if (ms) messageTimer = setTimeout(() => { D.message.hidden = true; }, ms);
}

function fail(err, retry) {
  if (err.status === 401 || err.status === 0) return; // the login or the connection line shows it
  if (!(err instanceof ApiError)) console.error(err);
  message(err.message, { ms: 0, action: retry ? "Try again" : "Close", run: retry });
}

/* ============================================================= connection */

let pollTimer = 0, failures = 0;

function setOnline(online) {
  if (online === S.online) return;
  S.online = online;
  failures = online ? 0 : 1;
  if (online) {
    message("");
    if (S.server) {
      refreshCount();
      if (F && F.failed) retryFeed();
      if (Object.keys(unsaved).length) saveSettings({});
    }
  } else if (S.server) {
    message("No connection to the server. Trying again…", { ms: 0 });
  }
  schedulePoll();
  refresh();
}

/* Every second during a scan, else every 30; without a connection after 2, 4, 8, … seconds.
   Not while nobody sees the page: showing it asks at once. */
function schedulePoll() {
  clearTimeout(pollTimer);
  if (!D.login.hidden || document.hidden) return;
  const scanning = S.server && S.server.scan.running;
  pollTimer = setTimeout(poll, failures ? Math.min(30, 2 ** failures) * 1000 : scanning ? 1000 : 30000);
}

async function poll() {
  clearTimeout(pollTimer);
  if (!S.server) { await boot(); return; }
  try {
    const before = S.server, count = saves;
    const now = await api("GET", "/api/state");
    failures = 0;
    if (count !== saves) now.settings = S.server.settings; // saved since that was asked
    S.server = now;
    S.settings = { ...S.server.settings, ...unsaved };
    applyTheme();
    if (before.total !== S.server.total) { refreshCount(); if (F && !F.placed.length) retryFeed(); }
    if (before.scan.running && !S.server.scan.running) {
      if (before.total !== S.server.total || before.asked) message(`Library updated. It has ${plural(S.server.total, "item")}.`);
      if (S.roll) await loadRoll(S.roll.index);
    } else if (before.asked) {
      S.server.asked = true;
    }
    if (S.roll && S.roll.index >= S.server.rolls) S.roll = null; // cleared elsewhere
    refresh();
    updateLibraryStats();
  } catch (err) {
    if (err.status !== 0) console.error(err);
    failures += 1;
  }
  schedulePoll();
}

/* ================================================================= layers */

/* What lies over the cards: a menu, a list, the player, or a whole page. Each is one step
   of the browser's history, so Back closes it. */
const layers = [];
const FOCUSABLE = 'button:not([disabled]), a[href], input:not([disabled]), select:not([disabled]), textarea, summary, audio, video, [tabindex="0"]';
const focusables = (node) => $$(FOCUSABLE, node).filter((n) => n.offsetParent !== null);

function openLayer(node, { onClose, focus } = {}) {
  const entry = { node, onClose, restore: document.activeElement };
  D.layer.appendChild(node);
  layers.push(entry);
  lockScroll();
  D.app.inert = true;
  const target = focus || focusables(node)[0];
  if (target) target.focus({ preventScroll: true });
  syncHistory();
  return () => closeLayer(entry);
}

/* A mouse wheel would scroll the cards under a layer. The width of the scroll bar is kept
   free, so that nothing moves. */
function lockScroll() {
  if (isTouch) return;
  const page = document.documentElement, lock = layers.length > 0;
  if (lock === (page.style.overflow === "hidden")) return;
  document.body.style.paddingRight = lock ? `${innerWidth - page.clientWidth}px` : "";
  page.style.overflow = lock ? "hidden" : "";
}

function closeLayer(entry) {
  const i = layers.indexOf(entry);
  if (i < 0) return;
  layers.splice(i, 1);
  D.app.inert = layers.length > 0;
  lockScroll();
  if (entry.onClose) entry.onClose();
  entry.node.remove();
  if (entry.restore && entry.restore.isConnected) entry.restore.focus({ preventScroll: true });
  syncHistory();
}

const topLayer = () => layers[layers.length - 1];

function trapTab(e, node) {
  const items = focusables(node);
  if (!items.length) { e.preventDefault(); return; }
  const at = items.indexOf(document.activeElement);
  if (at < 0 || at === (e.shiftKey ? 0 : items.length - 1)) {
    e.preventDefault();
    items[e.shiftKey ? items.length - 1 : 0].focus();
  }
}

/* kind: "menu" (beside `at` on a PC, or above `at.above` when there is no room below),
   "side" (below the top bar's end), "page" (everything).
   Menus and side lists come from the bottom on a phone. */
function sheet({ title, sub = "", body = "", kind = "menu", at }) {
  const page = kind === "page";
  const node = el(`
    <div class="scrim ${kind}">
      <div class="sheet" role="dialog" aria-modal="true" aria-label="${esc(title)}">
        <div class="sheet-head">
          ${page ? '<button class="btn quiet square" type="button" data-close aria-label="Back" data-icon="left"></button>' : ""}
          <h2>${esc(title)}${sub ? `<small>${esc(sub)}</small>` : ""}</h2>
          ${page ? "" : '<button class="btn quiet square" type="button" data-close aria-label="Close" data-icon="close"></button>'}
        </div>
        <div class="sheet-body"></div>
      </div>
    </div>`);
  const content = $(".sheet-body", node);
  if (typeof body === "string") content.innerHTML = body; else content.append(body);
  let close = () => {};
  node.addEventListener("click", (e) => { if (e.target === node || e.target.closest("[data-close]")) close(); });
  const entry = {};
  close = openLayer(node, { onClose: () => entry.onClose && entry.onClose(), focus: focusables(content)[0] });
  if (at && !isPhone()) {
    const box = $(".sheet", node);
    node.classList.add("beside");
    box.style.left = `${Math.max(8, Math.min(at.x, innerWidth - box.offsetWidth - 8))}px`;
    const room = innerHeight - box.offsetHeight - 8, above = at.above - box.offsetHeight;
    box.style.top = `${at.y > room && above >= 8 ? above : Math.max(8, Math.min(at.y, room))}px`;
  }
  return Object.assign(entry, { node, body: content, close });
}

/* ================================================================ address */

/* The address holds the search, the filters, the view and the roll. `step` is how many
   layers were open at the current entry of the browser's history. */
let step = 0, moving = false, pushNext = false, historyTimer = 0;

function address() {
  const f = S.filters, q = new URLSearchParams();
  if (f.query) q.set("q", f.query);
  if (!f.ignore_case) q.set("case", "1");
  if (f.video !== f.audio) q.set("only", f.video ? "video" : "audio");
  if (S.view === "feed") q.set("view", "feed");
  else if (S.roll) q.set("roll", rollId(S.roll.index, S.roll.info.rolled));
  if (step && settingsPage) q.set("settings", "1");
  return `${location.pathname}?${q}`.replace(/\?$/, "");
}

function syncHistory(ms = 0) {
  clearTimeout(historyTimer);
  historyTimer = setTimeout(writeHistory, ms);
}

function writeHistory() {
  if (moving || !S.server) return;
  if (step > layers.length) { moving = true; history.go(layers.length - step); return; }
  const query = S.filters.query;
  document.title = query ? `${query} on lib-rand` : "lib-rand";
  if (pushNext && !step) history.pushState({ layer: 0 }, "", address());
  else history.replaceState({ layer: step }, "", address());
  pushNext = false;
  while (step < layers.length) { step++; history.pushState({ layer: step }, "", address()); }
}

window.addEventListener("popstate", () => {
  step = (history.state && history.state.layer) || 0;
  if (moving) { moving = false; writeHistory(); return; }
  if (layers.length !== step) { // Back closes a layer; Forward cannot open one again
    while (layers.length > step) closeLayer(topLayer());
    syncHistory();
    return;
  }
  readAddress();
});

/* Shows what the address says: after Back or Forward, and for a reload. */
async function readAddress() {
  const q = new URLSearchParams(location.search);
  const only = q.get("only");
  setFilters({ query: q.get("q") || "", ignore_case: !q.has("case"), video: only !== "audio", audio: only !== "video" });
  if (q.get("view") === "feed") { await showView("feed"); return; }
  const id = q.get("roll");
  const shown = S.roll && id === rollId(S.roll.index, S.roll.info.rolled);
  await showView("grid", { roll: shown ? null : id ? await findRoll(id) : -1 });
}

/* A roll goes by its time: its number shifts once 500 are stored and the oldest leave. */
function rollId(index, rolled) {
  return rolled ? String(rolled).replace(/[-:]/g, "").replace(" ", "-") : String(index + 1);
}

async function findRoll(id) {
  try {
    const { rolls } = await api("GET", "/api/history");
    const found = rolls.find((r) => rollId(r.index, r.rolled) === id);
    if (found) return found.index;
    if (rolls.length) message("That roll is no longer stored. This is the newest one.");
  } catch (err) { fail(err); }
  return -1;
}

/* =============================================================== settings */

function applyTheme() {
  const theme = S.settings.theme || "system";
  storeSet("theme", theme);
  const dark = theme === "dark" || (theme !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  $('meta[name="theme-color"]').content = dark ? "#17181d" : "#ffffff";
}

/* What the server did not take yet. It is sent again when the connection is back. */
const unsaved = {};
let saves = 0;

async function saveSettings(values) {
  Object.assign(S.settings, values);
  Object.assign(unsaved, values);
  const sent = { ...unsaved };
  const settle = () => { for (const key in sent) if (unsaved[key] === sent[key]) delete unsaved[key]; };
  try {
    await api("POST", "/api/settings", sent);
    saves += 1;
    Object.assign(S.server.settings, sent);
    settle();
  } catch (err) {
    if (err.status === 0) message("No connection to the server. Your change will be saved when it is back.", { ms: 0 });
    if (err.status === 0 || err.status === 401) return;
    settle();
    S.settings = { ...S.server.settings, ...unsaved };
    applyTheme();
    applyDetails();
    renderChrome();
    if (settingsPage) drawSettings();
    fail(err);
  }
}

/* ================================================================ filters */

const ALL = { query: "", ignore_case: true, video: true, audio: true };
const filtered = () => Object.keys(ALL).some((key) => S.filters[key] !== ALL[key]);

function setFilters(change) {
  Object.assign(S.filters, change);
  const { query, ignore_case, video, audio } = S.filters;
  const stored = { ignore_case, filter_video: video, filter_audio: audio };
  if (Object.keys(stored).some((key) => (S.settings[key] !== false) !== stored[key])) saveSettings(stored);
  if (D.search.value !== query) D.search.value = query;
  D.clear.hidden = !query;
  D.case.setAttribute("aria-pressed", String(!ignore_case));
  D.video.checked = video;
  D.audio.checked = audio;
  refreshCount();
  feedFiltersChanged();
  syncHistory(300);
}

/* One kind always stays on: switching off the last one switches to the other. */
function setKind(kind, on) {
  const other = kind === "video" ? "audio" : "video";
  setFilters(on ? { [kind]: true } : { [kind]: false, [other]: true });
}

let countSeq = 0;
const refreshCount = debounce(async () => {
  const seq = ++countSeq;
  try {
    const r = await api("POST", "/api/count", S.filters);
    if (seq !== countSeq) return; // an older answer arriving late
    S.matched = r.matched;
    S.server.total = r.total;
    renderChrome();
  } catch (err) { fail(err); }
}, 160);

/* On a phone the controls of the top bar move into a sheet. */
function openFilters() {
  const body = el(`<div><p class="note">Every word of the search must match. | means or: beach&nbsp;|&nbsp;snow</p>
    <button class="btn" type="button">Clear search and filters</button></div>`);
  body.prepend(D.filters);
  const s = sheet({ title: "Filters", body, kind: "side" });
  s.onClose = () => D.filtersHome.append(D.filters);
  const clear = $("button", body);
  const sync = () => { clear.disabled = !filtered(); };
  clear.addEventListener("click", () => { setFilters(ALL); sync(); });
  body.addEventListener("change", sync);
  sync();
}

/* =================================================================== grid */

/* The number of cards is stored as rows x columns; the page only uses the product. */
function cardCount() { return S.settings.grid_rows * S.settings.grid_cols; }

function fillCardChoice() {
  D.cards.innerHTML = `${S.server.presets.map(([r, c]) => `<option value="${r * c}">${plural(r * c, "card")}</option>`).join("")}<hr><option value="feed">Feed</option>`;
}

/* A new number applies to the next roll. */
function chooseCards(value) {
  if (value === "feed") { showView("feed", { push: true }); return; }
  const [rows, cols] = S.server.presets.find(([r, c]) => r * c === Number(value));
  saveSettings({ grid_rows: rows, grid_cols: cols });
  showView("grid", { push: true });
}

/* The space the grid may use, and the smallest card that is still usable in it. */
function gridRoom() {
  const cs = getComputedStyle(D.main);
  return {
    w: D.main.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight),
    h: window.innerHeight - D.topbar.offsetHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom),
    gap: parseFloat(getComputedStyle(D.grid).rowGap) || 6,
    min: window.innerWidth < 700 && window.innerHeight > window.innerWidth ? 150 : 112,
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
    if (!best || score > best.score) best = { score, cols, cardW, cardH };
  }
  if (best) return best;
  // A single row that is too flat for its cards stays as small as allowed.
  const cardW = maxCols === count ? Math.min(min, cell(w, maxCols)) : cell(w, maxCols);
  return { cols: maxCols, cardW, cardH: cardW * 9 / 16 };
}

/* Sizes the cards so the whole roll fits the window. */
function fitGrid() {
  if (S.view === "feed" || !S.roll || !S.roll.items.length) return;
  const room = gridRoom();
  const { cols, cardW, cardH } = fitCards(room, S.roll.items.length);
  S.cols = cols;
  D.grid.style.setProperty("--cols", cols);
  D.grid.style.setProperty("--card-ratio", cardW / cardH);
  D.grid.style.setProperty("--grid-width", `${Math.floor(cardW * cols + room.gap * (cols - 1))}px`);
}

function cardHTML(item, index) {
  const title = esc(item.title);
  return `
    <div class="card" role="listitem" data-index="${index}">
      <button class="open" type="button" tabindex="-1" aria-label="${title}, ${item.kind}">
        <span class="ph">${icon(item.kind)}</span>
        <img alt="" decoding="async">
        <span class="badge">${esc(item.ext.toUpperCase())} <span>${fmtSize(item.size)}</span></span>
        <span class="shade"><span class="title">${title}</span><span class="foot"><span class="sub">${esc(item.folder)}</span><span class="len">${fmtLength(item.length)}</span></span></span>
      </button>
      <button class="more" type="button" tabindex="-1" aria-label="More for ${title}">${icon("more")}</button>
      ${goneHTML(item)}
    </div>`;
}

/* How long the cards play. The server knows most files; the others are read a few at a time
   while their cards are there. */
const unread = new Set();
let reading = false;

function wantLength(item) {
  if (!item || item.length !== null) return;
  unread.add(item);
  if (!reading) readLengths();
}

async function readLengths() {
  reading = true;
  await null; // until all cards of a roll have asked
  try {
    while (unread.size) {
      const shown = new Set(shownItems());
      for (const item of unread) if (!shown.has(item) || item.length !== null) unread.delete(item);
      const ids = [...new Set([...unread].map((item) => item.id))].slice(0, 4);
      if (!ids.length) break;
      const { lengths } = await api("POST", "/api/lengths", { ids });
      shownItems().forEach((item, i) => {
        if (!ids.includes(item.id)) return;
        item.length = lengths[item.id] || 0;
        $(".len", cardAt(i)).textContent = fmtLength(item.length);
      });
      for (const item of unread) if (ids.includes(item.id)) unread.delete(item);
    }
  } catch { unread.clear(); } // they are asked for again with the next cards
  reading = false;
}

function renderRoll() {
  const items = S.roll.items;
  D.empty.hidden = true;
  D.grid.hidden = false;
  clearCards(D.grid);
  D.grid.innerHTML = items.map(cardHTML).join("");
  [...D.grid.children].forEach((node, i) => showThumb(node, items[i]));
  setCurrent(S.current);
  fitGrid();
}

/* The cards on the screen: the roll's, or the placed ones of the feed in its order. */
const shownItems = () => (F ? F.placed : S.roll ? S.roll.items : []);
const cardAt = (i) => (F ? F.els : D.grid.children)[i] || null;

/* One card is in the tab order; the arrow keys move on from it. */
let marked = null;
function setCurrent(index, focus = false) {
  if (marked) $$("button", marked).forEach((b) => { b.tabIndex = -1; });
  S.current = Math.max(0, Math.min(shownItems().length - 1, index));
  marked = cardAt(S.current);
  if (!marked) return;
  $$("button", marked).forEach((b) => { b.tabIndex = 0; });
  if (!focus) return;
  ($(".gone button", marked) || $(".open", marked)).focus({ preventScroll: true });
  marked.scrollIntoView({ block: "nearest" });
}

/* ================================================================ empties */

const EMPTIES = {
  no_folders: ["No folders yet", "Add a folder with videos or music.", "Add folder", () => openFolders()],
  scanning: ["Reading your folders…", "The first items can take a minute.", "", null],
  no_media: ["No videos or music found", "Add another folder, or rescan when there are files.", "Open settings", () => openSettings()],
  no_rolls: ["Nothing rolled yet", "", "", null],
  empty_roll: ["The items of this roll are gone", "They are no longer in your library.", "", null],
  no_match: ["No matches", "Nothing in your library matches the search and filters.", "Clear search and filters", () => setFilters(ALL)],
  offline: ["No connection to the server", "Trying again…", "Try now", () => boot()],
};

function showEmpty(kind) {
  const [title, text, action, run] = EMPTIES[kind];
  const [h2, p, button] = D.empty.children;
  D.grid.hidden = true;
  clearCards(D.grid);
  D.empty.hidden = false;
  h2.textContent = title;
  p.textContent = kind === "no_rolls" ? `Roll picks ${fmtNum(Math.min(cardCount(), S.server.total))} of your ${plural(S.server.total, "item")} at random.` : text;
  button.hidden = !action;
  button.textContent = action;
  button.onclick = run;
}

function libraryGap() {
  const srv = S.server;
  if (!srv.folders.length) return "no_folders";
  if (srv.total) return "";
  return srv.scan.running ? "scanning" : "no_media";
}

function render() {
  if (!S.server) return;
  renderChrome(); // first: the cards get the space that the bars leave
  if (S.view === "grid") {
    if (S.roll && S.roll.items.length) renderRoll();
    else if (!S.roll && S.server.rolls) {
      D.empty.hidden = true;
      if (S.online && !loadingRoll) loadRoll(-1);
    }
    else showEmpty(libraryGap() || (S.roll ? "empty_roll" : "no_rolls"));
  }
}

/* After news from the server. The cards of a roll are never rebuilt from here. */
function refresh() {
  if (S.roll) renderChrome(); else render();
}

const matches = () => S.matched ?? S.server.total;
const canRoll = () => Boolean(S.server) && S.online && matches() > 0;

/* Everything but the cards. Cheap, so call it after any change. */
function renderChrome() {
  const srv = S.server;
  if (!srv) return;
  const feed = S.view === "feed", n = matches();

  D.count.textContent = !srv.total ? "" : n ? plural(n, "item") : "No matches";
  D.count.classList.toggle("none", srv.total > 0 && !n);
  D.cards.value = feed ? "feed" : String(cardCount());
  acts("roll").forEach((b) => {
    b.disabled = !canRoll();
    b.textContent = feed ? "Shuffle" : "Roll";
    b.title = `${b.textContent} (R)`;
  });
  acts("prev-roll").concat(acts("next-roll")).forEach((b) => { b.hidden = feed || !srv.rolls; });
  acts("prev-roll")[0].disabled = !S.roll || S.roll.index <= 0;
  acts("next-roll")[0].disabled = !S.roll || S.roll.index >= srv.rolls - 1;
  acts("past").forEach((b) => { b.disabled = !srv.rolls; });
  const { ignore_case, video, audio } = S.filters;
  const on = Number(!ignore_case) + Number(!(video && audio));
  $("#filters-btn").textContent = on ? `Filters (${on})` : "Filters";
  D.scan.hidden = !srv.scan.running;
  syncBottomHeight();
}

function syncBottomHeight() {
  document.documentElement.style.setProperty("--bottom-h", `${D.dock.offsetHeight}px`);
}

/* ================================================================== rolls */

/* Shows a stored roll; `index` -1 is the newest. `push`: Back returns to the one before. */
let wanted = 0, rollSeq = 0, loadingRoll = false;
async function loadRoll(index, { push = false } = {}) {
  const seq = ++rollSeq;
  wanted = index;
  loadingRoll = true;
  try {
    const roll = await api("GET", `/api/history/${index}`);
    if (seq !== rollSeq) return;
    if (!S.roll || S.roll.index !== roll.index || push) S.current = 0;
    S.roll = roll;
    S.rollLoadedAt = Date.now();
    S.server.rolls = roll.count;
    wanted = roll.index;
    if (push) { pushNext = true; window.scrollTo({ top: 0 }); }
  } catch (err) {
    if (seq !== rollSeq) return;
    if (err.status !== 404) { fail(err, () => loadRoll(index, { push })); return; }
    S.roll = null;
    S.server.rolls = 0;
  } finally {
    if (seq === rollSeq) loadingRoll = false;
  }
  render();
  syncHistory();
}

let rolling = false;
async function doRoll() {
  if (S.view === "feed") { if (F) startFeed({ fresh: true }); return; }
  if (rolling) return;
  rolling = true;
  try {
    await commitRemoval();
    const { index } = await api("POST", "/api/roll", S.filters);
    await loadRoll(index, { push: true });
  } catch (err) {
    if (err.status === 409) refreshCount(); // "No matches" beside the search says it
    else fail(err, doRoll);
  } finally {
    rolling = false;
  }
}

function changeRoll(delta) {
  if (S.view === "feed" || !S.roll) return;
  const target = wanted + delta;
  if (target >= 0 && target < S.server.rolls) loadRoll(target, { push: true });
}

/* The only way into a view. The grid shows the stored roll `roll` (-1 is the newest), or the
   one it had before. `boot`: see startFeed. */
async function showView(view, { push = false, roll = null, boot = false } = {}) {
  if (view !== S.view) {
    S.view = view;
    storeSet("view", view);
    S.current = 0;
    pushNext = pushNext || push;
    if (view === "feed") startFeed({ boot });
    else { stopFeed(); D.feed.hidden = true; }
    syncHistory();
  }
  if (roll !== null && !S.roll) renderChrome(); else render();
  if (view === "grid" && roll !== null) await loadRoll(roll, { push });
}

/* "Today 16:05" for the server's "2026-12-23 16:05:12". */
function fmtTime(rolled) {
  const d = new Date(String(rolled).replace(" ", "T"));
  if (!rolled || isNaN(d)) return "Unknown time";
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 864e5);
  if (days === 0) return `Today ${time}`;
  if (days === 1) return `Yesterday ${time}`;
  const year = d.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return `${d.toLocaleDateString([], { day: "numeric", month: "short", year })} ${time}`;
}

const rollFilters = (r) => ({ query: String(r.query || ""), ignore_case: r.ignore_case !== false, video: r.video !== false, audio: r.audio !== false });

async function openPast() {
  if (!S.server.rolls) return;
  const s = sheet({ title: "Past rolls", kind: "side" });
  let rolls;
  try {
    ({ rolls } = await api("GET", "/api/history"));
  } catch (err) { s.close(); fail(err, openPast); return; }
  const at = S.view === "feed" ? -1 : rolls.findIndex((r) => S.roll && r.index === S.roll.index);
  const list = el('<ul class="past"></ul>');
  s.body.append(list);
  const more = el('<button class="btn wide" type="button">Show more</button>');
  s.body.append(more);
  const grow = (upTo) => {
    for (const r of rolls.slice(list.children.length, upTo)) list.append(pastRow(r, s));
    more.hidden = list.children.length >= rolls.length;
  };
  grow(Math.max(50, at + 10));
  more.addEventListener("click", () => {
    const next = list.children.length;
    grow(next + 100);
    $("button", list.children[next]).focus();
  });
  const row = list.children[Math.max(0, at)];
  if (row) { $("button", row).focus({ preventScroll: true }); row.scrollIntoView({ block: "nearest" }); }
}

function pastRow(r, s) {
  const f = rollFilters(r);
  const what = [f.query, f.audio ? "" : "Video only", f.video ? "" : "Audio only", f.ignore_case ? "" : "Match case"].filter(Boolean).join(", ");
  const shown = S.view === "grid" && S.roll && S.roll.index === r.index;
  const row = el(`<li><button class="item" type="button" ${shown ? 'aria-current="true"' : ""}>
      <span>${esc(fmtTime(r.rolled))}</span><span class="what">${esc(what)}</span><span>${plural(r.items, "card")}</span></button></li>`);
  $("button", row).addEventListener("click", () => {
    s.close();
    if (shown) return;
    showView("grid", { push: true, roll: r.index });
  });
  if (!shown) return row;
  const { info, missing } = S.roll;
  const facts = [info.pool_size != null && `Picked from ${plural(info.pool_size, "item")}.`,
    missing && `${plural(missing, "item")} no longer in the library.`].filter(Boolean).join(" ");
  if (facts) row.append(el(`<p class="note">${facts}</p>`));
  if (Object.keys(f).some((key) => f[key] !== S.filters[key])) {
    const use = el('<button class="btn" type="button">Use its search and filters</button>');
    use.addEventListener("click", () => { s.close(); setFilters(f); });
    row.append(use);
  }
  return row;
}

/* ================================================================= media */

/* What this browser may be able to play. Some play .mov and .m4v without admitting it. */
const TYPES = {
  mp4: ["video/mp4"], m4v: ["video/x-m4v", "video/mp4"], mov: ["video/quicktime", "video/mp4"], "3gp": ["video/3gpp"],
  webm: ["video/webm"], mkv: ["video/x-matroska", 'video/x-matroska; codecs="avc1.42E01E"'],
  avi: ["video/x-msvideo"], wmv: ["video/x-ms-wmv"], ts: ["video/mp2t"],
  mp3: ["audio/mpeg"], m4a: ["audio/mp4"], aac: ["audio/aac"], wav: ["audio/wav"], flac: ["audio/flac"],
  ogg: ["audio/ogg"], opus: ['audio/ogg; codecs="opus"'],
};
const canPlay = (item) => (TYPES[item.ext] || []).some((type) => D.probe.canPlayType(type));
D.probe = document.createElement("video");

const absoluteUrl = (path) => new URL(path, location.href).href;
const downloadUrl = (item) => `${item.file}${item.file.includes("?") ? "&" : "?"}download=1`;

/* Apps that take the file over. Their links exist on iPhone and iPad only. */
const APPS = !isIOS ? [] : [
  ["vlc", "VLC", (item) => `vlc-x-callback://x-callback-url/stream?url=${encodeURIComponent(absoluteUrl(item.file))}`],
  ["infuse", "Infuse", (item) => `infuse://x-callback-url/play?url=${encodeURIComponent(absoluteUrl(item.file))}`],
];
const cannotPlay = (item) => `This browser can't play .${item.ext} files. ${isIOS ? "Open it in VLC or Infuse." : "Download it, or copy the link into a player such as VLC."}`;

async function copyText(text, label) {
  try {
    if (!legacyCopy(text)) await navigator.clipboard.writeText(text);
    message(`${label} copied.`, { ms: 2200 });
  } catch {
    const s = sheet({ title: `Copy ${label.toLowerCase()}`, body: `<p class="note">Copying is blocked here. Copy the selected text yourself.</p><textarea class="field" rows="4" readonly>${esc(text)}</textarea>` });
    $("textarea", s.body).select();
  }
}

/* The clipboard API needs https, and most home servers have none. */
function legacyCopy(text) {
  const before = document.activeElement;
  const ta = document.createElement("textarea");
  ta.value = text;
  // Inside the viewport but invisible; 16px stops iOS from zooming in on focus.
  ta.style.cssText = "position:fixed;top:0;left:0;width:2em;height:2em;padding:0;border:0;opacity:0;font-size:16px";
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
  try { ok = document.execCommand("copy"); } catch { /* stays false */ }
  window.getSelection().removeAllRanges();
  ta.remove();
  if (before) before.focus({ preventScroll: true });
  return ok;
}

/* The item at `index` with player links that still work: they are signed for 24 h, and a
   home-screen app can stay open for days. */
const LINK_REFRESH_MS = 6 * 3600 * 1000;
async function freshItem(index) {
  if (S.view === "feed") return freshFeedItem(index);
  if (S.roll && Date.now() - S.rollLoadedAt > LINK_REFRESH_MS) await loadRoll(S.roll.index);
  return S.roll && S.roll.items[index];
}

async function activate(index) {
  const item = await freshItem(index).catch(fail);
  if (!item || isGone(item)) return;
  const action = S.settings.tap_action;
  const app = APPS.find(([key]) => key === action);
  if (app) location.href = app[2](item);
  else if (action === "menu" || !canPlay(item)) openCardMenu(index);
  else openPlayer(index);
}

async function openCardMenu(index, at) {
  const item = await freshItem(index).catch(fail);
  if (!item || isGone(item)) return;
  const list = el('<div class="menu-list"></div>');
  const r = cardAt(index).getBoundingClientRect();
  let s;
  const add = (html, run) => {
    const node = el(html);
    if (run) node.addEventListener("click", () => { s.close(); run(); });
    list.append(node);
  };
  const button = (label, run, cls = "") => add(`<button class="item ${cls}" type="button">${label}</button>`, run);
  if (canPlay(item)) button("Play", () => openPlayer(index));
  else add(`<p class="note">${esc(cannotPlay(item))}</p>`);
  for (const [, name, url] of APPS) add(`<a class="item" href="${esc(url(item))}">Open in ${name}</a>`, () => {});
  add(`<a class="item" href="${esc(downloadUrl(item))}" download>Download</a>`, () => {});
  button("Copy link", () => copyText(absoluteUrl(item.file), "Link"));
  button("Copy path", () => copyText(itemPath(item), "Path"));
  button("Copy file name", () => copyText(item.name, "File name"));
  button("Remove from library", () => removeItem(index), "danger");
  // Once the list is complete: its height decides where the menu goes.
  s = sheet({ title: item.title, sub: itemFacts(item), body: list, at: at || { x: r.left + 8, y: r.top + 8 } });
  $(".item", list).focus({ preventScroll: true });
}

/* --- removing ----------------------------------------------------------------------- */

/* The server forgets when and how often a removed item was picked, so it hears of a
   removal only when the time for an undo is over. Until then the card stays as a note. */
const UNDO_MS = 10000;
let removal = null; // { id, timer }

const isGone = (item) => item.gone || (removal !== null && removal.id === item.id);

function goneHTML(item) {
  if (!isGone(item)) return "";
  return `<div class="gone"><span>Removed from the library</span>${item.gone ? "" : '<button class="btn" type="button" data-act="undo">Undo</button>'}</div>`;
}

function drawGone(id) {
  shownItems().forEach((item, i) => {
    if (item.id !== id) return;
    const note = $(".gone", cardAt(i)), html = goneHTML(item);
    if (note) note.remove();
    if (html) cardAt(i).append(el(html));
  });
}

function removeItem(index) {
  commitRemoval();
  const { id } = shownItems()[index];
  removal = { id, timer: setTimeout(commitRemoval, UNDO_MS) };
  drawGone(id);
  setCurrent(index, true);
}

function undoRemoval() {
  if (!removal) return;
  const { id, timer } = removal;
  clearTimeout(timer);
  removal = null;
  drawGone(id);
  setCurrent(S.current, true);
}

async function commitRemoval() {
  if (!removal) return;
  const { id, timer } = removal;
  clearTimeout(timer);
  const items = shownItems().filter((item) => item.id === id);
  items.forEach((item) => { item.gone = true; });
  removal = null;
  drawGone(id);
  try {
    await api("DELETE", `/api/media/${id}`);
    refreshCount();
  } catch (err) {
    if (err.status === 404) return; // gone already
    items.forEach((item) => { item.gone = false; });
    drawGone(id);
    if (err.status === 0) message("No connection to the server, so the item is still in the library. Trying again…", { ms: 0 });
    else fail(err);
  }
}

/* ================================================================= player */

/* Why a file does not arrive; empty when it does. The browser does not tell. */
async function whyNot(item) {
  const lost = "The connection to the server was lost.";
  try {
    const { ok, status } = await fetch(item.file, { method: "HEAD", cache: "no-store" });
    if (ok) return "";
    return status >= 502 && status <= 504 ? lost : "The server could not read this file. It may have been moved, or its drive is not connected.";
  } catch { return lost; }
}

function openPlayer(index) {
  const node = el(`
    <div class="player" role="dialog" aria-modal="true" aria-label="Player">
      <div class="player-head">
        <button class="btn quiet square" type="button" data-close aria-label="Close" title="Close (Esc)" data-icon="close"></button>
        <h2></h2>
        <button class="btn quiet square" type="button" data-prev aria-label="Previous item" title="Previous item (P)" data-icon="left"></button>
        <button class="btn quiet square" type="button" data-next aria-label="Next item" title="Next item (N)" data-icon="right"></button>
        <button class="btn quiet square" type="button" data-more aria-label="More" title="More" data-icon="more"></button>
      </div>
      <div class="player-stage"></div>
      <div class="player-foot"></div>
    </div>`);
  const stage = $(".player-stage", node);
  const [prev, next] = [$("[data-prev]", node), $("[data-next]", node)];
  let current = index;

  const beside = (delta) => {
    const items = shownItems();
    let i = current + delta;
    while (items[i] && isGone(items[i])) i += delta;
    return items[i] ? i : -1;
  };

  /* The keyboard goes to the video or song, unless one of the buttons was used with it.
     `from`: where to start, in seconds. */
  function show(i, byKey = false, from = 0) {
    const item = shownItems()[i];
    if (!item) return;
    current = i;
    setCurrent(i);
    layer.restore = $(".open", cardAt(i));
    $("h2", node).textContent = item.title;
    prev.disabled = beside(-1) < 0;
    next.disabled = beside(1) < 0;
    $(".player-foot", node).innerHTML = APPS.map(([, name, url]) => `<a class="btn" href="${esc(url(item))}">Open in ${name}</a>`).join("");
    const cannot = (text, retry) => {
      stage.innerHTML = `<div class="player-error"><p role="alert">${esc(text)}</p>${retry ? '<button class="btn" type="button">Try again</button>' : `<a class="btn" href="${esc(downloadUrl(item))}" download>Download</a>`}</div>`;
      if (retry) $("button", stage).addEventListener("click", retry);
      const button = document.activeElement;
      if (!node.contains(button) || button.disabled) $("[data-close]", node).focus();
    };
    if (!canPlay(item)) { cannot(cannotPlay(item)); return; }
    const media = document.createElement(item.kind);
    stage.innerHTML = "";
    if (item.kind === "video") {
      media.setAttribute("playsinline", "");
      media.poster = thumbUrl(item);
      stage.append(media);
    } else {
      const wrap = el(`<div class="player-audio"><div class="cover"><span class="ph">${icon("audio")}</span><img alt="" src="${thumbUrl(item)}"></div></div>`);
      $("img", wrap).addEventListener("error", (e) => e.target.remove());
      wrap.append(media);
      stage.append(wrap);
    }
    media.controls = true;
    media.preload = "auto";
    // As loud as the last time, and half at first. iPhones only have their own buttons.
    media.volume = storeGet("volume") ?? 0.5;
    media.muted = storeGet("muted") === "true";
    media.addEventListener("volumechange", () => {
      storeSet("volume", media.volume);
      storeSet("muted", media.muted);
    });
    media.src = item.file;
    media.tabIndex = 0;
    const button = document.activeElement;
    if (!byKey || !node.contains(button) || button.disabled) media.focus({ preventScroll: true });
    if (from) media.currentTime = from;
    media.addEventListener("error", async () => {
      const at = media.currentTime || from;
      const problem = await whyNot(item);
      if (!stage.contains(media)) return;
      if (!problem) cannot("This file could not be played. It may be damaged, or hold a format that this browser does not know.");
      else cannot(problem, async () => { await freshItem(i).catch(fail); if (current === i) show(i, false, at); });
    });
    media.play().catch(() => { /* the browser wants a tap first; the controls are there */ });
  }

  const close = openLayer(node, { onClose: () => { stage.innerHTML = ""; } });
  const layer = topLayer();
  layer.go = (delta, byKey) => show(beside(delta), byKey);
  for (const type of ["keydown", "keyup"]) {
    node.addEventListener(type, (e) => onPlayerKey(e, $("video, audio", stage)), true);
  }
  $("[data-close]", node).addEventListener("click", close);
  prev.addEventListener("click", (e) => layer.go(-1, !e.detail));
  next.addEventListener("click", (e) => layer.go(1, !e.detail));
  $("[data-more]", node).addEventListener("click", () => { close(); openCardMenu(current); });
  show(index);
}

/* =============================================================== settings */

let settingsPage = null; // the body of the settings while they are open

async function startScan() {
  try {
    await commitRemoval();
    S.server.scan = await api("POST", "/api/scan");
    S.server.asked = true; // by the user: say when it is done
    render();
    updateLibraryStats();
    schedulePoll();
  } catch (err) { fail(err, startScan); }
}

async function foldersChanged() {
  await poll();
  if (S.view === "grid") render(); else if (F && !F.placed.length) retryFeed();
  if (settingsPage) drawSettings();
}

/* A question in place of its button; nothing opens on top. */
function askFirst(button, question, okText, run) {
  button.addEventListener("click", () => {
    const ask = el(`<div class="ask" role="group" aria-label="${esc(question)}"><span>${esc(question)}</span>
      <button class="btn" type="button" data-no>Cancel</button><button class="btn danger" type="button">${esc(okText)}</button></div>`);
    const [no, yes] = $$("button", ask);
    const back = () => { ask.replaceWith(button); button.focus(); };
    no.addEventListener("click", back);
    yes.addEventListener("click", async (e) => {
      if (e.detail > 1) return; // it appears under the pointer: a double click is no answer
      yes.disabled = true;
      try { await run(); } catch (err) { fail(err); }
      if (ask.isConnected) back();
    });
    button.replaceWith(ask);
    no.focus();
  });
  return button;
}

/* A label with its control. The label is the whole row, so a tap anywhere hits it. */
function row(label, hint, ...controls) {
  const tag = controls.length > 1 || controls[0].matches("button, div") ? "div" : "label";
  const node = el(`<${tag} class="row"><span>${esc(label)}${hint ? `<small>${esc(hint)}</small>` : ""}</span></${tag}>`);
  node.append(...controls);
  return node;
}

function checkRow(label, hint, key) {
  const box = el(`<input type="checkbox" ${S.settings[key] ? "checked" : ""}>`);
  box.addEventListener("change", () => saveSettings({ [key]: box.checked }));
  return row(label, hint, box);
}

/* A drop-down list. Here and in choices, what is stored but not offered counts as the first one. */
function selectRow(label, key, options) {
  const node = el(`<select class="field" aria-label="${esc(label)}">${options.map(([, text]) => `<option>${esc(text)}</option>`).join("")}</select>`);
  node.selectedIndex = Math.max(0, options.findIndex(([v]) => v === S.settings[key]));
  node.addEventListener("change", () => saveSettings({ [key]: options[node.selectedIndex][0] }));
  return row(label, "", node);
}

/* A few choices side by side. */
function choices(label, key, options, after) {
  const now = Math.max(0, options.findIndex(([v]) => v === S.settings[key]));
  const node = el(`<div class="choices" role="radiogroup" aria-label="${esc(label)}">${options.map(([, text], i) => `<label><input type="radio" name="${key}" value="${i}" ${i === now ? "checked" : ""}><span>${esc(text)}</span></label>`).join("")}</div>`);
  node.addEventListener("change", (e) => {
    const saved = saveSettings({ [key]: options[e.target.value][0] });
    if (after) after(saved);
  });
  return node;
}
const choiceRow = (label, hint, key, options, after) => row(label, hint, choices(label, key, options, after));

/* What "avoid repeats" does: a row of small cards, the last rolled at the left. The brighter
   a card, the better its chance. Same rule as karma.rs in librand-core. */
function drawChances() {
  const strip = settingsPage && $(".chances", settingsPage);
  if (!strip) return;
  const st = S.settings, count = 40, total = Math.max(1, S.server.total), byTime = st.karma_mode === "time";
  const last = st.pool_window_unit === "count" ? Math.min(st.pool_window_value, total) : total * Math.min(100, st.pool_window_value) / 100;
  const chance = (place) => {
    if (byTime) return .002 + .998 / (1 + Math.exp(-4 * (2 * place - 1)));
    const rank = place * total;
    if (rank >= last) return 1;
    const t = Math.min(1, rank / Math.max(1, last - 1));
    return .001 + .999 * t * t * (3 - 2 * t);
  };
  const cards = Array.from({ length: count }, (_, i) => `<i style="opacity:${(.1 + .75 * chance(i / count)).toFixed(3)}"></i>`).join("");
  const half = byTime ? `<span>Half after ${plural(st.half_life_hours, "hour")}</span>` : "";
  strip.innerHTML = `<div aria-hidden="true">${cards}</div><p class="note"><span>Just rolled: hardly any chance</span>${half}<span>Full chance</span></p>`;
}

function number(label, key, min, step) {
  const node = el(`<input class="field" type="number" min="${min}" step="${step}" value="${esc(S.settings[key])}" inputmode="decimal" aria-label="${esc(label)}">`);
  node.addEventListener("change", () => {
    const value = Number(node.value);
    const ok = value >= min && (step !== 1 || Number.isInteger(value));
    node.setAttribute("aria-invalid", String(!ok));
    const name = $("span", node.closest(".row"));
    $("small", name)?.remove();
    if (ok) { saveSettings({ [key]: value }); drawChances(); }
    else name.append(el(`<small class="error" role="alert">Enter ${step === 1 ? "a whole number, 1" : `a number, ${min.toLocaleString()}`} or more.</small>`));
  });
  return node;
}

/* Only these change by themselves, so focus and scroll stay put. */
function updateLibraryStats() {
  if (!settingsPage) return;
  const { folders, kinds, scan } = S.server;
  $("[data-stats]", settingsPage).textContent = scan.running ? scan.message || "Reading your folders…"
    : `${plural(kinds.video || 0, "video")}, ${plural(kinds.audio || 0, "audio file")}`;
  $("[data-scan]", settingsPage).disabled = !folders.length || scan.running;
}

function openSettings() {
  const s = sheet({ title: "Settings", kind: "page" });
  settingsPage = s.body;
  s.body.classList.add("settings");
  jumped = false;
  s.body.addEventListener("scroll", followSections, { passive: true });
  for (const type of ["wheel", "touchmove", "keydown", "pointerdown"]) s.body.addEventListener(type, () => { jumped = false; }, { passive: true });
  s.onClose = () => { settingsPage = null; };
  drawSettings();
}

/* Draws all of them anew. The keyboard and the scroll stay where they are. */
function drawSettings() {
  const srv = S.server, st = S.settings;
  const at = document.activeElement, held = settingsPage.contains(at) && at.name;
  const scrolled = settingsPage.scrollTop;
  const section = (title, ...rows) => {
    const node = el(`<section><header><h3 tabindex="-1">${title}</h3></header><div class="panel"></div></section>`);
    $(".panel", node).append(...rows.filter(Boolean));
    return node;
  };
  const button = (text, look = "") => el(`<button class="btn ${look}" type="button">${text}</button>`);

  const folders = srv.folders.map((f) => {
    const name = f.path || "The whole media folder", parts = f.path.split("/");
    const nested = parts.length > 1 ? f.path : "";
    const node = row(parts.at(-1) || name, f.exists ? nested : "This folder is missing", askFirst(button("Remove", "quiet"), `Remove ${f.path || "it"} from the library?`, "Remove", async () => {
      await api("POST", "/api/folders/remove", { path: f.path });
      await foldersChanged();
    }));
    $("button", node).setAttribute("aria-label", `Remove ${name}`);
    if (!f.exists) $("small", node).className = "warn";
    node.prepend(el(icon("folder")));
    return node;
  });
  const add = button("Add folder");
  add.classList.toggle("primary", !folders.length);
  add.addEventListener("click", () => openFolders());
  const scan = button("Rescan now");
  scan.dataset.scan = "";
  scan.addEventListener("click", startScan);
  if (!folders.length) folders.push(el('<p class="row note">No folders yet. Add one with videos or music.</p>'));

  const byTime = st.karma_mode === "time";
  const redrawCards = () => { if (S.view === "grid" && S.roll) renderRoll(); };
  const thumbs = row("Stored thumbnails", "…", askFirst(button("Delete"), "Delete all thumbnails?", "Delete", async () => {
    await api("POST", "/api/thumbs/clear");
    drawSettings();
    redrawCards();
  }));
  const prepare = checkRow("Make all thumbnails in advance", "Needs disk space, and hours for a large library", "thumb_prepare");
  api("GET", "/api/thumbs/stats").then((cache) => {
    $("small", thumbs).textContent = `${plural(cache.count, "file")}, ${fmtSize(cache.bytes)}`;
    const note = { working: "Working on it…", done: "All are made", "disk full": "Paused: the disk is almost full", error: "Stopped after an error. The server's log has the details." }[cache.prepare];
    if (note && S.settings.thumb_prepare) $("small", prepare).textContent = note;
  }).catch(fail);

  const logout = srv.auth && button("Log out");
  if (logout) logout.addEventListener("click", async () => { await api("POST", "/api/logout").catch(() => {}); location.assign(location.pathname); });

  const sections = [
    section("Library",
      ...folders,
      checkRow("Rescan when lib-rand starts", "", "rescan_on_start"),
      selectRow("Rescan automatically", "rescan_interval_sec", srv.rescan_intervals.map(([text, v]) => [v, text]))),
    section("Avoid repeats",
      el('<div class="chances"></div>'),
      choiceRow("Make items less likely", "", "karma_mode", [["pool", "The last ones rolled"], ["time", "For some time"]], drawSettings),
      byTime ? row("Hours until half the chance is back", "", number("Hours until half the chance is back", "half_life_hours", 0.05, "any"))
        : row("How many of the last ones", "", number("How many of the last ones", "pool_window_value", 1, 1),
          choices("Unit", "pool_window_unit", [["percent", "% of the library"], ["count", "items"]], drawChances)),
      row("Give every item the same chance again", "", askFirst(button("Reset"), "Forget what was rolled?", "Reset", async () => {
        await api("POST", "/api/karma/reset");
        message("Every item has the same chance again.");
      }))),
    section("Playing",
      selectRow(isTouch ? "Tapping a card" : "Clicking a card", "tap_action", [["browser", "Plays it"], ["menu", "Opens its menu"], ...APPS.map(([key, name]) => [key, `Opens ${name}`])])),
    section("Thumbnails",
      !srv.ffmpeg && el('<p class="row warn">The server has no ffmpeg, so videos have no thumbnails.</p>'),
      choiceRow("Quality", `${st.thumb_width} pixels wide`, "thumb_width", srv.thumb_quality.map(([text, w]) => [w, text]), async (saved) => {
        drawSettings();
        await saved; // before that the server would send the old thumbnails
        redrawCards();
      }),
      prepare, thumbs),
    section("General",
      choiceRow("Theme", "", "theme", [["system", "Same as the device"], ["dark", "Dark"], ["light", "Light"]], applyTheme),
      choiceRow("File type and size", "In the corner of a card", "card_details", isTouch ? [["hover", "Show"], ["never", "Hide"]] : [["hover", "On hover"], ["always", "Always"], ["never", "Never"]], applyDetails),
      choiceRow("Keep the feed", "Your place in it while you are away", "feed_keep_sec", srv.feed_keep.map(([text, seconds]) => [seconds, text])),
      srv.rolls > 0 && row("Past rolls", `${plural(srv.rolls, "roll")} stored`, askFirst(button("Clear"), "Clear all past rolls?", "Clear", async () => {
        await api("DELETE", "/api/history");
        S.roll = null;
        S.server.rolls = 0;
        render();
        drawSettings();
      })),
      logout && row("This device", "Logged in with the password", logout),
      isTouch ? null : el(`<details class="row"><summary>Keyboard shortcuts</summary>${shortcutsHTML()}</details>`)),
  ];
  const actions = el('<div class="stack"></div>');
  actions.append(scan, add);
  $("header", sections[0]).append(el('<span class="note" role="status" data-stats></span>'), actions);
  const list = el(`<nav class="sections" aria-label="Sections">${sections.map((node) => `<button class="btn quiet" type="button">${$("h3", node).textContent}</button>`).join("")}</nav>`);
  $$("button", list).forEach((go, i) => go.addEventListener("click", () => {
    markSection(i);
    jumped = true;
    sections[i].scrollIntoView();
    $("h3", sections[i]).focus({ preventScroll: true });
  }));
  const all = el('<div class="sections-body"></div>');
  all.append(...sections, el(`<p class="note">Version ${esc(srv.version)}</p>`));
  settingsPage.replaceChildren(list, all);
  settingsPage.scrollTop = scrolled;
  if (held) $(`[name="${held}"]:checked`, settingsPage)?.focus({ preventScroll: true });
  followSections();
  drawChances();
  updateLibraryStats();
}

/* The list beside the sections shows which one is at the top. The last ones never get there,
   so a chosen one stays marked until the page is scrolled by hand. */
let jumped = false;
function markSection(at) {
  $$(".sections button", settingsPage).forEach((go, i) => go.toggleAttribute("aria-current", i === at));
}
function followSections() {
  if (!settingsPage || jumped) return;
  const { top } = settingsPage.getBoundingClientRect(), sections = $$("section", settingsPage);
  const end = settingsPage.scrollTop > 0 && settingsPage.scrollTop + settingsPage.clientHeight >= settingsPage.scrollHeight - 1;
  markSection(end ? sections.length - 1 : Math.max(0, sections.findLastIndex((node) => node.getBoundingClientRect().top <= top + 40)));
}

function applyDetails() { D.main.dataset.details = S.settings.card_details || "hover"; }

function shortcutsHTML() {
  return `<dl class="keys">${[
    ["R", "Roll, or shuffle the feed"], ["/", "Search"], ["Enter", "In the search: roll"], ["P N", "Previous and next roll, or item in the player"],
    ["H", "Past rolls"], ["← ↑ ↓ →", "Move between the cards"], ["Enter", "Play the card"], ["Shift+F10", "Menu of the card"],
    ["Space", "In the player: play or pause"], ["← →", "In the player: 5 seconds back or on"],
    ["Ctrl+C", "Copy the path of the card"], ["Esc", "Close, or clear the search"], ["?", "Keyboard shortcuts"],
    ["|", "In the search: or, as in beach | snow"],
  ].map(([keys, what]) => `<div><dt>${keys.split(" ").map((k) => `<kbd>${k}</kbd>`).join(" ")}</dt><dd>${what}</dd></div>`).join("")}</dl>`;
}

/* --- adding a folder ---------------------------------------------------------------- */

async function openFolders() {
  const s = sheet({ title: "Add folder", kind: "page" });
  async function go(path) {
    let r;
    try { r = await api("GET", `/api/browse?path=${encodeURIComponent(path)}`); } catch (err) { fail(err, () => go(path)); return; }
    const open = (name, to, tag = "") => {
      const b = el(`<li><button class="item" type="button"><span class="what">${esc(name)}</span>${tag}${icon("right")}</button></li>`);
      $("button", b).addEventListener("click", () => go(to));
      return b;
    };
    const add = el(`<button class="btn primary" type="button" ${r.in_library ? "disabled" : ""}>Add this folder</button>`);
    add.addEventListener("click", async () => {
      add.disabled = true;
      try {
        await api("POST", "/api/folders", { path: r.path });
        s.close();
        await foldersChanged();
      } catch (err) { add.disabled = false; fail(err); }
    });
    const head = el(`<div class="stack"><strong>${esc(r.path || "Media folder")}</strong></div>`);
    head.append(add);
    if (r.in_library) head.append(el('<span class="note">Already in your library</span>'));
    const list = el('<ul class="dirs"></ul>');
    if (r.parent !== null) {
      const up = open("Up", r.parent);
      $("svg", up).outerHTML = "";
      list.append(up);
    }
    list.append(...r.dirs.map((d) => open(d.name, d.path, d.in_library ? '<span class="note">In your library</span>' : "")));
    s.body.replaceChildren(head, r.dirs.length ? "" : el('<p class="note">No folders inside.</p>'), list);
    (add.disabled ? focusables(s.body)[0] || $("[data-close]", s.node) : add).focus();
  }
  await go("");
}

/* =================================================================== feed */
/* Endless shuffle of the matching items, in masonry columns. Cards are the grid's cards,
   only their height follows the thumbnail's own ratio (nothing is cropped). The shuffle
   and position are remembered for each search until a shuffle, or for as long as "Keep the
   feed" says. The server side is read-only: no history, no karma. */

const FEED_PAGE = 24;
const FEED_KEEP = 120;          // cards remembered of a feed
const FEED_SEARCHES = 5;        // searches whose feeds are remembered; those without one always are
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

/* Empties the grid or the feed and stops its downloads: the next roll needs the connections. */
function clearCards(root) {
  $$(".card", root).forEach(releaseThumb);
  root.innerHTML = "";
}

/* --- lifecycle ----------------------------------------------------------------------- */

/* Shows the remembered feed for the filters, or a new one. fresh: a shuffle, so always new.
   boot: the page just loaded, and the feed that was used last brings its search back. */
function startFeed({ fresh = false, boot = false } = {}) {
  stopFeed();
  if (fresh) storeFeeds(otherFeeds(feedFiltersKey()));
  const { query } = S.filters;
  const restore = savedFeeds().find(({ filters }) => feedFiltersKey(boot ? { ...filters, query } : filters) === feedFiltersKey());
  if (boot && restore) setFilters({ query: restore.filters.query });
  F = {
    filters: { ...S.filters },
    key: feedFiltersKey(),
    seed: restore ? restore.seed : newSeed(),
    fetchCycle: restore ? restore.cycle : 0,
    fetchAfter: restore ? restore.after : null,
    restore,               // its cards still have to be placed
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
  clearCards(D.grid);
  D.grid.hidden = true;
  D.empty.hidden = true;
  D.feed.hidden = false;
  D.feedFoot.hidden = true;
  S.current = 0;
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
  maybeLoadMore();
}

function stopFeed() {
  if (!F) return;
  saveFeed();
  if (F.io) F.io.disconnect();
  if (F.ro) F.ro.disconnect();
  clearTimeout(F.waitTimer);
  thumbJobs.clear();
  clearCards(D.feed);
  D.feedFoot.hidden = true;
  marked = null;
  F = null;
}

/* What waits for the server or a picture compares `feed` with F: another one may be shown by then. */
async function restoreFeed() {
  const feed = F, saved = F.restore;
  F.loading = true;
  try {
    const r = await api("POST", "/api/items", { ids: saved.recent.map((x) => x.id) });
    if (F !== feed) return;
    F.loading = false;
    F.restore = null;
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
    maybeLoadMore();
  } catch {
    feedFailed(feed);
  }
}

/* Waits for "Try again": no hammering a server that is down. */
function feedFailed(feed) {
  if (F !== feed) return;
  F.loading = false;
  F.failed = true;
  showFeedFoot("error");
}

function retryFeed() {
  if (!F) return;
  F.failed = false;
  showFeedFoot("");
  maybeLoadMore();
}

const feedFiltersChanged = debounce(() => {
  if (S.view === "feed" && F && F.key !== feedFiltersKey()) startFeed();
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
  closeGap();
  if (F.pending.length && F.waiting && feedRunway() < window.innerHeight * FEED_RUNWAY) placeReady();
  if (F.loading || F.failed || F.pending.length >= FEED_PENDING) return;
  if (F.restore) { restoreFeed(); return; }
  if (F.placed.length && feedRunway() > window.innerHeight * (FEED_AHEAD - 1)) return;
  loadFeedPage();
}

async function loadFeedPage() {
  const feed = F;
  F.loading = true;
  if (!F.placed.length) showFeedFoot("loading");
  try {
    const body = { ...F.filters, seed: F.seed, cycle: F.fetchCycle, after: F.fetchAfter, limit: FEED_PAGE };
    const r = await api("POST", "/api/feed", body);
    if (F !== feed) return;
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
  } catch {
    feedFailed(feed);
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
    const feed = F;
    const img = new Image();
    const job = {
      fresh: true,
      seq: ++thumbSeq,
      priority: () => 1e12 + job.seq,
      start() {
        const end = (ratio) => {
          img.onload = img.onerror = null;
          job.finish();
          if (F !== feed) return;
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
  if (window.innerWidth < 760 && window.innerHeight >= window.innerWidth) return 1;
  return Math.max(1, Math.min(6, Math.floor((w + 6) / 306)));
}

function buildColumns() {
  const n = feedColumnCount();
  D.feed.innerHTML = "";
  F.cols = [];
  for (let i = 0; i < n; i++) {
    const col = document.createElement("div");
    col.className = "feed-col";
    col.role = "none";
    D.feed.appendChild(col);
    F.cols.push(col);
  }
  F.h = F.cols.map(() => 0);
  F.gapAbove = 0;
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
  if (noThumb) $("img", node).remove(); // the card's placeholder shows
  item.ar = ratio;
  F.placed.push(item);
  F.els.push(node);
  F.recent.push(item.id);
  if (F.recent.length > 60) F.recent.shift();
  addToShortest(node, ratio);
  F.io.observe(node);
  if (index === S.current) setCurrent(index);
  saveFeedSoon();
}

/* Images near the view load through the thumbnail queue, nearest first; further away
   they are released again (iOS memory). */
function onCardsSeen(entries) {
  for (const e of entries) {
    const node = e.target;
    if (e.isIntersecting) showThumb(node, F.placed[Number(node.dataset.index)]);
    else releaseThumb(node);
  }
}

function showThumb(node, item) {
  wantLength(item);
  const img = $("img", node);
  if (!item || !img || node._job || img.getAttribute("src")) return;
  const job = {
    fresh: S.view === "feed" && !item.known,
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

function releaseThumb(node) {
  const job = node._job, img = $("img", node);
  if (!img) return;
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
    while (node && !isCard(node)) node = node.nextElementSibling; // skip the spacer
    if (!node) continue;
    if (!best || Number(node.dataset.index) < Number(best.dataset.index)) best = node;
  }
  return best ? { node: best, delta: best.getBoundingClientRect().top } : null;
}

function showFeedFoot(kind) {
  const foot = D.feedFoot;
  const text = {
    loading: "Loading…",
    error: "The cards did not load.",
  }[kind];
  foot.hidden = !text;
  if (!text) return;
  foot.innerHTML = `<span>${esc(text)}</span>${kind === "error" ? '<button class="btn" type="button" data-act="feed-retry">Try again</button>' : ""}`;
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
    releaseThumb(node);
    node.remove();
  }
  F.cols.forEach((col, i) => {
    let spacer = col.firstElementChild;
    if (!spacer || !spacer.classList.contains("feed-spacer")) {
      spacer = document.createElement("div");
      spacer.className = "feed-spacer";
      spacer.setAttribute("aria-hidden", "true");
      col.prepend(spacer);
    }
    spacer.style.height = `${Math.max(0, heights[i])}px`;
  });
  F.gapAbove = Math.max(0, Math.min(...heights));
  syncColumnHeights();
  F.els.forEach((node, j) => { node.dataset.index = j; });
  marked = null;
  setCurrent(S.current - FEED_TRIM);
}

/* Scrolled back up to where cards were let go: the oldest card left becomes the top. */
function closeGap() {
  const gap = F.gapAbove, y = window.scrollY;
  if (!gap || y >= gap) return; // y is negative while an iPhone bounces at the top
  F.gapAbove = 0;
  for (const spacer of $$(".feed-spacer", D.feed)) spacer.style.height = `${Math.max(0, parseFloat(spacer.style.height) - gap)}px`;
  F.h = F.h.map((h) => h - gap);
  window.scrollTo({ top: Math.max(0, y - gap) });
}

const isCard = (node) => node && node.classList.contains("card");

function feedEmpty() {
  D.feedFoot.hidden = true;
  showEmpty(libraryGap() || "no_match");
}

/* --- memory --------------------------------------------------------------------------- */
/* One feed for each search and filters, the one used last at the front, so that a search does
   not cost the place in another feed. Same rules as saved_feeds.rs of the desktop app. */

function feedOver(lastActive) {
  const keep = S.settings.feed_keep_sec;
  return keep > 0 && Date.now() - lastActive > keep * 1000;
}

function savedFeeds() {
  try {
    const saved = JSON.parse(storeGet(FEED_STORE) || "{}");
    const feeds = saved.v === 1 ? [saved] : saved.v === 2 ? saved.feeds : []; // 1: a single feed
    return feeds.filter((feed) => feed.filters && feed.recent && !feedOver(feed.savedAt));
  } catch { return []; }
}

function storeFeeds(feeds) {
  let searches = 0;
  const kept = feeds.filter(({ filters }) => !filters.query || ++searches <= FEED_SEARCHES);
  storeSet(FEED_STORE, JSON.stringify({ v: 2, feeds: kept }));
}

const otherFeeds = (key) => savedFeeds().filter((feed) => feedFiltersKey(feed.filters) !== key);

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
  const feed = {
    seed: F.seed, cycle: last.cycle, after: last.key,
    filters: { ...F.filters },
    savedAt: F.lastActive,
    recent: kept.map((it) => ({ id: it.id, ar: Number(it.ar.toFixed(4)), k: it.key, c: it.cycle })),
    anchorPos: anchor ? at - start : -1, anchorDelta: anchor ? anchor.delta : 0,
  };
  storeFeeds([feed, ...otherFeeds(F.key)]);
}
const saveFeedSoon = debounce(saveFeed, 1000);

/* Any scroll, tap, key or playing video counts as activity. */
function feedTouched() {
  if (!F) return;
  F.lastActive = Date.now();
  saveFeedSoon();
}

/* Back after a break (tab or home-screen app kept alive). */
function feedResume() {
  if (F && feedOver(F.lastActive)) startFeed({ fresh: true });
}

/* --- items and keyboard ------------------------------------------------------------ */

/* Arrow keys in masonry: up/down within a column, left/right to the nearest card beside. */
function feedNeighbour(key) {
  const cur = F.els[S.current];
  if (!cur) return 0;
  if (key === "ArrowUp" || key === "ArrowDown") {
    const step = (n) => (key === "ArrowUp" ? n.previousElementSibling : n.nextElementSibling);
    let sib = step(cur);
    while (sib && !isCard(sib)) sib = step(sib);
    return sib ? Number(sib.dataset.index) : S.current;
  }
  const c = F.cols.indexOf(cur.parentElement) + (key === "ArrowLeft" ? -1 : 1);
  const col = F.cols[c];
  const cards = col ? [...col.children].filter(isCard) : [];
  if (!cards.length) return S.current;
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
  const feed = F;
  const r = await api("POST", "/api/items", { ids: [item.id] });
  if (F !== feed || !r.items.length) return null;
  Object.assign(item, r.items[0], { loadedAt: Date.now() });
  return item;
}

/* ================================================================ keyboard */

function onKey(e) {
  const t = e.target, top = topLayer();
  const typing = t.matches("textarea, select, input:not([type=checkbox])");
  if (top) { onLayerKey(e, top, typing); return; }
  if (e.key === "Escape" && t === D.search) { if (D.search.value) setFilters({ query: "" }); else D.search.blur(); return; }
  if (t === D.search) {
    if (e.key === "Enter" && !e.isComposing) { if (S.view === "grid") doRoll(); if (isPhone()) D.search.blur(); }
    if (e.key === "ArrowDown" && shownItems().length) { e.preventDefault(); setCurrent(S.current, true); }
    return;
  }
  if (typing || !S.server || !D.login.hidden) return;
  const onCard = t.closest(".card");
  if (e.ctrlKey || e.metaKey || e.altKey) {
    if (e.key.toLowerCase() === "c" && !e.altKey && onCard && !String(window.getSelection())) {
      e.preventDefault();
      copyText(itemPath(shownItems()[S.current]), "Path");
    }
    return;
  }
  const run = {
    r: doRoll, p: () => changeRoll(-1), n: () => changeRoll(1), h: openPast, "?": showShortcuts,
    "/": () => { D.search.focus(); D.search.select(); },
  }[e.key.toLowerCase()];
  if (run) { e.preventDefault(); if (!e.repeat) run(); return; }
  if (!shownItems().length) return;
  const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -S.cols, ArrowDown: S.cols, Home: -Infinity, End: Infinity }[e.key];
  if (by === undefined) return;
  e.preventDefault();
  if (!onCard) setCurrent(S.current, true);
  else if (S.view === "feed" && isFinite(by)) setCurrent(feedNeighbour(e.key), true);
  else setCurrent(S.current + by, true);
}

function onLayerKey(e, top, typing) {
  if (e.key === "Tab") { trapTab(e, top.node); return; }
  if (e.key === "Escape") {
    e.preventDefault();
    const no = $(".ask [data-no]", top.node); // a question goes first
    if (no) no.click(); else closeLayer(top);
    return;
  }
  if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
  const by = { n: 1, p: -1 }[e.key.toLowerCase()];
  if (top.go && by) { top.go(by); return; }
  const items = $$("button.item, a.item", top.node), at = items.indexOf(e.target);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: items.length - 1 }[e.key];
  if (at < 0 || !items[to]) return;
  e.preventDefault();
  items[to].focus();
}

/* Browsers have keys of their own for a focused video, on the press or the release, so
   these must not get there. Space on a button of the player presses that button. */
function onPlayerKey(e, media) {
  if (!media || e.ctrlKey || e.metaKey || e.altKey) return;
  const by = { ArrowLeft: -5, ArrowRight: 5 }[e.key];
  if (!by && (e.key !== " " || e.target.closest("button, a"))) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.type === "keyup") return;
  if (by) {
    if (media.duration) media.currentTime = Math.max(0, Math.min(media.currentTime + by, media.duration));
  } else if (!e.repeat) {
    if (media.paused) media.play().catch(() => {}); else media.pause();
  }
}

function showShortcuts() { sheet({ title: "Keyboard shortcuts", body: shortcutsHTML() }); }

/* =================================================================== login */

function showLogin() {
  while (layers.length) closeLayer(topLayer());
  D.app.hidden = true;
  D.login.hidden = false;
  clearTimeout(pollTimer);
  D.password.focus();
}

async function submitLogin(e) {
  e.preventDefault();
  const error = $("#login-error"), button = $("button", D.login);
  error.textContent = "";
  button.disabled = true;
  try {
    await api("POST", "/api/login", { password: D.password.value });
    D.password.value = "";
    D.login.hidden = true;
    await boot();
  } catch (err) {
    error.textContent = err.status === 401 ? "Wrong password." : err.message;
    D.password.select();
  } finally {
    button.disabled = false;
  }
}

/* =================================================================== boot */

const ACTIONS = {
  skip: () => { if (shownItems().length) setCurrent(S.current, true); else $("button", D.empty).focus(); },
  "clear-search": () => { setFilters({ query: "" }); D.search.focus(); },
  case: () => setFilters({ ignore_case: !S.filters.ignore_case }),
  "prev-roll": () => changeRoll(-1),
  "next-roll": () => changeRoll(1),
  roll: doRoll,
  past: openPast,
  filters: openFilters,
  settings: openSettings,
  undo: undoRemoval,
  "feed-retry": retryFeed,
};

function bindDom() {
  hydrateIcons(document.body);
  document.addEventListener("click", (e) => {
    const b = e.target.closest("[data-act]");
    if (b) ACTIONS[b.dataset.act]();
  });
  document.addEventListener("keydown", onKey);

  D.search.addEventListener("input", () => setFilters({ query: D.search.value }));
  // Phones: the dock would ride on top of the keyboard while typing. It keeps its space, so the
  // cards fit when it is back.
  D.search.addEventListener("focus", () => document.body.classList.add("searching"));
  D.search.addEventListener("blur", () => document.body.classList.remove("searching"));
  for (const kind of ["video", "audio"]) D[kind].addEventListener("change", () => setKind(kind, D[kind].checked));
  D.cards.addEventListener("change", () => chooseCards(D.cards.value));
  D.login.addEventListener("submit", submitLogin);

  const indexOf = (e) => { const card = e.target.closest(".card"); return card ? Number(card.dataset.index) : -1; };
  let pressed = 0, pressTimer = 0, pressStart = null; // a long press opens the menu, too
  const afterPress = () => Date.now() - pressed < 800;
  D.main.addEventListener("focusin", (e) => { const i = indexOf(e); if (i >= 0 && i !== S.current) setCurrent(i); });
  D.main.addEventListener("click", (e) => {
    const i = indexOf(e);
    if (i < 0 || afterPress()) return;
    const more = e.target.closest(".more");
    if (more) { const r = more.getBoundingClientRect(); openCardMenu(i, { x: r.left, y: r.bottom + 4, above: r.top - 4 }); }
    else if (e.target.closest(".open")) activate(i);
  });
  D.main.addEventListener("contextmenu", (e) => {
    const i = indexOf(e);
    if (i < 0) return;
    e.preventDefault();
    if (!afterPress()) openCardMenu(i, e.pointerType === "mouse" ? { x: e.clientX, y: e.clientY } : undefined);
  });
  D.main.addEventListener("touchstart", (e) => {
    const i = indexOf(e);
    if (i < 0 || e.touches.length !== 1 || e.target.closest(".more, .gone")) return;
    pressStart = e.touches[0];
    pressTimer = setTimeout(() => {
      pressed = Date.now();
      if (navigator.vibrate) navigator.vibrate(10);
      openCardMenu(i);
    }, 500);
  }, { passive: true });
  const cancelPress = () => clearTimeout(pressTimer);
  D.main.addEventListener("touchmove", (e) => {
    const p = e.touches[0];
    if (pressStart && Math.hypot(p.clientX - pressStart.clientX, p.clientY - pressStart.clientY) > 8) cancelPress();
  }, { passive: true });
  D.main.addEventListener("touchend", (e) => { cancelPress(); if (afterPress()) e.preventDefault(); });
  D.main.addEventListener("touchcancel", cancelPress);

  let lastWidth = window.innerWidth;
  window.addEventListener("resize", debounce(() => {
    syncBottomHeight();
    // Safari resizes the window height while its toolbar slides during a scroll: the feed
    // ignores that (re-anchoring would stop the flick); width changes re-deal the columns.
    const widthChanged = window.innerWidth !== lastWidth;
    lastWidth = window.innerWidth;
    // A phone's keyboard takes height, too: the cards keep their size while typing.
    const typing = isTouch && document.activeElement === D.search;
    if (S.view === "feed") { if (widthChanged) relayoutFeed(); } else if (widthChanged || !typing) fitGrid();
  }, 80));
  phoneQuery.addEventListener("change", () => { while (layers.length && layers.some((l) => l.node.contains(D.filters))) closeLayer(topLayer()); });
  window.addEventListener("scroll", () => {
    if (!F) return;
    F.scrolledAt = performance.now();
    feedTouched();
    maybeLoadMore();
    noteFeedAnchor();
  }, { passive: true });
  // Activity keeps the feed alive; media events don't bubble, so listen while capturing.
  for (const type of ["pointerdown", "keydown", "timeupdate"]) document.addEventListener(type, feedTouched, { capture: true, passive: true });
  window.addEventListener("pagehide", () => { saveFeed(); commitRemoval(); });
  window.addEventListener("pageshow", (e) => { if (e.persisted) feedResume(); });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") { saveFeed(); commitRemoval(); return; }
    feedResume();
    poll();
  });
  window.addEventListener("online", poll);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", applyTheme);
}

async function boot() {
  try {
    const auth = await api("GET", "/api/auth");
    if (auth.required && !auth.ok) { showLogin(); return; }
    S.server = await api("GET", "/api/state");
    failures = 0;
  } catch {
    D.app.hidden = false;
    D.app.classList.add("bare"); // no controls that could not do anything
    showEmpty("offline");
    failures += 1;
    schedulePoll();
    return;
  }
  S.settings = { ...S.server.settings, ...unsaved };
  applyTheme();
  applyDetails();
  fillCardChoice();
  D.app.classList.remove("bare");
  D.app.hidden = false;
  step = (history.state && history.state.layer) || 0;
  const q = new URLSearchParams(location.search);
  if (q.size) {
    await readAddress();
  } else {
    const st = S.settings;
    setFilters({ ignore_case: st.ignore_case !== false, video: st.filter_video !== false || st.filter_audio === false, audio: st.filter_audio !== false });
    await showView(storeGet("view") === "feed" ? "feed" : "grid", { boot: true });
  }
  if (q.has("settings")) openSettings();
  schedulePoll();
}

if ("scrollRestoration" in history) history.scrollRestoration = "manual";
bindDom();
boot();
