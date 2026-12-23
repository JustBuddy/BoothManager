// BoothManager web UI. Vanilla ES module, no build step.
// All API data is untrusted: only DOM nodes / textContent are used, never innerHTML.

const URLQ = new URLSearchParams(location.search);
const IS_MOCK = URLQ.get('mock') === '1';
if (IS_MOCK) {
  try { await import('./mock.js'); } catch (e) { console.error('mock.js failed to load', e); }
}

/* ============================================================ utils */
const $ = (s, r = document) => r.querySelector(s);
const NS = 'http://www.w3.org/2000/svg';

function add(el, kids) {
  for (const c of kids.flat(Infinity)) {
    if (c == null || c === false) continue;
    el.append(c.nodeType ? c : String(c));
  }
}
/** replaceChildren that skips null/false children (plain replaceChildren renders them as "null"). */
function fill(el, ...kids) {
  el.replaceChildren();
  add(el, kids);
  return el;
}
function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  let value;
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v == null || v === false) continue;
      if (k === 'class') el.className = v;
      else if (k === 'text') el.textContent = v;
      else if (k === 'value') value = v;
      else if (k === 'checked' || k === 'disabled' || k === 'selected') el[k] = !!v;
      else if (k === 'dataset') Object.assign(el.dataset, v);
      else if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
      else if (v === true) el.setAttribute(k, '');
      else el.setAttribute(k, v);
    }
  }
  add(el, kids);
  if (value !== undefined) el.value = value;
  return el;
}

const ICONS = {
  search: 'M11 4a7 7 0 1 0 0 14a7 7 0 0 0 0-14z M20 20l-4-4',
  history: 'M3 12a9 9 0 1 0 2.6-6.4L3 8 M3 3v5h5 M12 7v5l3 2',
  sync: 'M21 12a9 9 0 0 1-15.5 6.2L3 16 M3 12a9 9 0 0 1 15.5-6.2L21 8 M21 3v5h-5 M3 21v-5h5',
  download: 'M12 3v12 M7 10l5 5 5-5 M5 21h14',
  settings: 'M4 7h9 M17 7h3 M4 17h3 M11 17h9 M15 4v6 M9 14v6',
  star: 'M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2L12 17.2l-5.6 3 1.1-6.2L3 9.6l6.2-.9z',
  heart: 'M12 20.4l-1.4-1.3C5.4 14.4 2 11.3 2 7.6 2 4.6 4.4 2.4 7.3 2.4c1.7 0 3.4.8 4.7 2.2 1.3-1.4 3-2.2 4.7-2.2 2.9 0 5.3 2.2 5.3 5.2 0 3.7-3.4 6.8-8.6 11.5z',
  x: 'M6 6l12 12 M18 6L6 18',
  chevL: 'M15 5l-7 7 7 7',
  chevR: 'M9 5l7 7-7 7',
  chevD: 'M6 9l6 6 6-6',
  folder: 'M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  trash: 'M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v6 M14 11v6',
  help: 'M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18z M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1 1-1 1.7 M12 17h.01',
  pause: 'M8 5v14 M16 5v14',
  play: 'M7 4l13 8-13 8z',
  external: 'M14 4h6v6 M20 4l-9 9 M18 14v5H5V6h5',
  check: 'M5 12l5 5 9-10',
  image: 'M4 5h16v14H4z M4 16l5-5 4 4 3-3 4 4 M9 9h.01',
  retry: 'M4 4v6h6 M4.5 15a8 8 0 1 0 2-8L4 10',
  arrow: 'M12 5v14 M6 13l6 6 6-6',
  eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z M12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6z',
  eyeOff: 'M3 3l18 18 M10.6 10.6a2 2 0 0 0 2.8 2.8 M9.9 5.1A10.4 10.4 0 0 1 12 5c6 0 10 7 10 7a17 17 0 0 1-3.3 4.3 M6.6 6.6A17 17 0 0 0 2 12s4 7 10 7a10.4 10.4 0 0 0 5.4-1.6',
  alert: 'M12 3l10 18H2z M12 10v5 M12 18h.01',
  plus: 'M12 5v14 M5 12h14',
  link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1 M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
  unlink: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7 M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7 M4 4l16 16',
  copy: 'M9 9h11v11H9z M5 15H4V4h11v1',
  filter: 'M3 5h18 M6 12h12 M10 19h4',
  shop: 'M4 9l1.5-5h13L20 9 M4 9v11h16V9 M4 9h16 M9 20v-6h6v6',
  tag: 'M3 12V3h9l9 9-9 9z M7.5 7.5h.01',
  open: 'M4 4h16v16H4z M4 9h16',
  edit: 'M4 20h4L19 9l-4-4L4 16z M14 6l4 4',
  minus: 'M5 12h14',
};
function icon(name, cls) {
  const s = document.createElementNS(NS, 'svg');
  s.setAttribute('viewBox', '0 0 24 24');
  s.setAttribute('class', 'ic' + (cls ? ' ' + cls : ''));
  s.setAttribute('aria-hidden', 'true');
  const p = document.createElementNS(NS, 'path');
  p.setAttribute('d', ICONS[name] || '');
  s.append(p);
  return s;
}

const debounce = (fn, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };
function throttleTrailing(fn, ms) {
  let t = null;
  return (...a) => { if (t) return; t = setTimeout(() => { t = null; fn(...a); }, ms); };
}

function fmtBytes(n) {
  if (n == null || isNaN(n)) return '-';
  if (n < 1024) return n + ' B';
  const u = ['KB', 'MB', 'GB', 'TB'];
  let i = -1;
  do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
  return (n >= 100 ? n.toFixed(0) : n >= 10 ? n.toFixed(1) : n.toFixed(2)) + ' ' + u[i];
}
function fmtSpeed(bps) { return bps > 0 ? fmtBytes(bps) + '/s' : ''; }
function fmtEta(sec) {
  if (!isFinite(sec) || sec <= 0) return '';
  sec = Math.round(sec);
  if (sec < 60) return sec + 's';
  if (sec < 3600) return Math.floor(sec / 60) + 'm ' + (sec % 60) + 's';
  return Math.floor(sec / 3600) + 'h ' + Math.floor((sec % 3600) / 60) + 'm';
}
function fmtDate(iso) {
  if (!iso) return null;
  const d = new Date(iso);
  return isNaN(d) ? String(iso) : d.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}
function fmtTime(ts) {
  if (!ts) return '';
  return new Date(ts * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}
const plural = (n, a, b) => `${n.toLocaleString()} ${n === 1 ? a : b}`;
const pct = (a, b) => (b > 0 ? Math.max(0, Math.min(100, Math.round((a / b) * 100))) : 0);

// URL hygiene: only http(s) for links; only same-origin paths / http(s) / data:image for images.
function safeUrl(u) {
  if (!u || typeof u !== 'string') return null;
  try {
    const x = new URL(u, location.href);
    return x.protocol === 'http:' || x.protocol === 'https:' ? x.href : null;
  } catch { return null; }
}
function imgSrc(u) {
  if (!u || typeof u !== 'string') return null;
  if (/^data:image\/(?:png|jpe?g|webp|gif);/i.test(u)) return u;
  if (IS_MOCK && u.startsWith('data:image/svg+xml,')) return u;
  if (u.startsWith('//')) return null;
  return safeUrl(u) ? u : null;
}
function extLink(href, children, cls, extra = null) {
  const u = safeUrl(href);
  if (!u) return h('span', { class: cls, ...(extra || {}) }, children);
  return h('a', { href: u, target: '_blank', rel: 'noopener noreferrer', class: cls, ...(extra || {}) }, children);
}
const validAccent = (c) => (typeof c === 'string' && /^#[0-9a-f]{3,8}$/i.test(c) ? c : null);

/* ---------- English title cleanup (cosmetic) ---------- */
const NOISE = [
  'Original 3D Model', 'Original 3D Avatar', 'Original 3D Costume', 'Original 3D :', 'Original 3D', 'Original Model',
  'Release commemorative sale', 'VRC Assumed Model',
  '✦ On Sale ✦', '✦On sale✦', '✨ Launch Sale ✨', '✨ On sale ✨',
  '🎁 OPEN SALE 🎁', '⭐Sale⭐', '💝~On sale💝', '💙 Coming soon to release 🖤',
];
const NOISE_PATTERNS = [
  ...NOISE.map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')),
  // Bracketed, parenthesized, or symbol-wrapped avatar-count / multi-avatar tags
  '(?:(?:✨|👑|❖|🖤)\\s*)?(?:[【\\[(\'"「『]|✨|👑|❖|🖤)\\s*(?:[^\\s\\w【\\[\\]()]{1,3}\\s*)?(?:(?:compatible\\s+with|supports?)\\s+(?:\\d+\\s*(?:avatars?|models?)?|multiple\\s+avatars?)|multi-?avatar\\s+compatible|\\d+\\s*avatars?(?:\\s*,?\\s*\\+?head)?\\s*(?:compatible|outfit|clothing|set|hair(?:style)?)?|all\\s+avatars?)(?:\\s+(?:outfit|clothing|set|hair(?:style)?))?\\s*!?\\s*(?:[】\\])\'"」』]|✨|👑|❖|🖤)(?:\\s*(?:✨|👑|❖|🖤))?',
  // Inline avatar-count / multi-avatar compatibility phrases
  '(?:[/|]\\s*)?(?:(?:compatible\\s+with|supports?)\\s+(?:\\d+\\s*(?:avatars?|models?)|multiple\\s+avatars?)|multi-?avatar\\s+compatible|\\d+\\s*avatars?\\s+compatible)\\b!?',
  // Bracketed or parenthesized sale, discount, free, sold-out, and limited-time tags
  '(?:(?:✨|👑|❖|🖤)\\s*)?[【\\[(]\\s*(?:[^\\s\\w【\\[\\]()]{0,4}\\s*)?(?:(?:\\w+\\s+){0,3}sale[!！]*|\\d{1,2}\\s*%\\s*off|free(?:\\s*(?:distribution|set|gift|sales?\\s+event|for\\s+\\d+\\s+\\w+(?:\\s+only)?|[,/\\s]\\s*free|/\\s*cc0))?|sold\\s+out|limited\\s+\\d+\\s+\\w+)\\s*(?:[^\\s\\w【\\[\\]()]{0,4}\\s*)?[】\\])](?:\\s*(?:✨|👑|❖|🖤))?',
  // Bracketed or parenthesized VRChat / VRC / MA / PB / Quest / 3D boilerplate tags
  '(?:(?:✨|👑|❖|🖤)\\s*)?[【\\[(]\\s*(?:(?:for\\s+|assumed\\s+for\\s+|designed\\s+for\\s+)?(?:vrchat|vrc)(?:\\s*[/・&]\\s*(?:ma|vrm|quest|pb|physbones?|unity|warudo|resonite))?(?:\\s+(?:assumed|assumption|compatible|designed|outfit|clothing|hair|gimmick|world|model)(?:\\s+model)?)?|(?:ma|modular\\s+avatar|pb|physbones?|pc\\s*[/&・]\\s*quest|quest\\s*[/&・]\\s*face\\s*tracking)\\s*(?:compatible|supported)?|pb|3d\\s+(?:model|outfit|costume|hairstyle|world|environment/world)(?:\\s+(?:for\\s+vrchat|model))?|clothing\\s+model\\s+for\\s+vrchat|vrchat\\s+compatible\\s+world|unity\\s*/\\s*vrchat|avatar\\s+gimmick|default)\\s*[】\\])](?:\\s*(?:✨|👑|❖|🖤))?',
  // Inline "For VRChat" / "For VRC" and "*Updated YYYY/MM/DD*" stamps
  '(?:^|\\s[-/|·]?\\s*)for\\s+(?:vrchat|vrc)(?:\\s*,?\\s*(?:mobile|resonite)\\s+compatible)?\\b',
  '\\*Updated\\s+[\\d/.-]+\\*',
  // Promotional hashtags (requires at least one letter so #1 / #12 stay intact)
  '#(?:[A-Za-z_\\u3040-\\u30ff\\u4e00-\\u9fff][A-Za-z0-9_\\-\\u3040-\\u30ff\\u4e00-\\u9fff]+|\\d+[A-Za-z][A-Za-z0-9_\\-]*)',
];
const NOISE_RE = new RegExp(NOISE_PATTERNS.join('|'), 'giu');
const cleanCache = new Map();
// Machine translation sometimes drops a name the shop put in 「」 or 『』 ("「Folklore」Swimsuit" -> "Swimsuit").
// Latin-script names that went missing are put back in front.
const NAME_BRACKET_RE = /[「『]([^」』]{2,40})[」』]/gu;
const LATIN_NAME_RE = /^[\p{Script=Latin}\d][\p{Script=Latin}\d\s'’.&+!:-]*$/u;
function keepNames(orig, en) {
  if (!orig || !en) return en;
  const low = en.toLowerCase();
  const lost = [];
  for (const m of orig.matchAll(NAME_BRACKET_RE)) {
    const n = m[1].trim();
    if (LATIN_NAME_RE.test(n) && /\p{Script=Latin}{2}/u.test(n) && !low.includes(n.toLowerCase()) && !lost.includes(n)) lost.push(n);
  }
  return lost.length ? `${lost.join(' ')} ${en}` : en;
}
const enTitle = (orig, en) => cleanTitle(keepNames(orig, en));
function cleanTitle(s) {
  if (!s || !prefs?.cleanTitles) return s;
  let c = cleanCache.get(s);
  if (c !== undefined) return c;
  c = s.replace(NOISE_RE, ' ')
    .replace(/\[\s*\]|\(\s*\)|【\s*】|「\s*」|『\s*』|❖\s*❖|👑\s*👑|🖤\s*🖤/gu, ' ')
    .replace(/\[\s*\]|\(\s*\)|【\s*】/g, ' ')
    .replace(/\[\s+/g, '[').replace(/\s+\]/g, ']')
    .replace(/\s+/g, ' ')
    .replace(/^(?:[\s/:|・~❖]|-(?=\s))+|(?:(?<=\s)-|[\s/:|・~❖])+$/gu, '').trim();
  if (c.length < 2) c = s;
  if (cleanCache.size > 5000) cleanCache.clear();
  cleanCache.set(s, c);
  return c;
}

/* ============================================================ state */
const PREF_KEY = 'bm.prefs.v1';
const GRID_GAPS = { compact: '16px', normal: '28px', spacious: '38px' };
const DEFAULT_PREFS = {
  type: 'all', status: 'all', adult: 'show', adultBlur: true, sort: 'library', order: 'desc',
  size: 220, gridGap: 'normal', english: true, cleanTitles: true, tab: 'files', descEn: false,
  labels: [], labelMode: 'any',
  cardTint: true, cardGlow: true, animGifs: true, cardLabels: true, cardStats: true, cardRels: true, reduceMotion: false,
};
function loadPrefs() {
  try {
    const p = JSON.parse(localStorage.getItem(PREF_KEY) || 'null');
    if (p && typeof p === 'object') {
      const merged = { ...DEFAULT_PREFS, ...p };
      // Migrate legacy adult='blur' filter value into the independent adultBlur toggle.
      if (merged.adult === 'blur') { merged.adult = 'show'; merged.adultBlur = true; }
      if (!['show', 'hide', 'only'].includes(merged.adult)) merged.adult = DEFAULT_PREFS.adult;
      if (!(merged.gridGap in GRID_GAPS)) merged.gridGap = DEFAULT_PREFS.gridGap;
      const sz = Number(merged.size);
      merged.size = Number.isFinite(sz) ? Math.max(160, Math.min(400, Math.round(sz / 10) * 10)) : DEFAULT_PREFS.size;
      merged.labels = Array.isArray(merged.labels) ? merged.labels.filter((x) => x === 'none' || Number.isInteger(x)) : [];
      for (const k of ['adultBlur', 'english', 'cleanTitles', 'descEn', 'cardTint', 'cardGlow', 'animGifs', 'cardLabels', 'cardStats', 'cardRels', 'reduceMotion']) {
        merged[k] = !!merged[k];
      }
      return merged;
    }
  } catch { /* ignore */ }
  return { ...DEFAULT_PREFS };
}
const prefs = loadPrefs();
function savePrefs() { try { localStorage.setItem(PREF_KEY, JSON.stringify(prefs)); } catch { /* ignore */ } }

const S = {
  q: URLQ.get('q') || '',
  items: [], indexById: new Map(), total: 0, loaded: false, loadError: null,
  ids: new Set(),
  status: null, settings: null,
  openId: null, detail: null,
  connected: false,
};
function rebuildItemIndex() {
  S.indexById.clear();
  for (let i = 0; i < S.items.length; i++) S.indexById.set(S.items[i].id, i);
}

// The full Booth title in the chosen language.
const fullName = (it) => (prefs.english && it.name_en ? enTitle(it.name, it.name_en) : it.name) || it.id || '';
// The automatic name: avatars by just their name ("Lucifer"), everything else by its title.
const autoName = (it) => (it.is_avatar && (prefs.english ? it.short_name : it.short_name_ja)) || fullName(it);
// What items are called in the UI: the name the user gave it (Rename), else the automatic one.
const itemName = (it) => it.display_name || autoName(it);
const shopName = (it) => (prefs.english && it.shop_name_en ? it.shop_name_en : it.shop_name) || '';

/* ============================================================ api + toasts */
async function api(path, opts = {}) {
  const { method = 'GET', body, signal, quiet } = opts;
  const init = { method, headers: {}, signal };
  if (method !== 'GET') {
    init.headers['X-BM'] = '1';
    if (body !== undefined) { init.headers['Content-Type'] = 'application/json'; init.body = JSON.stringify(body); }
  }
  let res;
  try { res = await fetch(path, init); }
  catch (e) {
    if (e.name !== 'AbortError' && !quiet) toast('error', 'Cannot reach the BoothManager backend.');
    throw e;
  }
  let data = null;
  try { const t = await res.text(); data = t ? JSON.parse(t) : null; } catch { /* non-JSON */ }
  if (!res.ok) {
    const msg = (data && data.error) || `Request failed (HTTP ${res.status})`;
    if (!quiet) toast('error', msg);
    const err = new Error(msg);
    err.status = res.status;
    throw err;
  }
  return data;
}
const post = (path, body, opts) => api(path, { method: 'POST', body: body ?? {}, ...opts });
// Escapes a value for use inside a double-quoted CSS string (e.g. url("...")): backslash, quote and line breaks.
const cssStr = (s) => String(s).replace(/[\\"\r\n]/g, (c) => '\\' + c.charCodeAt(0).toString(16) + ' ');
const ipath = (id) => encodeURIComponent(String(id));

const toastBox = h('div', { id: 'toasts', 'aria-live': 'polite' });
document.body.append(toastBox);
function toast(level, message, action = null) {
  level = ['info', 'success', 'warn', 'error'].includes(level) ? level : 'info';
  message = String(message ?? '');
  if (!action) {
    for (const t of toastBox.children) if (t.dataset.msg === message) { t.classList.remove('out'); return; }
  }
  const kill = () => { clearTimeout(timer); el.classList.add('out'); setTimeout(() => el.remove(), 220); };
  const actBtn = action ? h('button', { type: 'button', class: 'toast-act', text: action.label, onclick: (e) => {
    e.stopPropagation(); kill(); action.run();
  } }) : null;
  const el = h('div', { class: 'toast ' + level, role: level === 'error' ? 'alert' : 'status', dataset: { msg: message } },
    h('span', { class: 't-msg', text: message }), actBtn);
  el.addEventListener('click', kill);
  toastBox.append(el);
  while (toastBox.children.length > 5) toastBox.firstChild.remove();
  const timer = setTimeout(kill, action ? 7000 : level === 'error' ? 8000 : 4500);
}

/* ============================================================ overlays / layers */
const layers = [];
const FOCUSABLE_SEL = 'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';
function getFocusables(root) {
  if (!root) return [];
  return [...root.querySelectorAll(FOCUSABLE_SEL)].filter((el) => !el.hidden && !el.closest('[hidden], [inert]') && el.offsetParent !== null);
}
function pushLayer(l) {
  const a = document.activeElement;
  // Only restore focus on close if the opener had keyboard focus (or text-input focus),
  // so dismissing a mouse-opened modal with Esc doesn't leave a stuck :focus-visible highlight.
  const restore = a instanceof HTMLElement && (a.matches?.(':focus-visible') || a.classList.contains('sel') || /^(INPUT|TEXTAREA|SELECT)$/.test(a.tagName));
  l.prevFocus = restore ? a : null;
  layers.push(l);
  lockUpdate();
}
function removeLayer(l) {
  const i = layers.indexOf(l);
  if (i >= 0) layers.splice(i, 1);
  lockUpdate();
  const prev = l.prevFocus;
  l.prevFocus = null;
  const top = layers[layers.length - 1];
  if (prev?.isConnected && !prev.closest('[hidden], [inert]') && (!top || top.root?.contains(prev))) {
    requestAnimationFrame(() => prev.focus({ preventScroll: true }));
  }
}
// Locking hides the page scrollbar. Its width is put back as padding so the page behind a dialog doesn't shift.
let lockTimer = 0;
function lockUpdate() {
  const lock = layers.some((l) => l.lock), b = document.body;
  clearTimeout(lockTimer);
  if (lock === b.classList.contains('lock')) return;
  if (lock) {
    const before = b.getBoundingClientRect().width;
    b.classList.add('lock');
    const diff = Math.max(0, Math.round(b.getBoundingClientRect().width - before));
    b.style.setProperty('--sbw', diff + 'px');
  } else {
    const sbw = parseFloat(b.style.getPropertyValue('--sbw')) || 0;
    const unlock = () => {
      if (layers.some((l) => l.lock)) return;
      b.style.setProperty('--sbw', '0px');
      b.classList.remove('lock');
    };
    if (sbw > 0) lockTimer = setTimeout(unlock, 210);
    else unlock();
  }
}
function makeOverlay(cls) {
  const o = h('div', { class: 'overlay ' + cls, hidden: true });
  document.body.append(o);
  return o;
}
function showOv(o) {
  o.hidden = false;
  requestAnimationFrame(() => requestAnimationFrame(() => o.classList.add('open')));
}
function hideOv(o) {
  o.classList.remove('open');
  setTimeout(() => { if (!o.classList.contains('open')) o.hidden = true; }, 200);
}
// Closes an overlay only when the press started AND ended on the backdrop.
function backdropClose(o, fn) {
  let down = false;
  o.addEventListener('pointerdown', (e) => { down = e.target === o; });
  o.addEventListener('click', (e) => { if (down && e.target === o) fn(); down = false; });
}

let dlgUid = 0;
function confirmDialog(title, message, okText = 'Confirm', danger = false) {
  return new Promise((resolve) => {
    const ov = makeOverlay('confirm-ov');
    const uid = ++dlgUid;
    const tid = 'dlg-t-' + uid, mid = 'dlg-m-' + uid;
    const ok = h('button', { class: 'btn ' + (danger ? 'danger' : 'primary'), type: 'button', onclick: () => finish(true), text: okText });
    const dlg = h('div', { class: 'dialog confirm', role: 'alertdialog', 'aria-modal': 'true', 'aria-labelledby': tid, 'aria-describedby': mid, tabindex: '-1' },
      h('h3', { id: tid, text: title }), h('p', { id: mid, text: message }),
      h('div', { class: 'row end' },
        h('button', { class: 'btn', type: 'button', onclick: () => finish(false), text: 'Cancel' }), ok));
    const layer = { lock: true, root: dlg, close: () => finish(false) };
    function finish(v) {
      removeLayer(layer); hideOv(ov); setTimeout(() => ov.remove(), 260); resolve(v);
    }
    ov.append(dlg);
    backdropClose(ov, () => finish(false));
    pushLayer(layer); showOv(ov);
    setTimeout(() => ok.focus(), 30);
  });
}

// Simple popover anchored below a trigger inside a position:relative wrapper.
let openPop = null;
let popDismissedAt = 0;
function clampPop(pop, trigger = openPop?.trigger) {
  pop.style.right = '';
  pop.style.left = '';
  pop.style.maxHeight = '';
  if (pop === el.filtPop && trigger && pop.offsetParent) {
    const pr = pop.offsetParent.getBoundingClientRect();
    const tr = trigger.getBoundingClientRect();
    pop.style.left = Math.round(tr.left - pr.left) + 'px';
    pop.style.right = 'auto';
  }
  const r = pop.getBoundingClientRect();
  if (r.right > innerWidth - 8) {
    pop.style.left = '';
    pop.style.right = '0';
  }
  const r2 = pop.getBoundingClientRect();
  if (r2.left < 8) {
    if (pop.style.right === 'auto') pop.style.left = (parseFloat(pop.style.left || 0) + (8 - r2.left)) + 'px';
    else pop.style.right = (r2.left - 8) + 'px';
  }
  const top = pop.getBoundingClientRect().top;
  if (top > 0) pop.style.maxHeight = Math.max(180, Math.floor(innerHeight - top - 12)) + 'px';
}
function togglePop(pop, trigger, onClose) {
  if (openPop && openPop.pop === pop) { closePop(); return; }
  closePop();
  clearTimeout(pop._closeT);
  pop.classList.remove('closing');
  pop.hidden = false;
  clampPop(pop, trigger);
  openPop = { pop, trigger, onClose };
  trigger?.setAttribute('aria-expanded', 'true');
}
function closePop(restoreFocus = false) {
  if (!openPop) return;
  const o = openPop;
  openPop = null;
  o.trigger?.setAttribute('aria-expanded', 'false');
  clearTimeout(o.pop._closeT);
  const done = () => {
    o.pop.classList.remove('closing');
    o.pop.hidden = true;
    o.pop.style.right = '';
    o.pop.style.left = '';
    o.pop.style.maxHeight = '';
    o.onClose?.();
  };
  if (o.onClose) {
    done();
  } else {
    o.pop.classList.add('closing');
    o.pop._closeT = setTimeout(() => { if (openPop?.pop !== o.pop) done(); }, 130);
  }
  if (restoreFocus && o.trigger?.isConnected && !o.trigger.closest('[inert]')) o.trigger.focus({ preventScroll: true });
}
window.addEventListener('resize', () => { if (openPop) clampPop(openPop.pop, openPop.trigger); });
document.addEventListener('pointerdown', (e) => {
  if (e.target.closest?.('.fpanel')) return;
  if (openPop && !openPop.pop.contains(e.target) && !openPop.trigger?.contains(e.target)) {
    popDismissedAt = performance.now();
    closePop();
  }
}, true);

/* ============================================================ context menus */
// items: { label, icon, run, danger, disabled, hint } or '-' (separator); falsy entries are skipped.
let ctxMenu = null;
let ctxDismissedAt = 0;
function closeMenu(restoreFocus = false) {
  if (!ctxMenu) return;
  const m = ctxMenu;
  ctxMenu = null;
  m.target?.classList.remove('ctx-on');
  m.el.classList.add('closing');
  setTimeout(() => m.el.remove(), 130);
  if (restoreFocus && m.target?.isConnected && !m.target.closest('[inert]')) m.target.focus({ preventScroll: true });
}
function showMenu(e, items, { title, target } = {}) {
  e.preventDefault(); e.stopPropagation();
  closeMenu(); closePop(); closeFloat();
  const list = [];
  for (const it of items) {
    if (!it) continue;
    if (it === '-') { if (list.length && list[list.length - 1] !== '-') list.push('-'); continue; }
    list.push(it);
  }
  while (list[list.length - 1] === '-') list.pop();
  if (!list.length) return;
  const menu = h('div', { class: 'ctx', role: 'menu' },
    title ? h('div', { class: 'ctx-title', text: title }) : null,
    list.map((it) => it === '-' ? h('div', { class: 'ctx-sep', role: 'separator' })
      : h('button', { type: 'button', role: 'menuitem', class: 'ctx-i' + (it.danger ? ' danger' : ''), disabled: !!it.disabled, title: it.hint || '',
        onclick: () => { closeMenu(); it.run(); } }, it.icon ? icon(it.icon) : h('span', { class: 'ic' }), h('span', { text: it.label }))));
  document.body.append(menu);
  // Keyboard-opened menus (context-menu key) have no pointer position: use the element instead.
  let x = e.clientX, y = e.clientY;
  if (!x && !y && (target || e.target)?.getBoundingClientRect) { const r = (target || e.target).getBoundingClientRect(); x = r.left + 12; y = r.top + 12; }
  const mw = menu.offsetWidth, mh = menu.offsetHeight;
  menu.style.left = Math.max(6, Math.min(x, innerWidth - mw - 6)) + 'px';
  menu.style.top = Math.max(6, Math.min(y + mh > innerHeight - 6 ? y - mh : y, innerHeight - mh - 6)) + 'px';
  ctxPoint = { x, y };
  target?.classList.add('ctx-on');
  ctxMenu = { el: menu, target };
  menu.addEventListener('keydown', (k) => {
    const btns = [...menu.querySelectorAll('.ctx-i:not(:disabled)')];
    const i = btns.indexOf(document.activeElement);
    if (k.key === 'ArrowDown' || k.key === 'ArrowUp') {
      k.preventDefault();
      btns[(i + (k.key === 'ArrowDown' ? 1 : -1) + btns.length) % btns.length]?.focus();
    } else if (k.key === 'Escape' || k.key === 'Tab') { k.preventDefault(); k.stopPropagation(); closeMenu(true); }
  });
  if (!e.clientX && !e.clientY) menu.querySelector('.ctx-i:not(:disabled)')?.focus();
}
document.addEventListener('pointerdown', (e) => { if (ctxMenu && !ctxMenu.el.contains(e.target)) { ctxDismissedAt = performance.now(); closeMenu(); } }, true);
window.addEventListener('blur', closeMenu);
window.addEventListener('resize', closeMenu);
document.addEventListener('scroll', closeMenu, true);
// The browser's own menu only where it is useful: text fields, links and selected text.
document.addEventListener('contextmenu', (e) => {
  if (e.defaultPrevented) return;
  if (e.target.closest?.('input, textarea, select, [contenteditable], .desc a')) return;
  if (String(getSelection() || '').trim()) return;
  e.preventDefault();
});

async function copyText(text, msg = 'Copied.') {
  try { await navigator.clipboard.writeText(text); toast('success', msg); }
  catch { toast('error', 'Could not copy to the clipboard.'); }
}
function imageFilename(url) {
  try {
    const seg = decodeURIComponent(new URL(url, location.href).pathname.split('/').pop() || '');
    if (seg && /\.[a-z0-9]{2,5}$/i.test(seg)) return seg;
  } catch { /* ignore */ }
  return 'image.png';
}
async function copyImage(imgEl, url) {
  if (!navigator.clipboard?.write || typeof ClipboardItem === 'undefined') {
    toast('error', 'Image clipboard copy is not supported here.');
    return;
  }
  const safe = imgSrc(url);
  if (!safe) { toast('error', 'Could not copy image to the clipboard.'); return; }
  const sameOrigin = (() => { try { return new URL(safe, location.href).origin === location.origin; } catch { return false; } })();
  const toPngBlob = () => new Promise((resolve, reject) => {
    const draw = (im) => {
      try {
        let w = im.naturalWidth, h = im.naturalHeight;
        if (!w || !h) { reject(new Error('Image not loaded')); return; }
        const MAX_EDGE = 4096;
        if (w > MAX_EDGE || h > MAX_EDGE) {
          const s = MAX_EDGE / Math.max(w, h);
          w = Math.max(1, Math.round(w * s));
          h = Math.max(1, Math.round(h * s));
        }
        const c = document.createElement('canvas');
        c.width = w; c.height = h;
        c.getContext('2d').drawImage(im, 0, 0, w, h);
        c.toBlob((b) => (b ? resolve(b) : reject(new Error('PNG encode failed'))), 'image/png');
      } catch (err) { reject(err); }
    };
    if (sameOrigin && imgEl?.complete && imgEl.naturalWidth) { draw(imgEl); return; }
    const im = new Image();
    if (!sameOrigin) im.crossOrigin = 'anonymous';
    im.onload = () => draw(im);
    im.onerror = () => reject(new Error('Could not load image'));
    im.src = safe;
  });
  try {
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': toPngBlob() })]);
    toast('success', 'Image copied to clipboard.');
  } catch {
    toast('error', 'Could not copy image to the clipboard.');
  }
}
function downloadImage(url) {
  const safe = safeUrl(url);
  if (!safe) return;
  const sameOrigin = (() => { try { return new URL(safe, location.href).origin === location.origin; } catch { return false; } })();
  if (!sameOrigin) { openExternal(safe); return; }
  const a = h('a', { href: safe, download: imageFilename(safe), hidden: true });
  document.body.append(a);
  a.click();
  a.remove();
}
function openExternal(url) { if (safeUrl(url)) window.open(url, '_blank', 'noopener,noreferrer'); }

/* reusable bits */
function bar(done, total, cls) {
  const i = h('i');
  const b = h('div', { class: 'bar' + (cls ? ' ' + cls : '') }, i);
  setBar(b, done, total);
  return b;
}
function setBar(b, done, total) {
  if (!total) { b.classList.add('indet'); b.firstChild.style.width = ''; }
  else { b.classList.remove('indet'); b.firstChild.style.width = pct(done, total) + '%'; }
}
function placeholder() { return h('div', { class: 'ph' }, icon('image')); }
// A shop's round icon, or the shop glyph when there is none (or it fails to load).
function shopIcon(url, cls) {
  const src = imgSrc(url);
  if (!src) return icon('shop', cls + ' ph');
  const img = h('img', { class: cls, src, alt: '', decoding: 'async', draggable: 'false' });
  img.addEventListener('error', () => img.replaceWith(icon('shop', cls + ' ph')), { once: true });
  return img;
}
function thumbImg(url, cls = 'mini-th') {
  const src = imgSrc(url);
  if (!src) return h('div', { class: cls + ' ph' }, icon('image'));
  const img = h('img', { class: cls, src, alt: '', loading: 'lazy', decoding: 'async', draggable: 'false' });
  img.addEventListener('error', () => img.replaceWith(h('div', { class: cls + ' ph' }, icon('image'))), { once: true });
  return img;
}
function chipEditor({ values, onChange, placeholder, tagMode }) {
  let list = [...values];
  const wrap = h('div', { class: 'chips' });
  const input = h('input', { type: 'text', class: 'chip-in', placeholder, autocomplete: 'off', spellcheck: 'false' });
  function commit() {
    const v = input.value.trim().replace(/,$/, '').trim();
    input.value = '';
    if (v && !list.includes(v)) { list.push(v); draw(); onChange([...list]); }
  }
  wrap.append(input);
  function draw() {
    for (const c of [...wrap.querySelectorAll('.chip')]) c.remove();
    for (let i = 0; i < list.length; i++) {
      const v = list[i];
      const idx = i;
      input.before(h('span', { class: 'chip' }, h('span', { text: v }),
        h('button', { type: 'button', class: 'chip-x', 'aria-label': 'Remove ' + v, onclick: () => { list.splice(idx, 1); draw(); onChange([...list]); } }, icon('x'))));
    }
  }
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ',') { e.preventDefault(); commit(); }
    else if (e.key === 'Backspace' && !input.value && list.length) { list.pop(); draw(); onChange([...list]); input.focus(); }
    if (e.key !== 'Escape') e.stopPropagation();
  });
  input.addEventListener('blur', commit);
  wrap.addEventListener('click', () => input.focus());
  draw();
  return wrap;
}

/* ============================================================ top bar */
const el = {
  top: $('#top'), q: $('#q'), qClear: $('#qClear'), qHelpBtn: $('#qHelpBtn'), qHelp: $('#qHelp'),
  searchIc: $('#searchIc'), qRecent: $('#qRecent'), conn: $('#conn'),
  syncBtn: $('#syncBtn'), syncMenuBtn: $('#syncMenuBtn'), syncMenu: $('#syncMenu'),
  syncStrip: $('#syncStrip'), syncStripInner: $('#syncStrip .ss-inner'),
  dlBtn: $('#dlBtn'), setBtn: $('#setBtn'),
  bannerWrap: $('#bannerWrap'), banner: $('#banner'),
  updateBannerWrap: $('#updateBannerWrap'), updateBanner: $('#updateBanner'),
  addBtn: $('#addBtn'),
  filtSlot: $('#filtSlot'), filtBtn: $('#filtBtn'), filtPop: $('#filtPop'),
  filters: $('#filters'), empty: $('#empty'), grid: $('#grid'), onboarding: $('#onboarding'),
};
function applyUiPrefs() {
  el.grid.style.setProperty('--card-size', prefs.size + 'px');
  el.grid.style.setProperty('--grid-gap', GRID_GAPS[prefs.gridGap] || GRID_GAPS.normal);
  const b = document.body.classList;
  b.toggle('adult-blur', !!prefs.adultBlur);
  b.toggle('no-card-tint', !prefs.cardTint);
  b.toggle('no-card-glow', !prefs.cardGlow);
  b.toggle('no-card-labels', !prefs.cardLabels);
  b.toggle('no-card-stats', !prefs.cardStats);
  b.toggle('no-card-rels', !prefs.cardRels);
  b.toggle('reduce-motion', !!prefs.reduceMotion);
  if (prefs.adultBlur) {
    for (const vi of el.grid.querySelectorAll('.th-blur:not([src])')) {
      const th = vi.closest('.thumb')?.querySelector('img.th');
      if (th?.getAttribute('src') && vi.dataset.src) vi.src = vi.dataset.src;
    }
  }
  if (!prefs.animGifs) for (const c of el.grid.children) stopGif(c);
}
applyUiPrefs();
new ResizeObserver(() => document.documentElement.style.setProperty('--head-h', el.top.offsetHeight + 'px')).observe(el.top);

el.searchIc.append(icon('search'));
el.qClear.append(icon('x'));
el.qHelpBtn.append(icon('help'));
el.q.value = S.q;
el.qClear.hidden = !S.q;

function setUrl(changes, mode) {
  const p = new URLSearchParams(location.search);
  if ('q' in changes) { changes.q ? p.set('q', changes.q) : p.delete('q'); }
  if ('id' in changes) { changes.id ? p.set('id', changes.id) : p.delete('id'); }
  const s = p.toString();
  const url = location.pathname + (s ? '?' + s : '') + location.hash;
  if (mode === 'push') history.pushState({ bmModal: 1 }, '', url);
  else history.replaceState(mode === 'clear' ? null : history.state, '', url);
}

function runSearch() {
  const v = el.q.value.trim();
  if (v === S.q) return;
  S.q = v;
  setUrl({ q: v }, 'replace');
  loadItems();
}
const runSearchDebounced = debounce(runSearch, 250);
el.q.addEventListener('input', () => { el.qClear.hidden = !el.q.value; runSearchDebounced(); noteTypedSearch(); });
el.q.addEventListener('keydown', (e) => {
  if (e.key === 'Enter') { runSearch(); noteSearch(S.q); el.q.blur(); }
  else if (e.key === 'ArrowDown' && !el.q.value && openPop?.pop !== el.qRecent) { e.preventDefault(); openRecent(true); }
  else if (e.key === 'Escape') {
    if (openPop?.pop === el.qHelp) { closePop(); e.stopPropagation(); return; }
    if (el.q.value) { setQuery(''); } else el.q.blur();
    e.stopPropagation();
  }
});
el.qClear.addEventListener('click', () => { setQuery(''); el.q.focus(); });
el.q.addEventListener('blur', () => { if (el.q.value.trim() === S.q) noteSearch(S.q, { needHits: true }); });

// Recent searches: the magnifier opens the last few finished searches to run again.
// A search counts once it is finished: Enter, leaving the box, opening a result, 2.5 s without typing,
// or one started by a click (tag, shop, linked items). Stays on this device only.
const RECENT_KEY = 'bm.recentSearches';
const RECENT_MAX = 8;
let recent = [];
try { recent = (JSON.parse(localStorage.getItem(RECENT_KEY) || '[]') || []).filter((x) => typeof x === 'string' && x.trim()).slice(0, RECENT_MAX); } catch { /* ignore */ }
let recentAt = 0;
function saveRecent() { try { localStorage.setItem(RECENT_KEY, JSON.stringify(recent)); } catch { /* ignore */ } }
function noteSearch(q, { needHits = false } = {}) {
  q = (q || '').trim();
  if (!q || (needHits && !(S.loaded && S.total > 0))) return;
  clearTimeout(typedTimer);
  const low = q.toLowerCase();
  const head = recent[0]?.toLowerCase();
  if (head === low) { recentAt = Date.now(); return; }
  // Still refining the last search ("manu" -> "manuka"): replace it rather than keep both.
  const refining = head && Date.now() - recentAt < 60000 && (low.startsWith(head) || head.startsWith(low));
  recent = [q, ...recent.slice(refining ? 1 : 0).filter((x) => x.toLowerCase() !== low)].slice(0, RECENT_MAX);
  recentAt = Date.now();
  saveRecent();
  if (openPop?.pop === el.qRecent) renderRecent();
}
let typedTimer = 0;
function noteTypedSearch() {
  clearTimeout(typedTimer);
  typedTimer = setTimeout(() => { if (el.q.value.trim() === S.q) noteSearch(S.q, { needHits: true }); }, 2500);
}
// "rel:123", "id:123" and "shop:..." read poorly as text: those rows show what they point at as a mini card
// (the item, or the shop with its icon).
const RECENT_REF_RE = /(?:^|\s)(rel|id|shop|author):(?:"([^"]+)"|(\S+))/i;
const recentRefs = new Map(); // 'item:<id>' / 'shop:<name>' -> data, null when unknown, undefined while loading
function recentRef(key, load) {
  if (recentRefs.has(key)) return recentRefs.get(key);
  recentRefs.set(key, undefined);
  load().then((x) => x || null, () => null).then((x) => {
    recentRefs.set(key, x);
    if (recentRefs.size > 80) recentRefs.delete(recentRefs.keys().next().value);
    if (openPop?.pop === el.qRecent) renderRecent();
  });
  return undefined;
}
const recentItem = (id) => S.items.find((x) => x.id === id) || recentRef('item:' + id, () =>
  api('/api/items?' + new URLSearchParams({ q: 'id:' + quoteVal(id), adult: 'show' }), { quiet: true }).then((r) => r?.items?.find((x) => x.id === id)));
const recentShop = (name) => recentRef('shop:' + name.toLowerCase(), () =>
  api('/api/shops/lookup?' + new URLSearchParams({ name }), { quiet: true }));
function recentLabel(q) {
  const m = RECENT_REF_RE.exec(q);
  const plain = () => [icon('history'), h('span', { class: 'rc-q', text: q })];
  if (!m) return plain();
  const op = m[1].toLowerCase(), val = m[2] ?? m[3];
  const rest = (q.slice(0, m.index) + ' ' + q.slice(m.index + m[0].length)).trim();
  const card = (th, name, kind) => [th, h('span', { class: 'rc-t' }, h('span', { class: 'rc-name', text: name }),
    h('span', { class: 'rc-sub', text: rest ? `${kind} · ${rest}` : kind }))];
  if (op === 'shop' || op === 'author') {
    const s = recentShop(val);
    if (!s) return plain();
    const src = imgSrc(s.icon);
    const th = src ? h('img', { class: 'rc-th rc-shop', src, alt: '', decoding: 'async', draggable: 'false' })
      : h('div', { class: 'rc-th rc-shop ph' }, icon('shop'));
    const name = (prefs.english && s.name_en) || s.name;
    return card(th, name, s.items ? `Shop · ${plural(s.items, 'item', 'items')}` : 'Shop');
  }
  const it = recentItem(val);
  if (!it) return plain();
  return card(thumbImg(it.thumb_url, 'rc-th' + (it.is_adult ? ' adult' : '')), itemName(it), op === 'rel' ? 'Linked items' : 'Item');
}
function renderRecent() {
  const pop = el.qRecent;
  // Keep keyboard focus on the same row (or the one that took its place) when the list changes.
  const focusIdx = [...pop.querySelectorAll('.rc-row')].indexOf(document.activeElement?.closest?.('.rc-row'));
  const rows = recent.map((q) => h('div', { class: 'rc-row' },
    h('button', { type: 'button', class: 'rc-go', title: q, onclick: () => { closePop(); noteSearch(q); searchFor(q); } },
      ...recentLabel(q)),
    h('button', { type: 'button', class: 'icon-btn sm', title: 'Remove from recent searches', 'aria-label': 'Remove "' + q + '" from recent searches',
      onclick: () => { recent = recent.filter((x) => x !== q); saveRecent(); renderRecent(); } }, icon('x'))));
  pop.replaceChildren(
    h('div', { class: 'lbl', text: 'Recent searches' }),
    ...(rows.length ? [
      h('div', { class: 'rc-list' }, rows),
      h('div', { class: 'rc-foot' }, h('button', { type: 'button', class: 'btn sm ghost',
        onclick: () => { recent = []; saveRecent(); renderRecent(); el.searchIc.focus(); } }, 'Clear')),
    ] : [h('p', { class: 'muted small rc-empty', text: 'Searches you run show up here.' })]));
  if (focusIdx >= 0) {
    const gos = pop.querySelectorAll('.rc-go');
    (gos[Math.min(focusIdx, gos.length - 1)] || el.searchIc).focus();
  }
}
function openRecent(keyboard) {
  renderRecent();
  if (openPop?.pop !== el.qRecent) togglePop(el.qRecent, el.searchIc);
  if (keyboard) el.qRecent.querySelector('.rc-go')?.focus();
}
el.searchIc.addEventListener('click', (e) => {
  if (openPop?.pop === el.qRecent) { closePop(); return; }
  openRecent(e.detail === 0);
});
el.qRecent.addEventListener('keydown', (e) => {
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  const gos = [...el.qRecent.querySelectorAll('.rc-go')];
  if (!gos.length) return;
  e.preventDefault();
  const i = gos.indexOf(document.activeElement.closest('.rc-row')?.querySelector('.rc-go'));
  if (e.key === 'ArrowUp' && i <= 0) { closePop(); el.q.focus(); return; }
  gos[Math.min(gos.length - 1, i < 0 ? 0 : i + (e.key === 'ArrowDown' ? 1 : -1))].focus();
});
function setQuery(v) {
  el.q.value = v; el.qClear.hidden = !v;
  S.q = v.trim();
  setUrl({ q: S.q }, 'replace');
  loadItems();
}

// Search help popover
{
  const ops = [
    ['shop:<text>', 'Items from a shop (alias author:)', 'shop:'],
    ['tag:<text>', 'Items with a tag', 'tag:'],
    ['rel:<id>', 'An item plus its related items', 'rel:'],
    ['id:<id>', 'A specific item id', 'id:'],
    ['label:<name>', 'Items with a label', 'label:'],
    ['is:unlabeled', 'Items without labels', 'is:unlabeled'],
    ['is:avatar', 'Avatars only', 'is:avatar'],
    ['is:asset', 'Assets only', 'is:asset'],
    ['is:adult', 'Adult items', 'is:adult'],
    ['is:fav', 'Favorites', 'is:fav'],
    ['is:update', 'Items with an update', 'is:update'],
    ['is:delisted', 'No longer on Booth', 'is:delisted'],
    ['is:missing', 'Not fully downloaded', 'is:missing'],
    ['is:downloaded', 'Fully downloaded', 'is:downloaded'],
    ['is:gift', 'Received as a gift', 'is:gift'],
    ['is:free', 'Free downloads', 'is:free'],
    ['is:manual', 'Added by link', 'is:manual'],
    ['is:custom', 'Custom (non-Booth) items', 'is:custom'],
  ];
  el.qHelp.append(
    h('div', { class: 'lbl', text: 'Search operators' }),
    h('p', { class: 'muted small', text: 'Free text searches names, translations, shops, tags, descriptions and aliases. Click an operator to insert it.' }),
    h('div', { class: 'ops' }, ops.map(([code, desc, ins]) =>
      h('button', {
        type: 'button', class: 'op', onclick: () => {
          const v = el.q.value;
          el.q.value = (v && !v.endsWith(' ') ? v + ' ' : v) + ins;
          el.qClear.hidden = false; closePop(); el.q.focus();
        },
      }, h('code', { text: code }), h('span', { text: desc })))),
    h('p', { class: 'muted small' }, 'Quote values with spaces: ', h('code', { text: 'shop:"foo bar"' }),
      '. Prefix a term with ', h('code', { text: '-' }), ' to exclude it.'));
  el.qHelpBtn.addEventListener('click', () => togglePop(el.qHelp, el.qHelpBtn));
}

/* ---------- sync + downloads + settings buttons ---------- */
el.syncBtn.append(icon('sync'), h('span', { class: 'lbl-t', text: 'Sync' }), h('span', { class: 'sync-pct' }));
el.syncMenuBtn.append(icon('chevD'));
el.syncMenu.append(
  h('button', { type: 'button', class: 'pop-item', onclick: () => { closePop(); startSync(true); } },
    h('b', { text: 'Full sync' }), h('span', { class: 'muted small', text: 'Refetch metadata for every item' })));
el.syncMenuBtn.addEventListener('click', () => togglePop(el.syncMenu, el.syncMenuBtn));
el.dlBtn.append(icon('download'), h('span', { class: 'lbl-t', text: 'Downloads' }), h('span', { class: 'badge', hidden: true }));
el.setBtn.append(icon('settings'), h('span', { class: 'lbl-t', text: 'Settings' }), h('span', { class: 'upd-dot', hidden: true }));
el.addBtn.append(icon('plus'), h('span', { class: 'lbl-t', text: 'Add item' }));
el.addBtn.title = 'Add an item by link (Booth, Gumroad, Jinxxy, Payhip) or as a custom item';
el.filtBtn.append(icon('filter'), h('span', { class: 'lbl-t', text: 'Filters' }), h('span', { class: 'badge', hidden: true }));
el.conn.append(h('span', { class: 'dot' }), h('span', { class: 'lbl-t', text: 'Disconnected' }));
el.conn.title = 'Lost connection to BoothManager. Reconnecting...';

let syncBusy = false;
async function startSync(full) {
  const s = S.status;
  if (s && !s.has_cookie) { openSettings('account'); return; }
  if (syncBusy) return;
  syncBusy = true; el.syncBtn.disabled = true;
  try {
    const r = await post('/api/sync', full ? { full: true } : {});
    if (r && r.started === false) toast('info', 'A sync is already running.');
  } catch { /* toasted */ }
  finally { syncBusy = false; el.syncBtn.disabled = false; }
}
el.syncBtn.addEventListener('click', async () => {
  if (syncBusy) return;
  if (S.status?.sync?.running) {
    syncBusy = true; el.syncBtn.disabled = true;
    try { await post('/api/sync/cancel'); } catch { /* toasted */ }
    finally { syncBusy = false; el.syncBtn.disabled = false; }
  } else startSync(false);
});
el.dlBtn.addEventListener('click', () => toggleDownloads());
el.setBtn.addEventListener('click', () => openSettings());
el.addBtn.addEventListener('click', () => openAddItem());

/* ---------- add an item by link ---------- */
const BOOTH_ADD_RE = /^(?:https?:\/\/)?(?:[\w-]+\.)?booth\.pm\/(?:[a-z]{2}(?:-[a-z]+)?\/)?items\/(\d+)/i;
const EXTERNAL_STORE_RE = {
  Gumroad: /^(?:https?:\/\/)?(?:(?:[\w-]+\.)?gumroad\.com\/l\/[^/?#\s]+|(?:www\.)?gum\.co\/[^/?#\s]+)/i,
  Jinxxy: /^(?:https?:\/\/)?(?:[\w-]+\.)?jinxxy\.com\/(?!market(?:place)?\/|explore\/|search\/|login\/|logout\/|signup\/|register\/|settings\/|account\/|cart\/|checkout\/|library\/|inventory\/|messages\/|notifications\/|about\/|help\/|support\/|terms\/|privacy\/|legal\/|api\/|blog\/|docs\/|creators\/|categories\/|tags\/|wishlist(?:s)?\/|orders\/|dashboard\/|sell\/|pricing\/)[^/?#\s]+\/[^/?#\s]+/i,
  Payhip: /^(?:https?:\/\/)?(?:[\w-]+\.)?payhip\.com\/(?:[^/?#\s]+\/)?b\/[^/?#\s]+/i,
};
function detectExternalStore(raw) {
  const v = String(raw || '').trim();
  for (const [name, re] of Object.entries(EXTERNAL_STORE_RE)) if (re.test(v)) return name;
  return null;
}
function customStoreLabel(url) {
  try {
    const host = new URL(url).hostname.toLowerCase();
    if (host === 'gumroad.com' || host.endsWith('.gumroad.com') || host === 'gum.co' || host === 'www.gum.co') return 'Gumroad';
    if (host === 'jinxxy.com' || host.endsWith('.jinxxy.com')) return 'Jinxxy';
    if (host === 'payhip.com' || host.endsWith('.payhip.com')) return 'Payhip';
  } catch { /* ignore */ }
  return 'Website';
}

function openAddItem() {
  const ov = makeOverlay('confirm-ov');
  let busy = false;
  function finish() { if (busy) return; removeLayer(layer); hideOv(ov); setTimeout(() => ov.remove(), 260); }
  const input = h('input', { type: 'text', class: 'in', placeholder: 'Booth, Gumroad, Jinxxy, or Payhip link', 'aria-label': 'Item link', autocomplete: 'off', spellcheck: 'false' });
  const msg = h('div', { class: 'form-msg', 'aria-live': 'polite' });
  const go = h('button', { class: 'btn primary', type: 'button', onclick: () => submit() }, icon('plus'), h('span', { text: 'Add' }));
  const cancel = h('button', { class: 'btn', type: 'button', onclick: () => finish(), text: 'Cancel' });
  const closeBtn = h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: () => finish() }, icon('x'));
  const say = (text, err) => { msg.className = 'form-msg' + (err ? ' err' : ''); msg.textContent = text; };
  async function submit() {
    const v = input.value.trim();
    if (!v) { input.focus(); return; }
    const isBooth = /^\d+$/.test(v) || BOOTH_ADD_RE.test(v);
    const extStore = isBooth ? null : detectExternalStore(v);
    if (!isBooth && !extStore) { say('Paste a Booth, Gumroad, Jinxxy, or Payhip item link.', true); input.focus(); return; }
    busy = true; go.disabled = input.disabled = cancel.disabled = closeBtn.disabled = true;
    if (isBooth) {
      say('Fetching the item from Booth...');
      try {
        const r = await post('/api/items/add', { url: v }, { quiet: true });
        busy = false; finish();
        if (r.existing) toast('info', 'That item is already in your library.');
        else toast('success', `Added "${itemName(r)}"` + (r.queued ? `, downloading ${plural(r.queued, 'file', 'files')}.` : '.'));
        openItem(r.id);
      } catch (e) {
        busy = false; go.disabled = input.disabled = cancel.disabled = closeBtn.disabled = false;
        say(e.message, true); input.focus();
      }
      return;
    }
    say(extStore === 'Payhip' ? 'Fetching from Payhip (a verification window may open)...' : `Fetching details from ${extStore}...`);
    try {
      const r = await post('/api/custom/fetch', { url: v }, { quiet: true });
      busy = false; finish();
      if (r.existing) {
        toast('info', 'That item is already in your library.');
        openItem(r.id);
      } else {
        openCustomWizard(null, r);
      }
    } catch (e) {
      busy = false; go.disabled = input.disabled = cancel.disabled = closeBtn.disabled = false;
      say(e.message, true); input.focus();
    }
  }
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') submit(); });
  const custom = () => { if (busy) return; finish(); openCustomWizard(); };
  const dlg = h('div', { class: 'dialog confirm add-dlg', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Add an item', tabindex: '-1' },
    h('div', { class: 'dlg-head' }, h('h3', { text: 'Add an item' }), closeBtn),
    h('div', { class: 'seg add-mode', role: 'group', 'aria-label': 'Add mode' },
      h('button', { type: 'button', class: 'seg-b on', 'aria-pressed': 'true' }, icon('link'), h('span', { text: 'From link' })),
      h('button', { type: 'button', class: 'seg-b', 'aria-pressed': 'false', onclick: custom }, icon('edit'), h('span', { text: 'Custom item' }))),
    h('p', { text: 'Paste a link from Booth, Gumroad, Jinxxy, or Payhip. Booth items are added to your library (and downloaded automatically if auto-download is enabled); items from other stores open in the custom item wizard so you can attach your files.' }),
    input, msg,
    h('p', { class: 'muted small', text: 'Have something from elsewhere? Choose Custom item to enter your own name, images and files.' }),
    h('div', { class: 'row end' }, cancel, go));
  const layer = { lock: true, root: dlg, close: () => finish() };
  ov.append(dlg);
  backdropClose(ov, () => finish());
  pushLayer(layer); showOv(ov);
  setTimeout(() => input.focus(), 30);
}

/* ---------- custom items: create / edit wizard ---------- */
const IMG_EXT = /\.(jpe?g|png|webp|gif)$/i;
// Sends one file to a custom item with upload progress (fetch has none). Resolves with the server's answer.
function uploadToItem(id, kind, file, index, onProgress) {
  const xhr = new XMLHttpRequest();
  const p = new Promise((resolve, reject) => {
    const qs = new URLSearchParams({ kind, name: file.name });
    if (index != null) qs.set('index', String(index));
    xhr.open('POST', `/api/items/${ipath(id)}/upload?${qs}`);
    xhr.setRequestHeader('X-BM', '1');
    xhr.upload.onprogress = (e) => onProgress?.(e.loaded);
    xhr.onload = () => {
      let r = null;
      try { r = JSON.parse(xhr.responseText); } catch { /* not JSON */ }
      if (xhr.status >= 200 && xhr.status < 300) resolve(r);
      else reject(new Error(r?.error || `Upload of ${file.name} failed (${xhr.status}).`));
    };
    xhr.onerror = () => reject(new Error(`Upload of ${file.name} failed.`));
    xhr.onabort = () => reject(Object.assign(new Error('Cancelled.'), { cancelled: true }));
    xhr.send(file);
  });
  p.abort = () => xhr.abort();
  return p;
}
// Drop zone + hidden file input. onFiles gets an array of File.
function dropZone({ accept, label, hint, onFiles }) {
  const input = h('input', { type: 'file', multiple: true, accept: accept || '', hidden: true });
  input.addEventListener('change', () => { onFiles([...input.files]); input.value = ''; });
  const zone = h('div', { class: 'drop', tabindex: '0', role: 'button', 'aria-label': label },
    icon('plus'), h('b', { text: label }), h('span', { class: 'muted small', text: hint }), input);
  zone.addEventListener('click', () => input.click());
  zone.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); } });
  zone.addEventListener('dragover', (e) => { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; zone.classList.add('over'); });
  zone.addEventListener('dragleave', () => zone.classList.remove('over'));
  zone.addEventListener('drop', (e) => { e.preventDefault(); zone.classList.remove('over'); onFiles([...(e.dataTransfer?.files || [])]); });
  return zone;
}
const mediaName = (url) => { try { return decodeURIComponent(String(url).split('?')[0].split('/').pop()); } catch { return ''; } };

// Create (no argument), create pre-filled from a store fetch, or edit (an item detail or id) a custom item.
async function openCustomWizard(edit = null, prefetched = null) {
  if (edit && typeof edit !== 'object') edit = await api('/api/items/' + ipath(edit)).catch(() => null);
  if (edit && edit.source !== 'custom') { toast('error', 'Only custom items can be edited.'); return; }
  const isEdit = !!edit;
  const f = {
    name: edit?.name || prefetched?.name || '',
    author: edit?.shop_name || prefetched?.author || '',
    shop_url: edit?.shop_url || prefetched?.shop_url || '',
    description: edit?.description || prefetched?.description || '',
    tags: [...(edit?.tags || prefetched?.tags || [])],
    is_avatar: !!(edit ? edit.is_avatar : prefetched?.is_avatar),
    is_adult: !!(edit ? edit.is_adult : prefetched?.is_adult),
    url: edit?.url || prefetched?.url || '',
    price: edit?.price || prefetched?.price || '',
  };
  // Images: existing ({name, src}), fetched remote ({remoteUrl, src}), and new local ({file, src: blob url}).
  // Files: existing ({name, size}) and new ({file}).
  const imgs = isEdit
    ? (edit?.images || []).filter((u) => String(u).startsWith('/media/')).map((u) => ({ name: mediaName(u), src: u }))
    : (prefetched?.images || []).map((u) => ({ remoteUrl: u, src: u, name: '' }));
  const files = (edit?.local_files || []).map((x) => ({ name: x.path || x.name, size: x.size }));
  const removed = { images: [], files: [] };
  let createdId = null; // set once the item exists, so a retry after a failed upload updates it instead
  const blobs = [];

  const ov = makeOverlay('confirm-ov');
  let busy = false;
  let current = null; // running upload (abortable)
  let cancelled = false;
  const layer = { lock: true, close: () => close() };
  function close(force) {
    if (busy && !force) return;
    removeLayer(layer); hideOv(ov); setTimeout(() => ov.remove(), 260);
    blobs.forEach((u) => URL.revokeObjectURL(u));
  }
  const steps = ['Details', 'Images', 'Files', isEdit ? 'Save' : 'Review'];
  let step = 0;
  const stepper = h('ol', { class: 'wiz-steps' });
  const body = h('div', { class: 'wiz-body' });
  const msg = h('div', { class: 'form-msg', 'aria-live': 'polite' });
  const closeBtn = h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: () => close() }, icon('x'));
  const back = h('button', { class: 'btn', type: 'button', onclick: () => go(step - 1) }, h('span', { text: 'Back' }));
  const next = h('button', { class: 'btn primary', type: 'button', onclick: () => (step < steps.length - 1 ? go(step + 1) : submit()) });
  const cancel = h('button', { class: 'btn ghost', type: 'button', onclick: () => {
    if (busy) { cancelled = true; current?.abort?.(); } else close();
  }, text: 'Cancel' });
  const say = (text, err) => { msg.className = 'form-msg' + (err ? ' err' : ''); msg.textContent = text || ''; };

  // ---- step 1: details
  const nameIn = h('input', { type: 'text', class: 'in', value: f.name, maxlength: 300, placeholder: 'e.g. Winter Coat for Manuka', 'aria-label': 'Name' });
  nameIn.addEventListener('input', () => { f.name = nameIn.value; say(''); });
  const authorIn = h('input', { type: 'text', class: 'in', value: f.author, maxlength: 200, placeholder: 'Shop or creator', 'aria-label': 'Creator' });
  authorIn.addEventListener('input', () => { f.author = authorIn.value; });
  const urlIn = h('input', { type: 'url', class: 'in', value: f.url, placeholder: 'https://...', 'aria-label': 'Link', spellcheck: 'false' });
  urlIn.addEventListener('input', () => { f.url = urlIn.value; say(''); });
  const priceIn = h('input', { type: 'text', class: 'in narrow', value: f.price, maxlength: 40, placeholder: 'e.g. 1500 JPY', 'aria-label': 'Price' });
  priceIn.addEventListener('input', () => { f.price = priceIn.value; });
  const descIn = h('textarea', { class: 'in', rows: 5, placeholder: 'Optional. Notes, setup instructions, what is included...', 'aria-label': 'Description' });
  descIn.value = f.description;
  descIn.addEventListener('input', () => { f.description = descIn.value; });
  const typeSeg = h('div', { class: 'seg', role: 'radiogroup', 'aria-label': 'Type' });
  const drawType = () => fill(typeSeg, ...[[false, 'Asset'], [true, 'Avatar']].map(([v, l]) =>
    h('button', { type: 'button', class: 'seg-b' + (f.is_avatar === v ? ' on' : ''), role: 'radio', 'aria-checked': String(f.is_avatar === v), tabindex: f.is_avatar === v ? '0' : '-1',
      onclick: () => { f.is_avatar = v; drawType(); },
      onkeydown: (e) => {
        if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'ArrowUp' || e.key === 'ArrowDown') {
          e.preventDefault(); f.is_avatar = !f.is_avatar; drawType(); typeSeg.querySelector('.seg-b.on')?.focus();
        }
      } }, h('span', { text: l }))));
  drawType();
  const tagsEd = chipEditor({ values: f.tags, placeholder: 'Add a tag, press Enter', onChange: (l) => { f.tags = l; } });
  const detailsPane = h('div', { class: 'wiz-form' },
    h('label', { class: 'wiz-f' }, h('span', { class: 'lbl', text: 'Name' }), nameIn),
    h('div', { class: 'wiz-row' },
      h('label', { class: 'wiz-f' }, h('span', { class: 'lbl', text: 'Creator' }), authorIn),
      h('div', { class: 'wiz-f' }, h('span', { class: 'lbl', text: 'Type' }), typeSeg)),
    h('div', { class: 'wiz-row' },
      h('label', { class: 'wiz-f grow' }, h('span', { class: 'lbl', text: 'Link (store page, optional)' }), urlIn),
      h('label', { class: 'wiz-f' }, h('span', { class: 'lbl', text: 'Price' }), priceIn)),
    h('div', { class: 'wiz-f' }, h('span', { class: 'lbl', text: 'Tags' }), tagsEd),
    h('label', { class: 'wiz-f' }, h('span', { class: 'lbl', text: 'Description' }), descIn),
    h('div', { class: 'wiz-f' }, field('Adult content (18+)', 'Flags the item for the adult filter.', switchEl(f.is_adult, (v) => { f.is_adult = v; }, 'Adult content'))));

  // ---- step 2: images
  const imgGrid = h('div', { class: 'wiz-imgs' });
  const addImages = (list) => {
    const ok = list.filter((x) => IMG_EXT.test(x.name));
    if (ok.length < list.length) toast('warn', 'Only JPG, PNG, WebP and GIF images can be added.');
    for (const file of ok) { const src = URL.createObjectURL(file); blobs.push(src); imgs.push({ file, src, name: file.name }); }
    drawImgs();
  };
  const wizImgSrc = (im) => (im?.file ? im.src : imgSrc(im?.src));
  function drawImgs() {
    fill(imgGrid, ...imgs.map((im, i) => {
      const src = wizImgSrc(im);
      return h('div', { class: 'wiz-img' + (i === 0 ? ' cover' : '') },
        src ? h('img', { src, alt: '', draggable: 'false', referrerpolicy: 'no-referrer' }) : h('div', { class: 'ph' }, icon('image')),
        i === 0 ? h('span', { class: 'wiz-cover', text: 'Cover' }) : null,
        h('div', { class: 'wiz-img-a' },
          // New images can be reordered (they are named by position). Existing ones keep their file names.
          !isEdit && i > 0 ? h('button', { type: 'button', class: 'icon-btn', title: 'Make cover', 'aria-label': 'Make cover', onclick: () => { imgs.unshift(...imgs.splice(i, 1)); drawImgs(); } }, icon('star')) : null,
          h('button', { type: 'button', class: 'icon-btn', title: 'Remove', 'aria-label': 'Remove image', onclick: () => { const [x] = imgs.splice(i, 1); if (!x.file && !x.remoteUrl) removed.images.push(x.name); drawImgs(); } }, icon('x'))));
    }));
  }
  drawImgs();
  const imagesPane = h('div', {},
    h('p', { class: 'muted small', text: isEdit ? 'Remove images or add new ones. New images are added after the existing ones.' : prefetched && imgs.length ? `Fetched ${plural(imgs.length, 'image', 'images')} from ${prefetched.store_name}. The first image is the cover; remove any you don't want or add your own.` : 'The first image is the cover shown in the grid. Images are optional.' }),
    dropZone({ accept: 'image/png,image/jpeg,image/webp,image/gif', label: 'Add images', hint: 'Click to choose, or drop images here', onFiles: addImages }),
    imgGrid);

  // ---- step 3: files
  const fileList = h('ul', { class: 'wiz-files' });
  const addFiles = (list) => {
    for (const file of list) {
      if (files.some((x) => (x.file?.name || x.name) === file.name)) { toast('info', `${file.name} is already in the list.`); continue; }
      files.push({ file, name: file.name, size: file.size });
    }
    drawFiles();
  };
  const totalNew = () => files.filter((x) => x.file).reduce((a, x) => a + x.size, 0);
  function drawFiles() {
    fill(fileList, ...(files.length ? files.map((x, i) => h('li', {},
      icon('folder'), h('span', { class: 'wf-name', text: x.name, title: x.name }),
      h('span', { class: 'muted small', text: fmtBytes(x.size) + (x.file && isEdit ? ' · new' : '') }),
      h('button', { type: 'button', class: 'icon-btn', title: 'Remove', 'aria-label': 'Remove ' + x.name, onclick: () => { const [y] = files.splice(i, 1); if (!y.file) removed.files.push(y.name); drawFiles(); } }, icon('x'))))
      : [h('li', { class: 'muted small empty', text: 'No files yet.' })]));
  }
  drawFiles();
  const filesPane = h('div', {},
    h('p', { class: 'muted small', text: prefetched ? `Files from ${prefetched.store_name} cannot be downloaded automatically. Drop your downloaded .unitypackage, .zip, or other files here (optional — you can also add them later).` : 'The files that belong to this item, like .unitypackage or .zip. They are copied into the item\'s folder in Assets, and the originals stay where they are.' }),
    dropZone({ label: 'Add files', hint: 'Click to choose, or drop files here', onFiles: addFiles }),
    fileList);

  // ---- step 4: review / progress
  const reviewPane = h('div', { class: 'wiz-review' });
  const progBar = bar(0, 0);
  const progText = h('div', { class: 'muted small', 'aria-live': 'polite' });
  function drawReview() {
    const row = (k, v) => h('div', { class: 'wr' }, h('span', { class: 'muted', text: k }), h('span', { text: v || '-' }));
    const newImgs = imgs.filter((x) => x.file).length;
    const remoteImgs = imgs.filter((x) => x.remoteUrl).length;
    const newFiles = files.filter((x) => x.file);
    const imgDetails = [];
    if (remoteImgs) imgDetails.push(`${remoteImgs} to download`);
    if (isEdit && newImgs) imgDetails.push(`${newImgs} new`);
    else if (!isEdit && remoteImgs && newImgs) imgDetails.push(`${newImgs} local`);
    if (isEdit && removed.images.length) imgDetails.push(`${removed.images.length} removed`);
    const coverSrc = imgs[0] ? wizImgSrc(imgs[0]) : null;
    fill(reviewPane,
      h('div', { class: 'wiz-sum' },
        coverSrc ? h('img', { src: coverSrc, alt: '', referrerpolicy: 'no-referrer' }) : h('div', { class: 'ph' }, icon('image')),
        h('div', { class: 'wiz-sum-t' },
          h('b', { text: f.name.trim() || '(no name)' }),
          row('Creator', f.author.trim()), row('Type', f.is_avatar ? 'Avatar' : 'Asset'),
          row('Tags', f.tags.join(', ')), row('Link', f.url.trim()), f.is_adult ? row('Adult', 'Yes') : null)),
      h('div', { class: 'wr' }, h('span', { class: 'muted', text: 'Images' }), h('span', { text: String(imgs.length) + (imgDetails.length ? ` (${imgDetails.join(', ')})` : '') })),
      h('div', { class: 'wr' }, h('span', { class: 'muted', text: 'Files' }), h('span', { text: `${files.length}` + (newFiles.length ? `, ${fmtBytes(totalNew())} to copy` : '') + (isEdit && removed.files.length ? `, ${removed.files.length} removed` : '') })),
      isEdit && (removed.images.length || removed.files.length) ? h('p', { class: 'muted small', text: 'Removed images and files go to the Recycle Bin.' }) : null,
      h('div', { class: 'wiz-prog', hidden: !busy }, progBar, progText));
  }

  function validDetails() {
    if (!f.name.trim()) { go(0, true); say('Give the item a name.', true); nameIn.focus(); return false; }
    const u = f.url.trim();
    if (u && !/^https?:\/\//i.test(u)) { go(0, true); say('The link has to start with https:// or http://', true); urlIn.focus(); return false; }
    return true;
  }
  function go(i, skipCheck) {
    if (i < 0 || i >= steps.length || busy) return;
    if (!skipCheck && i > 0 && !validDetails()) return;
    step = i;
    say('');
    fill(stepper, ...steps.map((s, k) => h('li', { class: (k === step ? 'on' : '') + (k < step ? ' done' : '') },
      h('button', { type: 'button', disabled: busy, onclick: () => go(k), 'aria-current': k === step ? 'step' : null }, h('i', { text: String(k + 1) }), h('span', { text: s })))));
    if (step === 3) drawReview();
    fill(body, [detailsPane, imagesPane, filesPane, reviewPane][step]);
    back.hidden = step === 0;
    fill(next, step < steps.length - 1 ? h('span', { text: 'Next' }) : [icon(isEdit ? 'check' : 'plus'), h('span', { text: isEdit ? 'Save changes' : 'Create item' })]);
    if (step === 0) setTimeout(() => nameIn.focus(), 30);
  }

  async function submit() {
    if (!validDetails()) return;
    busy = true; cancelled = false;
    back.disabled = next.disabled = closeBtn.disabled = true; cancel.textContent = 'Stop';
    drawReview();
    const payload = { name: f.name.trim(), author: f.author.trim(), description: f.description.trim(), tags: f.tags,
      is_avatar: f.is_avatar, is_adult: f.is_adult, url: f.url.trim(), price: f.price.trim() };
    if (f.shop_url.trim()) payload.shop_url = f.shop_url.trim();
    const pendingImgs = imgs.filter((x) => x.file || x.remoteUrl);
    const remoteTotal = imgs.filter((x) => x.remoteUrl).length;
    const newImgs = imgs.filter((x) => x.file);
    const newFiles = files.filter((x) => x.file);
    const total = newImgs.reduce((a, x) => a + x.file.size, 0) + totalNew();
    let sent = 0;
    let skippedImgs = 0;
    const status = (t, curVal = sent, maxVal = total) => { progText.textContent = t; setBar(progBar, curVal, maxVal); };
    let id = edit?.id || createdId;
    try {
      status(id ? 'Saving details...' : 'Creating the item...');
      const r = id ? await post(`/api/custom/${ipath(id)}`, payload, { quiet: true }) : await post('/api/custom', payload, { quiet: true });
      id = r.id;
      if (!isEdit) createdId = id;
      // New images are numbered after the highest imageN, removed ones included: reusing a removed
      // image's name would show the old picture from the browser cache.
      const num = (n) => +(/^image(\d+)\./i.exec(n)?.[1] || 0);
      let idx = Math.max(0, ...imgs.filter((x) => !x.file && !x.remoteUrl).map((x) => num(x.name)), ...removed.images.map(num));
      while (removed.images.length) {
        if (cancelled) throw Object.assign(new Error('Cancelled.'), { cancelled: true });
        await post(`/api/custom/${ipath(id)}/remove-file`, { kind: 'image', name: removed.images[0] }, { quiet: true });
        removed.images.shift();
      }
      while (removed.files.length) {
        if (cancelled) throw Object.assign(new Error('Cancelled.'), { cancelled: true });
        await post(`/api/custom/${ipath(id)}/remove-file`, { kind: 'file', name: removed.files[0] }, { quiet: true });
        removed.files.shift();
      }
      let remoteDone = 0;
      for (const entry of pendingImgs) {
        if (cancelled) throw Object.assign(new Error('Cancelled.'), { cancelled: true });
        const index = ++idx;
        if (entry.remoteUrl) {
          remoteDone++;
          status(`Downloading image ${remoteDone} of ${remoteTotal}...`, remoteDone - 1, remoteTotal);
          const ac = new AbortController();
          current = { abort: () => ac.abort() };
          try {
            const dl = await post(`/api/custom/${ipath(id)}/fetch-image`, { url: entry.remoteUrl, index }, { quiet: true, signal: ac.signal });
            delete entry.remoteUrl;
            entry.name = dl?.name || entry.name;
          } catch (err) {
            if (cancelled || err?.name === 'AbortError') throw Object.assign(new Error('Cancelled.'), { cancelled: true });
            skippedImgs++;
          } finally {
            current = null;
          }
          setBar(progBar, remoteDone, remoteTotal);
        } else if (entry.file) {
          const base = sent;
          const file = entry.file;
          status(`Copying ${file.name} (${fmtBytes(file.size)})...`);
          current = uploadToItem(id, 'image', file, index, (n) => { sent = base + n; setBar(progBar, sent, total); });
          const up = await current;
          delete entry.file;
          entry.name = up?.name || entry.name;
          sent = base + file.size;
        }
      }
      for (const entry of newFiles) {
        if (cancelled) throw Object.assign(new Error('Cancelled.'), { cancelled: true });
        const base = sent;
        const file = entry.file;
        status(`Copying ${file.name} (${fmtBytes(file.size)})...`);
        current = uploadToItem(id, 'file', file, null, (n) => { sent = base + n; setBar(progBar, sent, total); });
        const up = await current;
        // Arrived: from now on it counts as an existing file (a retry won't send it again).
        delete entry.file;
        entry.name = up?.name || entry.name;
        sent = base + file.size;
      }
      current = null;
      status('Finishing...');
      await post(`/api/items/${ipath(id)}/scan`, {}, { quiet: true });
      busy = false; close(true);
      if (skippedImgs) toast('warn', `Created "${payload.name}", but ${plural(skippedImgs, 'image', 'images')} could not be downloaded.`);
      else toast('success', isEdit ? 'Changes saved.' : `Created "${payload.name}".`);
      if (!isEdit && createdId && S.openId === id) { const d = await api('/api/items/' + ipath(id)).catch(() => null); if (d) setDetail(d); }
      else if (isEdit && S.openId === id) { const d = await api('/api/items/' + ipath(id)).catch(() => null); if (d) { setDetail(d); patchCard(d); } }
      else openItem(id);
    } catch (e) {
      current = null; busy = false;
      back.disabled = next.disabled = closeBtn.disabled = false; cancel.textContent = 'Cancel';
      if (id) post(`/api/items/${ipath(id)}/scan`, {}, { quiet: true }).catch(() => {});
      const partial = createdId ? ' The item exists with everything copied so far. Press the button again to copy the rest.' : '';
      say((e.cancelled ? 'Stopped.' : e.message || 'Something went wrong.') + partial, true);
      if (createdId) { cancel.textContent = 'Close'; fill(next, icon('retry'), h('span', { text: 'Continue' })); }
      drawReview();
    }
  }

  const wizTitle = isEdit ? 'Edit custom item' : prefetched ? `Add from ${prefetched.store_name}` : 'New custom item';
  const banner = prefetched
    ? h('div', { class: 'wiz-note' + (prefetched.warning ? ' warn' : '') },
      h('span', { text: prefetched.warning || `Fetched from ${prefetched.store_name}. Review details or images, then attach your downloaded files.` }),
      !prefetched.warning ? h('button', { type: 'button', class: 'btn sm', onclick: () => go(2), text: 'Attach files' }) : null)
    : null;
  const wizDlg = h('div', { class: 'dialog wiz', role: 'dialog', 'aria-modal': 'true', 'aria-label': wizTitle, tabindex: '-1' },
    h('div', { class: 'dlg-head' }, h('h3', { text: wizTitle }), closeBtn),
    banner,
    stepper, body, msg,
    h('div', { class: 'row end wiz-foot' }, cancel, h('span', { class: 'grow' }), back, next));
  layer.root = wizDlg;
  ov.append(wizDlg);
  backdropClose(ov, () => close());
  pushLayer(layer); showOv(ov);
  go(0, true);
}

const PHASES = {
  idle: 'Idle', login: 'Checking login', library: 'Reading library', gifts: 'Reading gifts', free: 'Reading free items',
  metadata: 'Fetching details', images: 'Fetching images', scan: 'Scanning files',
  relations: 'Linking items', downloads: 'Downloading', translate: 'Translating', import: 'Importing',
};
let dismissedSyncError = null;
function renderSync() {
  const s = S.status?.sync;
  const running = !!s?.running;
  el.syncBtn.classList.toggle('running', running);
  el.syncBtn.querySelector('.lbl-t').textContent = running ? 'Cancel' : 'Sync';
  el.syncBtn.querySelector('.sync-pct').textContent = running && s.total ? pct(s.done, s.total) + '%' : '';
  el.syncBtn.title = running ? 'Cancel the running sync' : 'Sync your Booth library';
  el.syncBtn.setAttribute('aria-label', running ? 'Cancel sync' : 'Sync library');
  const showErr = !running && s?.last_error && s.last_error !== dismissedSyncError;
  if (!running && !showErr) {
    el.syncStrip.classList.remove('show');
    el.syncStrip.inert = true;
    el.syncStrip._live = null;
    el.syncStrip._errKey = null;
    clearTimeout(el.syncStrip._clearT);
    el.syncStrip._clearT = setTimeout(() => { if (!el.syncStrip.classList.contains('show')) fill(el.syncStripInner); }, 260);
    return;
  }
  clearTimeout(el.syncStrip._clearT);
  el.syncStrip.classList.add('show');
  el.syncStrip.inert = false;
  el.syncStrip.classList.toggle('err', !!showErr);
  if (running) {
    el.syncStrip._errKey = null;
    let st = el.syncStrip._live;
    if (!st) {
      st = el.syncStrip._live = {
        phase: h('b', { class: 'ss-phase' }), msg: h('span', { class: 'ss-msg' }), n: h('span', { class: 'ss-n' }),
        bar: bar(0, 0),
      };
      fill(el.syncStripInner, h('div', { class: 'ss-line' }, st.phase, st.msg, st.n), st.bar);
    }
    st.phase.textContent = PHASES[s.phase] || s.phase || 'Working';
    st.msg.textContent = s.message || '';
    st.n.textContent = s.total ? `${s.done.toLocaleString()} / ${s.total.toLocaleString()}` : '';
    setBar(st.bar, s.done, s.total);
  } else {
    el.syncStrip._live = null;
    if (el.syncStrip._errKey === s.last_error) return;
    el.syncStrip._errKey = s.last_error;
    fill(el.syncStripInner, h('div', { class: 'ss-line' }, icon('alert'), h('b', { text: 'Last sync failed' }),
      h('span', { class: 'ss-msg', text: s.last_error }),
      h('button', { class: 'icon-btn sm', type: 'button', 'aria-label': 'Dismiss', onclick: () => { dismissedSyncError = s.last_error; renderSync(); } }, icon('x'))));
  }
}

function renderDlBadge() {
  const d = S.status?.downloads;
  const badge = el.dlBtn.querySelector('.badge');
  if (!d) { badge.hidden = true; return; }
  const busy = d.active + d.queued;
  const n = busy || d.failed;
  badge.hidden = !n;
  badge.textContent = n > 99 ? '99+' : String(n);
  badge.classList.toggle('red', d.failed > 0);
  badge.classList.toggle('busy', busy > 0);
  el.dlBtn.title = `${d.active} active, ${d.queued} queued, ${d.failed} failed` + (d.paused ? ' (paused)' : '');
}

function isOnboarding() {
  return !!(S.loaded && !S.items.length && !S.loadError && !isFiltered());
}
function renderBanner() {
  const s = S.status;
  let dismissed = false;
  try { dismissed = sessionStorage.getItem('bm.bannerDismissed') === '1'; } catch { /* ignore */ }
  const show = !!(s && (!s.has_cookie || s.logged_in === false) && !dismissed && !isOnboarding());
  const key = show ? (s.has_cookie ? 'expired' : 'noconn') : '';
  if (el.banner._key === key) return;
  el.banner._key = key;
  clearTimeout(el.banner._clearT);
  el.bannerWrap.classList.toggle('show', show);
  el.bannerWrap.inert = !show;
  if (!show) {
    el.banner._clearT = setTimeout(() => { if (!el.bannerWrap.classList.contains('show')) fill(el.banner); }, 260);
    return;
  }
  const msg = !s.has_cookie
    ? 'Connect your Booth account to start syncing your purchases.'
    : 'Your Booth session is no longer valid. Paste a fresh session cookie to keep syncing.';
  fill(el.banner,
    icon('alert'), h('span', { class: 'bn-msg' }, h('b', { text: !s.has_cookie ? 'Not connected. ' : 'Logged out. ' }), msg),
    h('button', { class: 'btn primary sm', type: 'button', onclick: () => openSettings('account'), text: 'Open account settings' }),
    h('button', { class: 'icon-btn sm', type: 'button', 'aria-label': 'Dismiss', onclick: () => {
      try { sessionStorage.setItem('bm.bannerDismissed', '1'); } catch { /* ignore */ }
      renderBanner();
    } }, icon('x')));
}

function renderUpdate() {
  const s = S.status;
  const u = s?.update;
  const avail = !!(u && u.available && u.tag);
  const dot = el.setBtn.querySelector('.upd-dot');
  if (dot) dot.hidden = !avail;
  el.setBtn.title = avail ? `Update available: ${u.tag}` : '';
  const tab = ST.nav?.querySelector('.set-tab[data-k="about"]');
  if (tab) tab.classList.toggle('has-upd', avail);
  if (ST.open && ST.cur === 'about') renderUpdateCard();
  let dismissed = null;
  try { dismissed = localStorage.getItem('bm.updateDismissed'); } catch { /* ignore */ }
  const show = avail && dismissed !== u.tag;
  const key = show ? `${u.tag}|${u.url || ''}|${s.version || ''}` : '';
  if (el.updateBanner._key === key) return;
  el.updateBanner._key = key;
  clearTimeout(el.updateBanner._clearT);
  el.updateBannerWrap.classList.toggle('show', show);
  el.updateBannerWrap.inert = !show;
  if (!show) {
    el.updateBanner._clearT = setTimeout(() => { if (!el.updateBannerWrap.classList.contains('show')) fill(el.updateBanner); }, 260);
    return;
  }
  const href = safeUrl(u.url) || 'https://github.com/JustBuddy/BoothManager/releases';
  fill(el.updateBanner,
    icon('download'),
    h('span', { class: 'bn-msg' },
      h('b', { text: 'Update available. ' }),
      `BoothManager ${u.tag} is out (you have ${s.version || 'this version'}).`),
    h('a', { class: 'btn primary sm', href, target: '_blank', rel: 'noopener noreferrer' }, icon('external'), h('span', { text: 'Download' })),
    h('button', { class: 'btn sm ghost', type: 'button', onclick: () => openSettings('about'), text: "What's new" }),
    h('button', { class: 'icon-btn sm', type: 'button', 'aria-label': 'Dismiss', onclick: () => {
      try { localStorage.setItem('bm.updateDismissed', u.tag); } catch { /* ignore */ }
      renderUpdate();
    } }, icon('x')));
}

function setConnected(v) {
  S.connected = v;
  el.conn.hidden = v;
  document.body.classList.toggle('offline', !v);
}

/* ============================================================ labels */
// The user's own groups. The list comes from /api/labels and live `labels` events; items carry label ids.
const L = { list: [], byId: new Map(), palette: [], _key: '' };
function setLabels(list, palette) {
  const next = Array.isArray(list) ? list : [];
  if (Array.isArray(palette) && palette.length) L.palette = palette;
  const key = JSON.stringify(next);
  if (key === L._key) return;
  L._key = key;
  L.list = next;
  L.byId = new Map(L.list.map((l) => [l.id, l]));
  // Forget filter picks for labels that were deleted.
  const picked = prefs.labels || [];
  const keep = picked.filter((v) => v === 'none' || L.byId.has(v));
  if (keep.length !== picked.length) { prefs.labels = keep; savePrefs(); loadItems(); }
  renderLabelFilter();
  refreshCardLabels();
  if (S.detail && !(M.head?.contains(document.activeElement) && document.activeElement.tagName === 'INPUT')) renderHead();
  if (ST.open && ST.cur === 'labels') renderLabelSettings();
  FP.refresh?.();
}
async function loadLabels() {
  try { const r = await api('/api/labels', { quiet: true }); setLabels(r?.labels, r?.palette); } catch { /* ignore */ }
}
const labelColor = (l) => (l && /^#[0-9a-f]{6}$/i.test(l.color) ? l.color : '#78716c');
// Black or white text, whichever reads better on the label color (WCAG relative luminance).
function labelFg(hex) {
  const n = parseInt(hex.slice(1), 16);
  const lin = (c) => { c /= 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; };
  const lum = 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
  return lum > 0.179 ? '#111' : '#fff';
}
function tint(node, l) {
  const c = labelColor(l);
  node.style.setProperty('--lc', c);
  node.style.setProperty('--lf', labelFg(c));
  return node;
}
const labelDot = (l) => tint(h('span', { class: 'ldot' }), l);
const itemLabels = (it) => (it?.labels || []).map((id) => L.byId.get(id)).filter(Boolean);
// A label pill. With onClick the name is a button; with remove it gets an x.
function labelPill(l, { onClick, remove } = {}) {
  return tint(h('span', { class: 'lpill' + (remove ? ' rm' : ''), title: l.name },
    onClick ? h('button', { type: 'button', class: 'lp-t', text: l.name, title: `Show items labeled "${l.name}"`, onclick: onClick })
      : h('span', { class: 'lp-t', text: l.name }),
    remove ? h('button', { type: 'button', class: 'lp-x', title: 'Remove label', 'aria-label': `Remove label ${l.name}`, onclick: remove }, icon('x')) : null), l);
}
function cardLabelsKey(it) {
  const ls = itemLabels(it);
  if (!ls.length) return '';
  return ls.map((l) => `${l.id}:${l.name}:${l.color}`).join('|');
}
function cardLabels(it) {
  const ls = itemLabels(it);
  if (!ls.length) return null;
  const MAX = 3;
  return h('div', { class: 'bdgs bl' }, ls.slice(0, MAX).map((l) => labelPill(l)),
    ls.length > MAX ? h('span', { class: 'lpill more', text: '+' + (ls.length - MAX) }) : null);
}
function updateCardLabels(i) {
  const c = cells[i], it = S.items[i];
  if (!c || !it) return;
  const key = cardLabelsKey(it);
  if (c._lkey === key) return;
  c._lkey = key;
  const thumb = c.querySelector('.thumb');
  if (!thumb) return;
  thumb.querySelector('.bdgs.bl')?.remove();
  const n = cardLabels(it);
  if (n) thumb.append(n);
}
function refreshCardLabels() {
  for (let i = 0; i < cells.length; i++) updateCardLabels(i);
}
const sortLabelIds = (ids) => [...new Set(ids)].filter((id) => L.byId.has(id))
  .sort((a, b) => L.byId.get(a).position - L.byId.get(b).position || a - b);
// Applies an item's new labels everywhere it is shown, without waiting for the live event.
function setItemLabels(it, ids) {
  const sorted = sortLabelIds(ids);
  it.labels = sorted;
  const i = S.indexById.get(it.id);
  if (i !== undefined) { S.items[i].labels = sorted; updateCardLabels(i); }
  if (S.detail?.id === it.id) { touchDetail(); S.detail.labels = sorted; renderHead(); }
}
async function removeLabelFrom(it, l) {
  try {
    await post('/api/labels/assign', { items: [it.id], remove: [l.id] });
    setItemLabels(it, (it.labels || []).filter((x) => x !== l.id));
  } catch { /* toasted */ }
}
function showLabel(l) {
  if (ST.open) closeSettings();
  if (DP.open) closeDownloads();
  if (S.openId !== null) { hideItem(); setUrl({ id: '' }, 'clear'); }
  prefs.labels = [l.id]; savePrefs();
  renderLabelFilter(); loadItems();
  window.scrollTo({ top: 0 });
}

/* ---------- floating panel ---------- */
// Anchored to an element or a point. Unlike .pop it can open from inside the filter popover or a dialog.
// `key` names the opener, so a button that was re-rendered while its panel was open still closes it.
const FP = { el: null, anchor: null, refresh: null, key: null, restore: undefined };
let floatDismissedAt = 0;
let ctxPoint = { x: 0, y: 0 };
function closeFloat(restoreFocus = false) {
  if (!FP.el) return;
  const { el: p, anchor } = FP;
  const back = FP.restore === undefined ? anchor : FP.restore;
  FP.el = null; FP.anchor = null; FP.refresh = null; FP.key = null; FP.restore = undefined;
  anchor?.setAttribute?.('aria-expanded', 'false');
  p.classList.add('closing');
  setTimeout(() => p.remove(), 130);
  if (restoreFocus && back?.isConnected && !back.closest?.('[inert]')) back.focus?.({ preventScroll: true });
}
// Returns false when the click on the anchor closed its own panel instead.
function openFloat(anchor, panel, { refresh, key = null, restore } = {}) {
  closeMenu();
  const same = FP.el && (FP.anchor === anchor || (key && FP.key === key));
  closeFloat();
  if (same) return false;
  panel.classList.add('fpanel');
  document.body.append(panel);
  Object.assign(FP, { el: panel, anchor, refresh, key, restore });
  placeFloat(true);
  anchor.setAttribute?.('aria-expanded', 'true');
  return true;
}
function placeFloat(first) {
  const { el: panel, anchor } = FP;
  const r = anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : { left: anchor.x, right: anchor.x, top: anchor.y, bottom: anchor.y };
  const below = innerHeight - r.bottom - 12, above = r.top - 12;
  if (first) panel.dataset.down = String(below >= 260 || below >= above);
  const avail = panel.dataset.down === 'true' ? below : above;
  panel.style.maxHeight = Math.max(140, avail) + 'px';
  if (panel.dataset.down === 'true') { panel.style.top = (r.bottom + 6) + 'px'; panel.style.bottom = ''; }
  else { panel.style.bottom = (innerHeight - r.top + 6) + 'px'; panel.style.top = ''; }
  panel.style.left = Math.max(8, Math.min(r.left, innerWidth - panel.offsetWidth - 8)) + 'px';
}
document.addEventListener('pointerdown', (e) => {
  if (!FP.el || FP.el.contains(e.target) || FP.anchor?.contains?.(e.target)) return;
  if (FP.key && e.target.closest?.('[data-fkey]')?.dataset.fkey === FP.key) return;
  floatDismissedAt = performance.now();
  closeFloat();
}, true);
// Page scrolls move the panel along with its button; one opened at the pointer (context menu) closes.
document.addEventListener('scroll', (e) => {
  if (!FP.el || FP.el.contains(e.target)) return;
  if (FP.anchor?.isConnected) placeFloat(false); else closeFloat();
}, true);
window.addEventListener('resize', closeFloat);

/* ---------- linked items popover (card pill) ---------- */
// Lists an item's linked avatars/assets. Built for items with hundreds of links: rows render in chunks
// (more on scroll), a filter box appears for longer lists, and a late or failed fetch never touches a newer panel.
const RP_CHUNK = 60;
const RP_FILTER_MIN = 8;
function relPill(it) {
  const n = it.related_count;
  const label = plural(n, 'linked item', 'linked items');
  return h('button', { type: 'button', class: 'st-rel tnum', tabindex: '-1', title: label + ' (click to list)', 'aria-label': label, 'aria-haspopup': 'dialog',
    'aria-expanded': 'false', dataset: { fkey: 'rel:' + it.id } }, icon('link'), h('span', { text: String(n) }));
}
function openRelPop(anchor, it, { keyboard = false, restore = null } = {}) {
  const key = 'rel:' + it.id;
  const count = h('span', { class: 'count-pill tnum', text: String(it.related_count || 0) });
  const search = h('input', { type: 'text', class: 'in sm', placeholder: 'Filter linked items', 'aria-label': 'Filter linked items',
    autocomplete: 'off', spellcheck: 'false', maxlength: 80, hidden: true });
  const list = h('div', { class: 'rp-list' }, h('div', { class: 'rp-msg', role: 'status' }, h('span', { class: 'spin' }), h('span', { text: 'Loading...' })));
  const gridBtn = h('button', { type: 'button', class: 'btn ghost sm', hidden: true, onclick: () => { closeFloat(); searchFor('rel:' + it.id); } },
    icon('filter'), h('span', { text: 'Show in grid' }));
  const panel = h('div', { class: 'relpop', role: 'dialog', tabindex: '-1', 'aria-label': `Items linked to ${itemName(it)}` },
    h('div', { class: 'rp-head' }, h('span', { class: 'rp-title', text: 'Linked items' }), count), search, list, h('div', { class: 'lp-foot' }, gridBtn));
  if (!openFloat(anchor, panel, { key, restore: keyboard ? (restore || anchor) : null })) return;
  const live = () => FP.el === panel;
  const msg = (text) => h('div', { class: 'rp-msg', text });
  const row = (m) => {
    const b = h('button', { type: 'button', class: 'rp-row' + (m.is_adult ? ' adult' : ''), title: fullName(m),
      onclick: () => { closeFloat(); openItem(m.id); } },
      thumbImg(m.thumb_url, 'rp-th'),
      h('span', { class: 'rp-t' }, h('span', { class: 'rp-name', text: itemName(m) }), shopName(m) ? h('span', { class: 'rp-shop', text: shopName(m) }) : null));
    b.addEventListener('contextmenu', (e) => showMenu(e, itemMenu(m), { title: itemName(m), target: b }));
    return b;
  };
  let groups = [], entries = [], shown = 0, moreBtn = null;
  const rowCount = () => entries.filter((e) => e.m).length;
  function more() {
    moreBtn?.remove(); moreBtn = null;
    const frag = document.createDocumentFragment();
    let rows = 0;
    while (shown < entries.length && rows < RP_CHUNK) {
      const e = entries[shown++];
      if (e.m) { frag.append(row(e.m)); rows++; } else frag.append(h('div', { class: 'rp-sub', text: e.sub }));
    }
    list.append(frag);
    const left = entries.slice(shown).filter((e) => e.m).length;
    if (left) {
      moreBtn = h('button', { type: 'button', class: 'rp-more', text: `Show ${Math.min(RP_CHUNK, left)} more (${left.toLocaleString()} left)`,
        onclick: () => { const at = list.querySelectorAll('.rp-row').length; more(); list.querySelectorAll('.rp-row')[at]?.focus({ preventScroll: true }); } });
      list.append(moreBtn);
    }
  }
  function draw() {
    const q = search.value.trim().toLowerCase();
    const hit = (m) => !q || [itemName(m), fullName(m), shopName(m) || '', String(m.id)].some((s) => s.toLowerCase().includes(q));
    const both = groups.filter((g) => g.list.length).length > 1;
    entries = [];
    for (const g of groups) {
      const ms = g.list.filter(hit);
      if (!ms.length) continue;
      if (both) entries.push({ sub: `${g.label} · ${ms.length.toLocaleString()}` });
      for (const m of ms) entries.push({ m });
    }
    shown = 0; moreBtn = null;
    list.replaceChildren();
    list.scrollTop = 0;
    if (!rowCount()) { list.append(msg(q ? 'No linked item matches.' : 'No linked items.')); return; }
    more();
  }
  list.addEventListener('scroll', () => {
    if (moreBtn && list.scrollTop + list.clientHeight > list.scrollHeight - 160) more();
  }, { passive: true });
  search.addEventListener('input', debounce(() => { if (live()) draw(); }, 120));
  panel.addEventListener('keydown', (e) => {
    const nav = [search, ...list.querySelectorAll('.rp-row, .rp-more')].filter((x) => !x.hidden);
    const i = nav.indexOf(document.activeElement);
    let n = -1;
    if (e.key === 'ArrowDown') n = Math.min(nav.length - 1, i + 1);
    else if (e.key === 'ArrowUp') n = i <= 0 ? 0 : i - 1;
    else if ((e.key === 'Home' || e.key === 'End') && document.activeElement !== search) n = e.key === 'Home' ? 0 : nav.length - 1;
    else if (e.key === 'Enter' && document.activeElement === search) { e.preventDefault(); list.querySelector('.rp-row')?.click(); return; }
    else return;
    e.preventDefault();
    nav[n]?.focus({ preventScroll: false });
  });
  const ctl = new AbortController();
  const stop = new MutationObserver(() => { if (!panel.isConnected) { ctl.abort(); stop.disconnect(); } });
  stop.observe(document.body, { childList: true });
  api('/api/items/' + ipath(it.id), { quiet: true, signal: ctl.signal }).then((d) => {
    if (!live()) return;
    const byName = (a, b) => itemName(a).localeCompare(itemName(b), undefined, { sensitivity: 'base', numeric: true });
    groups = [{ label: 'Avatars', list: [...(d?.avatars || [])].sort(byName) }, { label: 'Assets', list: [...(d?.assets || [])].sort(byName) }];
    const total = groups[0].list.length + groups[1].list.length;
    count.textContent = total.toLocaleString();
    // The card's count can lag behind (linked elsewhere, item hidden since): correct it in place.
    if (total !== it.related_count) {
      it.related_count = total;
      const pill = anchor.classList?.contains('st-rel') ? anchor : null;
      if (pill && total) { pill.lastChild.textContent = String(total); pill.setAttribute('aria-label', plural(total, 'linked item', 'linked items')); }
    }
    search.hidden = total < RP_FILTER_MIN;
    gridBtn.hidden = !total;
    draw();
    placeFloat(false);
    if (!search.hidden && !keyboard) search.focus({ preventScroll: true });
    else if (keyboard) (search.hidden ? list.querySelector('.rp-row') : search)?.focus({ preventScroll: true });
  }, (err) => {
    if (!live() || err?.name === 'AbortError') return;
    list.replaceChildren(msg('Could not load linked items.'));
  });
  if (keyboard) panel.focus({ preventScroll: true });
}

/* ---------- label picker ---------- */
// Checkbox list of labels for one or more items. Every click applies at once.
function openLabelPicker(anchor, items, key = null) {
  items = items.filter(Boolean);
  if (!items.length) return;
  const search = h('input', { type: 'text', class: 'in sm', maxlength: 40, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Find or create a label',
    placeholder: L.list.length ? 'Find or create a label' : 'Name your first label' });
  const list = h('div', { class: 'lp-list', role: 'menu' });
  const head = items.length > 1 ? h('div', { class: 'ctx-title', text: `Labels for ${plural(items.length, 'item', 'items')}` }) : null;
  const panel = h('div', { class: 'lpick' }, head, search, list,
    h('div', { class: 'lp-foot' }, h('button', { type: 'button', class: 'btn ghost sm', text: 'Manage labels', onclick: () => { closeFloat(); openSettings('labels'); } })));
  let busy = false;
  const query = () => search.value.trim().replace(/\s+/g, ' ');
  const state = (l) => {
    const n = items.filter((it) => (it.labels || []).includes(l.id)).length;
    return n === 0 ? 'none' : n === items.length ? 'all' : 'some';
  };
  const shown = () => { const q = query().toLowerCase(); return L.list.filter((l) => !q || l.name.toLowerCase().includes(q)); };
  function draw() {
    const scrollTop = list.scrollTop;
    const activeLid = list.contains(document.activeElement) ? document.activeElement.dataset?.lid : null;
    const q = query();
    const exact = L.list.some((l) => l.name.toLowerCase() === q.toLowerCase());
    const ls = shown();
    search.placeholder = L.list.length ? 'Find or create a label' : 'Name your first label';
    fill(list,
      ls.map((l) => {
        const st = state(l);
        return h('button', { type: 'button', class: 'lp-row', role: 'menuitemcheckbox', 'aria-checked': st === 'all' ? 'true' : st === 'some' ? 'mixed' : 'false',
          dataset: { lid: String(l.id) }, onclick: () => toggle(l) },
        h('span', { class: 'cbx ' + st }, st === 'all' ? icon('check') : st === 'some' ? icon('minus') : null), labelDot(l), h('span', { class: 'lp-n', text: l.name }));
      }),
      q && !exact ? h('button', { type: 'button', class: 'lp-row create', role: 'menuitem', onclick: () => create(q) }, icon('plus'), h('span', { class: 'lp-n' }, 'Create ', h('b', { text: q }))) : null,
      !L.list.length && !q ? h('p', { class: 'muted small lp-empty', text: 'No labels yet. Type a name to create one.' }) : null);
    list.scrollTop = scrollTop;
    if (activeLid) list.querySelector(`.lp-row[data-lid="${activeLid}"]`)?.focus({ preventScroll: true });
  }
  async function toggle(l) {
    if (busy) return;
    busy = true;
    const add = state(l) !== 'all';
    try {
      await post('/api/labels/assign', { items: items.map((it) => it.id), [add ? 'add' : 'remove']: [l.id] });
      for (const it of items) setItemLabels(it, add ? [...(it.labels || []), l.id] : (it.labels || []).filter((x) => x !== l.id));
    } catch { /* toasted */ }
    busy = false;
    if (FP.el === panel) draw();
  }
  async function create(name) {
    if (busy) return;
    busy = true;
    try {
      const r = await post('/api/labels', { name, items: items.map((it) => it.id) });
      search.value = '';
      if (r?.label) {
        for (const it of items) it.labels = [...new Set([...(it.labels || []), r.label.id])];
        setLabels([...L.list.filter((x) => x.id !== r.label.id), r.label]);
        for (const it of items) setItemLabels(it, it.labels);
      } else if (FP.el === panel) draw();
    } catch { /* toasted */ }
    busy = false;
    if (FP.el === panel) search.focus();
  }
  search.addEventListener('input', draw);
  search.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); list.querySelector('.lp-row')?.focus(); return; }
    if (e.key !== 'Enter') return;
    e.preventDefault();
    const q = query();
    const ls = shown();
    const exact = L.list.find((l) => l.name.toLowerCase() === q.toLowerCase());
    if (exact) toggle(exact);
    else if (q) create(q);
    else if (ls.length === 1) toggle(ls[0]);
  });
  list.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const rows = [...list.querySelectorAll('.lp-row')];
    const i = rows.indexOf(document.activeElement);
    if (e.key === 'ArrowUp' && i <= 0) { search.focus(); return; }
    rows[Math.min(rows.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1))]?.focus();
  });
  draw();
  if (openFloat(anchor, panel, { refresh: draw, key })) setTimeout(() => search.focus(), 0);
}

/* ---------- multi-select in the grid ---------- */
// Ctrl+click toggles a card, Shift+click selects a range. While anything is selected a plain click toggles too.
const SEL = new Set();
let selAnchor = -1;
const selBar = h('div', { class: 'selbar', role: 'toolbar', 'aria-label': 'Selected items', inert: true });
document.body.append(selBar);
function setPicked(i, on) {
  const it = S.items[i];
  if (!it) return;
  if (on) SEL.add(it.id); else SEL.delete(it.id);
  cells[i]?.classList.toggle('picked', on);
}
function pickRange(a, b) {
  for (let i = Math.min(a, b); i <= Math.max(a, b); i++) setPicked(i, true);
}
function clearPicked() {
  SEL.clear(); selAnchor = -1;
  for (const c of el.grid.querySelectorAll('.cell.picked')) c.classList.remove('picked');
  renderSelBar();
}
function pickAll() {
  S.items.forEach((_, i) => setPicked(i, true));
  renderSelBar();
}
const pickedItems = () => S.items.filter((x) => SEL.has(x.id));
async function bulkFavorite(items, fav) {
  const todo = items.filter((it) => !!it.favorite !== fav);
  if (!todo.length) return;
  let ok = 0, fail = 0;
  for (let i = 0; i < todo.length; i += 8) {
    await Promise.all(todo.slice(i, i + 8).map((it) => post('/api/items/' + ipath(it.id), { favorite: fav }, { quiet: true })
      .then((r) => { ok++; patchCard(r); })
      .catch(() => { fail++; })));
  }
  if (fail && !ok) toast('error', `Could not update ${plural(fail, 'item', 'items')}.`);
  else if (fail) toast('warn', `${fav ? 'Added' : 'Removed'} ${plural(ok, 'item', 'items')}, ${fail} failed.`);
  else toast('success', fav ? `Added ${plural(ok, 'item', 'items')} to favorites.` : `Removed ${plural(ok, 'item', 'items')} from favorites.`);
}
async function bulkHidden(items, hidden) {
  const todo = items.filter((it) => !!it.hidden !== hidden);
  if (!todo.length) return;
  const done = [];
  let fail = 0;
  for (let i = 0; i < todo.length; i += 8) {
    await Promise.all(todo.slice(i, i + 8).map((it) => post('/api/items/' + ipath(it.id), { hidden }, { quiet: true })
      .then((r) => { it.hidden = hidden; done.push(r || it); })
      .catch(() => { fail++; })));
  }
  for (const it of done) SEL.delete(it.id);
  renderSelBar();
  loadItems({ silent: true });
  if (fail && !done.length) { toast('error', `Could not ${hidden ? 'hide' : 'unhide'} ${plural(fail, 'item', 'items')}.`); return; }
  const undo = hidden && done.length ? { label: 'Undo', run: () => bulkHidden(done, false) } : null;
  if (fail) toast('warn', `${hidden ? 'Hid' : 'Unhid'} ${plural(done.length, 'item', 'items')}, ${fail} failed.`, undo);
  else toast('success', hidden ? `Hid ${plural(done.length, 'item', 'items')}. Switch Status to Hidden to see them.` : `Unhid ${plural(done.length, 'item', 'items')}.`, undo);
}
function selMenu() {
  const items = pickedItems();
  return [
    { label: 'Labels...', icon: 'tag', run: () => openLabelPicker(ctxPoint, items) },
    items.some((it) => !it.favorite) && { label: 'Add to favorites', icon: 'star', run: () => bulkFavorite(items, true) },
    items.some((it) => it.favorite) && { label: 'Remove from favorites', icon: 'star', run: () => bulkFavorite(items, false) },
    items.some((it) => !it.hidden) && { label: 'Hide', icon: 'eyeOff', run: () => bulkHidden(items, true) },
    items.some((it) => it.hidden) && { label: 'Unhide', icon: 'eye', run: () => bulkHidden(items, false) },
    '-',
    SEL.size < S.items.length && { label: 'Select all', icon: 'check', run: pickAll },
    { label: 'Clear selection', icon: 'x', run: clearPicked },
  ];
}
const selCount = h('b', { class: 'tnum' });
const selLblBtn = h('button', { type: 'button', class: 'btn sm', 'aria-haspopup': 'true', 'aria-expanded': 'false', dataset: { fkey: 'sel-labels' }, onclick: (e) => openLabelPicker(e.currentTarget, pickedItems(), 'sel-labels') },
  icon('tag'), h('span', { text: 'Labels' }));
const selMoreBtn = h('button', { type: 'button', class: 'btn sm ghost', title: 'More actions', 'aria-haspopup': 'menu', onclick: (e) => {
  const r = e.currentTarget.getBoundingClientRect();
  showMenu({ preventDefault() {}, stopPropagation() {}, clientX: r.left, clientY: r.top - 4, target: e.currentTarget }, selMenu(), { title: `${SEL.size} selected` });
} }, h('span', { text: 'More' }), icon('chevD'));
const selAllBtn = h('button', { type: 'button', class: 'btn sm ghost', text: 'Select all', onclick: pickAll });
const selClearBtn = h('button', { type: 'button', class: 'icon-btn sm', title: 'Clear selection (Esc)', 'aria-label': 'Clear selection', onclick: clearPicked }, icon('x'));
selBar.append(selCount, selLblBtn, selMoreBtn, selAllBtn, selClearBtn);
function renderSelBar() {
  const n = SEL.size;
  document.body.classList.toggle('picking', n > 0);
  selBar.classList.toggle('show', n > 0);
  selBar.inert = !n;
  if (!n) { if (FP.key === 'sel-labels') closeFloat(); return; }
  selCount.textContent = `${n.toLocaleString()} selected`;
  selAllBtn.hidden = !(n < S.items.length);
  if (FP.el && FP.key === 'sel-labels') placeFloat(false);
}

/* ---------- label filter (filter bar) ---------- */
const btnLabels = h('button', { type: 'button', class: 'sel lf-btn', 'aria-haspopup': 'true', 'aria-expanded': 'false', 'aria-label': 'Filter by label',
  onclick: (e) => openLabelFilter(e.currentTarget) });
function renderLabelFilter() {
  const picked = prefs.labels || [];
  const one = picked.length === 1 ? picked[0] : null;
  let kids;
  if (!picked.length) kids = [h('span', { class: 'lf-t', text: 'Any' })];
  else if (one === 'none') kids = [h('span', { class: 'ldot none' }), h('span', { class: 'lf-t', text: 'No label' })];
  else if (one != null) { const l = L.byId.get(one); kids = [l ? labelDot(l) : null, h('span', { class: 'lf-t', text: l ? l.name : '1 label' })]; }
  else kids = [h('span', { class: 'lf-t', text: `${picked.length} labels · ${prefs.labelMode === 'all' ? 'all' : 'any'}` })];
  fill(btnLabels, kids, icon('chevD'));
  btnLabels.classList.toggle('on', picked.length > 0);
}
function setLabelFilter(list, mode) {
  prefs.labels = list;
  if (mode) prefs.labelMode = mode;
  savePrefs(); renderLabelFilter(); loadItems();
}
function openLabelFilter(anchor) {
  const panel = h('div', { class: 'lpick lfilt' });
  function draw() {
    const prevList = panel.querySelector('.lp-list');
    const scrollTop = prevList ? prevList.scrollTop : 0;
    const activeKey = panel.contains(document.activeElement) ? document.activeElement.dataset?.lkey : null;
    const picked = new Set(prefs.labels || []);
    const row = (key, name, dot, count) => h('button', { type: 'button', class: 'lp-row', role: 'menuitemcheckbox', 'aria-checked': String(picked.has(key)),
      dataset: { lkey: String(key) }, onclick: () => { if (picked.has(key)) picked.delete(key); else picked.add(key); setLabelFilter([...picked]); draw(); } },
    h('span', { class: 'cbx' + (picked.has(key) ? ' all' : '') }, picked.has(key) ? icon('check') : null), dot, h('span', { class: 'lp-n', text: name }),
    count != null ? h('span', { class: 'lp-c tnum', text: count.toLocaleString() }) : null);
    const mode = (v, t) => h('button', { type: 'button', class: 'seg-b' + (prefs.labelMode === v || (v === 'any' && prefs.labelMode !== 'all') ? ' on' : ''),
      onclick: () => { setLabelFilter([...picked], v); draw(); } }, h('span', { text: t }));
    const listEl = h('div', { class: 'lp-list', role: 'menu' }, L.list.map((l) => row(l.id, l.name, labelDot(l), l.count)), row('none', 'No label', h('span', { class: 'ldot none' }), null));
    listEl.addEventListener('keydown', (e) => {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      e.preventDefault();
      const rows = [...listEl.querySelectorAll('.lp-row')];
      const i = rows.indexOf(document.activeElement);
      rows[(i + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length]?.focus();
    });
    fill(panel,
      L.list.length ? null : h('p', { class: 'muted small lp-empty', text: 'No labels yet. Right-click items or open an item to label it.' }),
      listEl,
      picked.size > 1 && !picked.has('none') ? h('div', { class: 'lp-mode' }, h('span', { class: 'muted small', text: 'Show items with' }),
        h('div', { class: 'seg' }, mode('any', 'Any of these'), mode('all', 'All of these'))) : null,
      h('div', { class: 'lp-foot' },
        h('button', { type: 'button', class: 'btn ghost sm', text: 'Manage labels', onclick: () => { closeFloat(); closePop(); openSettings('labels'); } }),
        picked.size ? h('button', { type: 'button', class: 'btn ghost sm', text: 'Clear', onclick: () => { setLabelFilter([]); draw(); } }) : null));
    listEl.scrollTop = scrollTop;
    if (activeKey) panel.querySelector(`.lp-row[data-lkey="${activeKey}"]`)?.focus({ preventScroll: true });
  }
  draw();
  if (openFloat(anchor, panel, { refresh: draw })) setTimeout(() => panel.querySelector('.lp-row')?.focus({ preventScroll: true }), 0);
}

/* ============================================================ filter bar */
function segmented(label, opts, key, onChange) {
  const wrap = h('div', { class: 'seg', role: 'group', 'aria-label': label });
  const btns = {};
  for (const [v, l] of opts) {
    btns[v] = h('button', { type: 'button', class: 'seg-b', onclick: () => { if (prefs[key] === v) return; prefs[key] = v; savePrefs(); sync(); onChange(v); } },
      h('span', { text: l }), h('span', { class: 'cnt' }));
    wrap.append(btns[v]);
  }
  function sync() { for (const [v, b] of Object.entries(btns)) { b.classList.toggle('on', v === prefs[key]); b.setAttribute('aria-pressed', String(v === prefs[key])); } }
  sync();
  wrap.btns = btns;
  return wrap;
}
const segType = segmented('Type', [['all', 'All'], ['avatar', 'Avatars'], ['asset', 'Assets']], 'type', () => loadItems());
const segStatus = segmented('Status', [['all', 'All'], ['downloaded', 'Downloaded'], ['not_downloaded', 'Not downloaded'],
  ['updates', 'Updates'], ['favorites', 'Favorites'], ['delisted', 'Delisted'], ['custom', 'Custom'], ['hidden', 'Hidden']], 'status', () => loadItems());
const segAdult = segmented('Adult content', [['show', 'Show'], ['hide', 'Hide'], ['only', 'Only']], 'adult', () => loadItems());
const SORTS = [['library', 'Purchase order'], ['added', 'Date added'], ['name', 'Name'], ['published', 'Published'],
  ['size', 'Size'], ['price', 'Price'], ['wishes', 'Wishes'], ['id', 'ID'], ['shop', 'Shop'], ['label', 'Label']];
const selSort = h('select', { class: 'sel', 'aria-label': 'Sort by', onchange: () => { prefs.sort = selSort.value; savePrefs(); loadItems(); } },
  SORTS.map(([v, l]) => h('option', { value: v, text: l })));
selSort.value = prefs.sort;
const btnOrder = h('button', { type: 'button', class: 'icon-btn bordered', onclick: () => {
  prefs.order = prefs.order === 'desc' ? 'asc' : 'desc'; savePrefs(); syncOrder(); loadItems();
} }, icon('arrow'));
function syncOrder() {
  btnOrder.classList.toggle('asc', prefs.order === 'asc');
  btnOrder.title = prefs.order === 'asc' ? 'Ascending' : 'Descending';
  btnOrder.setAttribute('aria-label', btnOrder.title + ' (toggle)');
}
syncOrder();
const savePrefsDebounced = debounce(savePrefs, 250);
let sizeRaf = 0;
function applySize(val, persist = true) {
  prefs.size = val;
  sizeRange.value = String(val);
  sizeOut.textContent = val + 'px';
  const isDef = val === DEFAULT_PREFS.size;
  sizeOut.classList.toggle('dirty', !isDef);
  sizeOut.title = isDef ? `Default card size (${DEFAULT_PREFS.size}px)` : `Reset card size to ${DEFAULT_PREFS.size}px`;
  sizeOut.setAttribute('aria-label', sizeOut.title);
  if (!sizeRaf) sizeRaf = requestAnimationFrame(() => { sizeRaf = 0; el.grid.style.setProperty('--card-size', prefs.size + 'px'); });
  if (persist) savePrefs();
}
const sizeOut = h('button', { type: 'button', class: 'size-reset muted small tnum', text: prefs.size + 'px',
  onclick: () => applySize(DEFAULT_PREFS.size, true) });
const sizeRange = h('input', { type: 'range', min: 160, max: 400, step: 10, value: prefs.size, 'aria-label': 'Card size',
  oninput: () => {
    prefs.size = +sizeRange.value;
    sizeOut.textContent = prefs.size + 'px';
    const isDef = prefs.size === DEFAULT_PREFS.size;
    sizeOut.classList.toggle('dirty', !isDef);
    sizeOut.title = isDef ? `Default card size (${DEFAULT_PREFS.size}px)` : `Reset card size to ${DEFAULT_PREFS.size}px`;
    sizeOut.setAttribute('aria-label', sizeOut.title);
    if (!sizeRaf) sizeRaf = requestAnimationFrame(() => { sizeRaf = 0; el.grid.style.setProperty('--card-size', prefs.size + 'px'); });
    savePrefsDebounced();
  },
  onchange: () => savePrefs() });
applySize(prefs.size, false);
function setEnglish(v) {
  prefs.english = !!v;
  savePrefs();
  refreshNames();
}
// Result count lives inside the search box; the input's right padding follows its width.
const countEl = $('#qCount');
{
  const tail = $('#qTail');
  new ResizeObserver(() => { el.q.style.paddingRight = (tail.offsetWidth + 14) + 'px'; }).observe(tail);
}
function resetFilters(clearSearch = false) {
  Object.assign(prefs, { type: 'all', status: 'all', adult: 'show', labels: [] });
  savePrefs(); renderLabelFilter();
  for (const sg of [segType, segStatus, segAdult]) sg.querySelectorAll('.seg-b').forEach((b) => { b.classList.remove('on'); b.setAttribute('aria-pressed', 'false'); });
  for (const b of [segType.btns.all, segStatus.btns.all, segAdult.btns.show]) { b.classList.add('on'); b.setAttribute('aria-pressed', 'true'); }
  if (clearSearch) setQuery('');
  else loadItems();
}
const filtResetBtn = h('button', { type: 'button', class: 'btn sm ghost filt-reset', text: 'Reset filters', hidden: true, onclick: () => resetFilters(false) });
const countWrap = h('div', { class: 'count-wrap' }, filtResetBtn);
const fgroup = (label, ...kids) => h('div', { class: 'fg' }, h('span', { class: 'lbl', text: label }), h('div', { class: 'fg-c' }, kids));
el.filters.append(
  fgroup('Type', segType), fgroup('Status', segStatus), fgroup('Labels', btnLabels), fgroup('Adult', segAdult),
  fgroup('Sort', selSort, btnOrder), fgroup('Size', sizeRange, sizeOut), countWrap);
renderLabelFilter();

// Filters stay reachable after scrolling: once they leave the screen, a header button shows
// them in a popover. A placeholder keeps the page from jumping while they are borrowed.
const filtersHome = h('div', { class: 'filters-home' });
el.filters.replaceWith(filtersHome);
filtersHome.append(el.filters);
const filtersOut = () => el.filters.parentNode === el.filtPop;
let filtersAbove = false;
function setFiltBtn(show) {
  el.filtSlot.classList.toggle('show', show);
  el.filtSlot.inert = !show;
}
let draggingSize = false;
sizeRange.addEventListener('pointerdown', () => { draggingSize = true; });
const endSizeDrag = () => {
  if (!draggingSize) return;
  draggingSize = false;
  if (filtersOut() && !filtersAbove) {
    if (FP.el && el.filters.contains(FP.anchor)) closeFloat();
    closePop();
  }
};
window.addEventListener('pointerup', endSizeDrag);
window.addEventListener('pointercancel', endSizeDrag);
el.filtBtn.addEventListener('click', () => {
  if (filtersOut()) { closePop(); return; }
  filtersHome.style.height = filtersHome.getBoundingClientRect().height + 'px';
  el.filtPop.append(el.filters);
  togglePop(el.filtPop, el.filtBtn, () => {
    const active = el.filters.contains(document.activeElement) ? document.activeElement : null;
    filtersHome.append(el.filters);
    filtersHome.style.height = '';
    if (active?.isConnected) active.focus({ preventScroll: true });
    setFiltBtn(filtersAbove && !filtersHome.hidden);
  });
});
new IntersectionObserver(([e]) => {
  filtersAbove = !filtersHome.hidden && !e.isIntersecting && e.boundingClientRect.top < 100;
  if (filtersOut()) {
    if (!filtersAbove && !draggingSize) {
      if (FP.el && el.filters.contains(FP.anchor)) closeFloat();
      closePop();
    }
  } else {
    setFiltBtn(filtersAbove);
  }
}, { rootMargin: '-90px 0px 0px 0px' }).observe(filtersHome);
function updateFiltBadge() {
  const n = (prefs.type !== 'all') + (prefs.status !== 'all') + (prefs.adult !== 'show') + (prefs.labels?.length > 0);
  const b = el.filtBtn.querySelector('.badge');
  b.hidden = !n; b.textContent = String(n);
  el.filtBtn.classList.toggle('on', !!n);
  filtResetBtn.hidden = !n;
}

function updateFilterCounts() {
  const c = S.status?.counts;
  const set = (b, n) => { b.querySelector('.cnt').textContent = n ? ` (${n.toLocaleString()})` : ''; };
  set(segStatus.btns.updates, c?.updates);
  set(segStatus.btns.not_downloaded, c?.not_downloaded);
  set(segStatus.btns.hidden, c?.hidden);
  segStatus.btns.updates.classList.toggle('hot', !!c?.updates);
}
function updateCount() {
  countEl.textContent = !S.loaded ? 'Loading...' : S.loadError ? '' : plural(S.total, 'item', 'items');
}

/* ============================================================ grid */
const cells = [];
let renderToken = 0;
function loadThumbImg(img) {
  if (img.getAttribute('src')) return;
  io.unobserve(img);
  img.addEventListener('load', () => img.classList.add('loaded'), { once: true });
  img.addEventListener('error', () => { img.parentElement?.querySelector('.blur-veil')?.remove(); img.replaceWith(placeholder()); }, { once: true });
  img.src = img.dataset.src;
  if (img.complete && img.naturalWidth > 0) img.classList.add('loaded', 'instant');
  if (prefs.adultBlur) {
    const veilImg = img.parentElement?.querySelector('.th-blur');
    if (veilImg && !veilImg.getAttribute('src')) veilImg.src = img.dataset.src;
  }
}
const io = new IntersectionObserver((entries) => {
  for (const e of entries) {
    if (!e.isIntersecting) continue;
    loadThumbImg(e.target);
  }
}, { rootMargin: '600px 0px' });

function badge(cls, kids, title) { return h('span', { class: 'bdg ' + cls, title }, kids); }
function cardThumb(it) {
  const thumb = h('div', { class: 'thumb' });
  const src = imgSrc(it.thumb_url);
  if (src) {
    const img = h('img', { class: 'th', alt: '', decoding: 'async', draggable: 'false', dataset: { src } });
    thumb.append(img); io.observe(img);
    if (it.is_adult) {
      thumb.append(h('div', { class: 'blur-veil', 'aria-hidden': 'true' },
        h('img', { class: 'th-blur', alt: '', decoding: 'async', draggable: 'false', dataset: { src } })));
    }
  } else thumb.append(placeholder());
  const tl = h('div', { class: 'bdgs tl' });
  const tr = h('div', { class: 'bdgs tr' });
  if (it.dl_state === 'complete') tl.append(badge('ok', icon('check'), 'Downloaded'));
  else if (it.dl_state === 'partial') tl.append(badge('part', 'PARTIAL', 'Partially downloaded'));
  else if (it.dl_state === 'downloading') tl.append(badge('busy', h('span', { class: 'spin' }), 'Downloading'));
  if (it.has_update) tl.append(badge('upd', 'UPDATE', 'A new file is available'));
  if (it.favorite) tr.append(badge('fav', icon('star'), 'Favorite'));
  if (it.delisted) tr.append(badge('del', 'DELISTED', 'No longer available on Booth'));
  if (it.folder_missing) tr.append(badge('del', 'MISSING', 'Its folder is missing from Assets. Hidden until the folder is back.'));
  if (it.is_adult) tr.append(badge('adult', '18+', 'Adult content'));
  add(thumb, [tl, tr, h('span', { class: 'pick', 'aria-hidden': 'true' }, icon('check')), cardLabels(it)]);
  return thumb;
}
function makeCell(it, idx) {
  if (idx === 0 && it.pinned) return heroCell(it, idx);
  const thumb = cardThumb(it);

  const files = it.dl_state === 'no_files' || !it.file_count ? 'No files'
    : (it.size_bytes > 0 ? fmtBytes(it.size_bytes) + ' · ' : '') + plural(it.file_count, 'file', 'files');
  const name = itemName(it);
  const shop = shopName(it);
  const rels = it.related_count > 0 ? plural(it.related_count, 'linked item', 'linked items') : '';
  const a11y = [name, shop, files, rels, it.favorite ? 'Favorite' : '', it.has_update ? 'Update available' : '', it.is_adult ? '18+' : ''].filter(Boolean).join(', ');
  const card = h('article', { class: 'card', title: fullName(it) },
    thumb,
    h('div', { class: 'meta' },
      h('div', { class: 'name', text: name }),
      h('div', { class: 'shop', text: shop || '\u00a0' }),
      h('div', { class: 'stat' },
        h('span', { class: 'st-files', text: files }),
        rels ? relPill(it) : null)));
  const li = h('li', { class: 'cell' + (it.is_adult ? ' adult' : '') + (SEL.has(it.id) ? ' picked' : ''), tabindex: idx === 0 ? '0' : '-1', role: 'button', 'aria-label': a11y, dataset: { idx, id: it.id } }, card);
  li._lkey = cardLabelsKey(it);
  li._item = it;
  const ac = validAccent(it.accent);
  if (ac) li.style.setProperty('--accent', ac);
  return li;
}
/* ---------- avatar banner (search hit) ---------- */
// A search for an avatar's name puts it first (`pinned`); index 0 then renders as a full-row banner instead of a card.
// It is still a grid cell, so click, selection, context menu, keyboard and live patching work unchanged.
const heroCache = new Map(); // id -> { at, data, p }: detail for the linked-items strip
function heroDetail(id) {
  const c = heroCache.get(id);
  if (c && performance.now() - c.at < 60000) return c;
  const e = { at: performance.now(), data: null, p: null };
  e.p = api('/api/items/' + ipath(id), { quiet: true }).then((d) => { e.data = d; return d; }, () => { heroCache.delete(id); return null; });
  heroCache.set(id, e);
  if (heroCache.size > 20) heroCache.delete(heroCache.keys().next().value);
  return e;
}
function heroStrip(it) {
  const none = () => h('div', { class: 'hero-empty' }, icon('link'), h('span', { text: 'No linked items yet. Open the avatar to link outfits and accessories.' }));
  if (!(it.related_count > 0)) return none();
  const strip = h('div', { class: 'hero-strip', 'aria-label': 'Linked items' });
  const tile = (m) => {
    const b = h('button', { type: 'button', class: 'hero-tile' + (m.is_adult ? ' adult' : ''), title: itemName(m), 'aria-label': itemName(m),
      onclick: () => openItem(m.id) }, thumbImg(m.thumb_url, 'hero-tile-th'));
    b.addEventListener('contextmenu', (e) => showMenu(e, itemMenu(m), { title: itemName(m), target: b }));
    return b;
  };
  let list = null;
  const draw = () => {
    if (!list || !strip.isConnected) return;
    const w = strip.clientWidth;
    if (!w) return;
    const fit = Math.max(1, Math.floor((w + 6) / 54));
    const show = list.length > fit ? fit - 1 : list.length;
    const more = list.length - show;
    const key = show + '|' + list.length;
    if (strip._key === key) return;
    strip._key = key;
    fill(strip, list.slice(0, show).map(tile),
      more > 0 ? h('button', { type: 'button', class: 'hero-tile hero-more tnum', title: 'Show all linked items', text: '+' + more.toLocaleString(),
        onclick: () => searchFor('rel:' + it.id) }) : null);
  };
  const set = (d) => {
    if (!d) return;
    // Newest purchases first (library_order 0 = newest), then the rest by name.
    const ord = (m) => (m.library_order ?? Infinity);
    list = [...(d.assets || []), ...(d.avatars || [])]
      .sort((a, b) => ord(a) - ord(b) || itemName(a).localeCompare(itemName(b), undefined, { sensitivity: 'base', numeric: true }));
    if (!list.length) { strip.replaceWith(none()); return; }
    strip._key = null;
    draw();
  };
  const c = heroDetail(it.id);
  if (c.data) queueMicrotask(() => set(c.data)); else c.p.then(set);
  new ResizeObserver(draw).observe(strip);
  return strip;
}
// The banner paints text and borders in the cover's accent, so very dark (or washed-out) accents are lifted to stay readable.
function heroAccent(hex) {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex || '');
  if (!m) return null;
  const n = parseInt(m[1], 16);
  const r = (n >> 16) / 255, g = ((n >> 8) & 255) / 255, b = (n & 255) / 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b), l = (max + min) / 2, d = max - min;
  let hue = 0, sat = 0;
  if (d) {
    sat = d / (1 - Math.abs(2 * l - 1));
    hue = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    hue = (hue * 60 + 360) % 360;
  }
  return `hsl(${Math.round(hue)} ${Math.round(Math.min(sat, 0.85) * 100)}% ${Math.round(Math.min(Math.max(l, 0.66), 0.86) * 100)}%)`;
}
function heroCell(it, idx) {
  const name = itemName(it), shop = shopName(it);
  const other = prefs.english ? it.name : (it.name_en ? enTitle(it.name, it.name_en) : null);
  const subs = [...new Set([fullName(it), other])].filter((t) => t && t !== name);
  const chip = (ic, text, cls = '', title = '') => h('span', { class: 'hero-chip' + (cls ? ' ' + cls : ''), title }, ic ? icon(ic) : null, h('span', { text }));
  const size = it.size_bytes > 0 ? fmtBytes(it.size_bytes) : '';
  const chips = [];
  if (it.related_count > 0) chips.push(chip('link', plural(it.related_count, 'linked item', 'linked items'), 'acc'));
  if (it.dl_state === 'complete') chips.push(chip('check', ['Downloaded', size].filter(Boolean).join(' · '), 'ok'));
  else if (it.dl_state === 'partial') chips.push(chip('download', 'Partly downloaded', 'warn'));
  else if (it.dl_state === 'downloading') chips.push(chip('download', 'Downloading...', 'acc'));
  else if (it.file_count > 0) chips.push(chip('download', [plural(it.file_count, 'file', 'files'), size].filter(Boolean).join(' · ')));
  else chips.push(chip(null, 'No files'));
  if (it.has_update) chips.push(chip('alert', 'Update available', 'warn'));
  if (it.price) chips.push(chip(null, /^0(\D|$)/.test(it.price.trim()) ? 'Free' : it.price));
  if (it.wish_count > 0) chips.push(chip('heart', it.wish_count.toLocaleString(), '', plural(it.wish_count, 'wish', 'wishes')));
  const pub = fmtDate(it.published_at);
  if (pub) chips.push(chip(null, pub, '', 'Published'));

  const canDl = it.file_count > 0 && (it.dl_state === 'none' || it.dl_state === 'partial');
  const act = (cls, ic, text, run, extra = {}) => h('button', { type: 'button', class: 'btn sm hero-act ' + cls, onclick: run, ...extra }, icon(ic), h('span', { text }));
  const acts = [
    act('primary', 'open', 'Open', () => openItem(it.id)),
    it.related_count > 0 && act('', 'link', 'Show linked items', () => searchFor('rel:' + it.id)),
    canDl ? act('', 'download', it.dl_state === 'partial' ? 'Download missing' : 'Download', () => itemDownload(it.id),
      S.status?.logged_in === true ? {} : { disabled: true, title: 'Connect your Booth account in Settings first.' })
      : it.dl_state === 'complete' && act('', 'folder', 'Open folder', () => post(`/api/items/${ipath(it.id)}/open`).catch(() => {})),
    act('ghost', 'chevD', 'More', (e) => { const r = e.currentTarget.getBoundingClientRect(); showMenu({ clientX: r.left, clientY: r.bottom + 4, preventDefault() {}, stopPropagation() {} }, itemMenu(it, { open: false }), { title: name, target: li }); },
      { 'aria-haspopup': 'menu' }),
  ].filter(Boolean);

  const src = imgSrc(it.thumb_url);
  const card = h('article', { class: 'card hero-card', title: fullName(it) },
    src ? h('div', { class: 'hero-bg', 'aria-hidden': 'true' }, h('img', { src, alt: '', decoding: 'async', draggable: 'false' })) : null,
    h('div', { class: 'hero-art' }, cardThumb(it)),
    h('div', { class: 'hero-body' },
      h('div', { class: 'hero-eyebrow' }, h('span', { class: 'hero-tag', text: 'Avatar' }), h('span', { class: 'hero-hint', text: 'Best match for your search' })),
      h('h2', { class: 'hero-name', text: name }),
      subs.length ? h('div', { class: 'hero-sub', text: subs.join(' / ') }) : null,
      shop ? h('div', { class: 'hero-shop' }, shopIcon(it.shop_icon, 'hero-shop-ic'), h('span', { text: shop })) : null,
      h('div', { class: 'hero-chips' }, chips),
      heroStrip(it),
      h('div', { class: 'hero-acts' }, acts)));
  const a11y = ['Best match, avatar', name, shop, it.related_count > 0 ? plural(it.related_count, 'linked item', 'linked items') : ''].filter(Boolean).join(', ');
  const li = h('li', { class: 'cell hero' + (it.is_adult ? ' adult' : '') + (SEL.has(it.id) ? ' picked' : ''), tabindex: idx === 0 ? '0' : '-1', role: 'button',
    'aria-label': a11y, dataset: { idx, id: it.id } }, card);
  li._lkey = cardLabelsKey(it);
  li._item = it;
  const ac = validAccent(it.accent);
  if (ac) li.style.setProperty('--accent', ac);
  const hac = heroAccent(ac);
  if (hac) li.style.setProperty('--hero-acc', hac);
  return li;
}
function ensureGlow(cell) {
  if (!prefs.cardGlow || cell._glow) return;
  cell._glow = true;
  const it = S.items[+cell.dataset.idx];
  const src = it && imgSrc(it.thumb_url);
  if (src) cell.prepend(h('img', { class: 'glow', src, alt: '', draggable: 'false', 'aria-hidden': 'true' }));
}
function startGif(cell) {
  if (!prefs.animGifs) return;
  const it = S.items[+cell.dataset.idx];
  const anim = it && imgSrc(it.thumb_anim_url);
  if (!anim || anim === imgSrc(it.thumb_url)) return;
  if (cell._animTimer) { clearTimeout(cell._animTimer); cell._animTimer = null; }
  if (cell._anim) {
    if (cell._anim.dataset.src === anim) {
      if (cell._anim.complete && cell._anim.naturalWidth > 0) cell._anim.classList.add('loaded');
      return;
    }
    cell._anim.remove();
    cell._anim = null;
  }
  const thumb = cell.querySelector('.thumb');
  if (!thumb) return;
  const img = h('img', { class: 'th th-anim', alt: '', decoding: 'async', draggable: 'false', dataset: { src: anim } });
  const show = () => requestAnimationFrame(() => { if (cell._anim === img && !cell._animTimer) img.classList.add('loaded'); });
  img.onload = show;
  img.onerror = () => { if (cell._anim === img) { clearTimeout(cell._animTimer); cell._animTimer = null; img.remove(); cell._anim = null; } };
  cell._anim = img;
  thumb.insertBefore(img, thumb.querySelector('.blur-veil, .bdgs'));
  img.src = anim;
  if (img.complete && img.naturalWidth > 0) show();
}
function stopGif(cell) {
  if (!cell._anim || cell._animTimer) return;
  const img = cell._anim;
  img.classList.remove('loaded');
  cell._animTimer = setTimeout(() => {
    cell._animTimer = null;
    if (cell._anim === img) { img.remove(); cell._anim = null; }
  }, 240);
}
function syncGif(cell) {
  if (!cell) return;
  if (cell.classList.contains('sel') || cell.matches(':hover')) startGif(cell);
  else stopGif(cell);
}
function replaceCell(idx) {
  // Cells are mounted in chunks: one that is not mounted yet is built from S.items when its chunk comes.
  // Writing it here would leave a hole in `cells` and shift every later card's index.
  const old = cells[idx];
  if (!old) return;
  const n = makeCell(S.items[idx], idx);
  {
    const focused = document.activeElement === old;
    n.tabIndex = old.tabIndex;
    if (old.classList.contains('sel')) n.classList.add('sel');
    if (old.classList.contains('ctx-on')) { n.classList.add('ctx-on'); if (ctxMenu?.target === old) ctxMenu.target = n; }
    // Keep an already-loaded thumbnail (and hover glow) so patching a card never blinks black.
    const oldImg = old.querySelector('img.th.loaded');
    const newImg = n.querySelector('img.th');
    if (oldImg && newImg && oldImg.dataset.src === newImg.dataset.src) {
      io.unobserve(newImg);
      oldImg.classList.add('instant');
      newImg.replaceWith(oldImg);
      const oldVeil = old.querySelector('.blur-veil');
      const newVeil = n.querySelector('.blur-veil');
      if (oldVeil && newVeil && oldVeil.querySelector('.th-blur')?.dataset.src === newImg.dataset.src) {
        newVeil.replaceWith(oldVeil);
      } else if (newVeil && prefs.adultBlur) {
        const vi = newVeil.querySelector('.th-blur');
        if (vi) vi.src = oldImg.dataset.src;
      }
    }
    const oldGlow = old.querySelector('.glow');
    if (oldGlow && oldImg && oldImg.dataset.src === imgSrc(S.items[idx]?.thumb_url)) {
      n._glow = true;
      n.prepend(oldGlow);
    }
    if (old._animTimer) { clearTimeout(old._animTimer); old._animTimer = null; old._anim?.remove(); old._anim = null; }
    const oldAnim = old._anim;
    const newAnimSrc = imgSrc(S.items[idx]?.thumb_anim_url);
    if (oldAnim && oldAnim.dataset.src === newAnimSrc) {
      const nThumb = n.querySelector('.thumb');
      if (nThumb) {
        n._anim = oldAnim;
        nThumb.insertBefore(oldAnim, nThumb.querySelector('.blur-veil, .bdgs'));
      }
    } else if ((old.matches(':hover') || n.classList.contains('sel')) && newAnimSrc) {
      startGif(n);
    }
    old.replaceWith(n);
    if (focused) n.focus({ preventScroll: true });
  }
  cells[idx] = n;
}
function refreshNames() {
  S.items.forEach((it, i) => {
    const c = cells[i]; if (!c) return;
    const n = itemName(it);
    const nameEl = c.querySelector('.name');
    if (nameEl.textContent !== n) nameEl.textContent = n;
    const full = fullName(it);
    const cardEl = c.querySelector('.card');
    if (cardEl.title !== full) cardEl.title = full;
    const sh = shopName(it) || ' ';
    const shopEl = c.querySelector('.shop');
    if (shopEl.textContent !== sh) shopEl.textContent = sh;
  });
  if (S.detail) renderHead();
}

function itemSummaryEq(a, b) {
  if (!a || !b) return false;
  const eq = (x, y) => (Array.isArray(x) || Array.isArray(y) ? JSON.stringify(x || []) === JSON.stringify(y || []) : x === y);
  for (const k of SUMMARY_KEYS) if (!eq(a[k], b[k])) return false;
  for (const k of OPTIONAL_KEYS) if (!eq(a[k], b[k])) return false;
  return true;
}

// Placeholder cards while the first page loads. On a slow drive (a network share) that takes a few
// seconds; locally they never show, because they fade in only after a short delay (see .cell.skel).
function renderSkeleton() {
  const grid = el.grid;
  const cs = getComputedStyle(grid);
  const gap = parseFloat(cs.columnGap) || 28;
  const size = parseFloat(cs.getPropertyValue('--card-size')) || 220;
  const cols = Math.max(1, Math.floor((grid.clientWidth + gap) / (size + gap)));
  const rows = Math.max(1, Math.ceil((innerHeight - grid.getBoundingClientRect().top) / (size + 80 + gap)));
  const bar = (w) => h('span', { class: 'skel-bar', style: `width:${w}%` });
  const cells = [];
  for (let i = 0; i < Math.min(cols * rows, 60); i++) {
    cells.push(h('li', { class: 'cell skel', 'aria-hidden': 'true' },
      h('div', { class: 'card' }, h('div', { class: 'thumb' }),
        h('div', { class: 'meta' },
          h('div', { class: 'name' }, bar(70 + ((i * 37) % 25))),
          h('div', { class: 'shop' }, bar(35 + ((i * 53) % 25))),
          h('div', { class: 'stat' }, bar(30))))));
  }
  grid.setAttribute('aria-busy', 'true');
  fill(grid, ...cells);
}

function renderGrid() {
  const token = ++renderToken;
  const grid = el.grid;
  grid.removeAttribute('aria-busy');
  const items = S.items;
  const nextIds = new Set(items.map((x) => x.id));

  // Harvest surviving mounted cards directly from grid.children (each carries dataset.id and _item),
  // so overlapping async renders never mispair old cells with new indices.
  const reusable = new Map();
  for (const old of [...grid.children]) {
    const id = old.dataset?.id;
    if (old.classList.contains('sel')) old.classList.remove('sel');
    if (old._animTimer) { clearTimeout(old._animTimer); old._animTimer = null; }
    if (old._anim) { old._anim.remove(); old._anim = null; }
    if (id && old._item && nextIds.has(id) && !reusable.has(id)) {
      reusable.set(id, { cell: old, item: old._item });
    } else {
      const oldImg = old.querySelector('img.th');
      if (oldImg) io.unobserve(oldImg);
      old.remove();
    }
  }

  selIdx = -1;
  cells.length = 0;
  if (!reusable.size) {
    const keepH = grid.offsetHeight;
    io.disconnect();
    fill(grid);
    let i = 0;
    // Time-budgeted chunked mount for fresh/full renders (boot, unrelated search).
    const step = () => {
      if (token !== renderToken) return;
      const t0 = performance.now();
      const firstBatch = i === 0;
      const budget = firstBatch ? 8 : 4;
      const maxBatch = firstBatch ? 48 : 48;
      const frag = document.createDocumentFragment();
      let count = 0;
      while (i < items.length && count < maxBatch) {
        const c = makeCell(items[i], i);
        const newImg = c.querySelector('img.th');
        if (firstBatch && newImg) loadThumbImg(newImg);
        cells.push(c); frag.append(c);
        i++; count++;
        if ((count & 3) === 0 && performance.now() - t0 >= budget) break;
      }
      if (firstBatch && i < items.length && keepH) grid.style.minHeight = keepH + 'px';
      grid.append(frag);
      if (i < items.length) requestAnimationFrame(step);
      else grid.style.minHeight = '';
    };
    step();
    return;
  }

  // Reconcile in place using an O(1) DOM cursor (avoids O(N^2) live HTMLCollection grid.children[i] lookups).
  grid.style.minHeight = '';
  let i = 0;
  let cursor = grid.firstElementChild;
  const step = () => {
    if (token !== renderToken) return;
    const t0 = performance.now();
    let work = 0;
    const freshImgs = [];
    while (i < items.length) {
      const it = items[i];
      const hit = reusable.get(it.id);
      if (hit) reusable.delete(it.id);
      let cell;
      if (hit && itemSummaryEq(hit.item, it) && hit.cell.classList.contains('hero') === (i === 0 && !!it.pinned)) {
        cell = hit.cell;
        cell._item = it;
        cell.dataset.idx = String(i);
        cell.tabIndex = i === 0 ? 0 : -1;
        cell.classList.toggle('picked', SEL.has(it.id));
        if (cursor === cell) {
          cursor = cursor.nextElementSibling;
        } else {
          grid.insertBefore(cell, cursor);
          work++;
        }
      } else {
        cell = makeCell(it, i);
        if (hit) {
          const oldAnyImg = hit.cell.querySelector('img.th');
          if (oldAnyImg) io.unobserve(oldAnyImg);
          const oldImg = hit.cell.querySelector('img.th.loaded');
          const newImg = cell.querySelector('img.th');
          if (oldImg && newImg && oldImg.dataset.src === newImg.dataset.src) {
            io.unobserve(newImg);
            oldImg.classList.add('instant');
            newImg.replaceWith(oldImg);
            const oldVeil = hit.cell.querySelector('.blur-veil');
            const newVeil = cell.querySelector('.blur-veil');
            if (oldVeil && newVeil && oldVeil.querySelector('.th-blur')?.dataset.src === oldImg.dataset.src) {
              newVeil.replaceWith(oldVeil);
            } else if (newVeil && prefs.adultBlur) {
              const vi = newVeil.querySelector('.th-blur');
              if (vi) vi.src = oldImg.dataset.src;
            }
          }
          if (cursor === hit.cell) cursor = cursor.nextElementSibling;
          hit.cell.remove();
        }
        grid.insertBefore(cell, cursor);
        const newImg = cell.querySelector('img.th');
        if (newImg && !newImg.getAttribute('src')) freshImgs.push(newImg);
        work++;
      }
      cells.push(cell);
      i++;
      if (work >= 36 && (work & 3) === 0 && performance.now() - t0 >= 8) break;
    }
    // Single batched read after all DOM inserts (no layout thrashing) so visible new cards load on frame 0.
    if (freshImgs.length) {
      const top = -300, bot = window.innerHeight + 500;
      for (const img of freshImgs) {
        const r = img.getBoundingClientRect();
        if (r.bottom >= top && r.top <= bot) loadThumbImg(img);
      }
    }
    if (i < items.length) requestAnimationFrame(step);
  };
  step();
}
const SUMMARY_KEYS = ['name', 'name_en', 'shop_name', 'shop_name_en', 'thumb_url', 'accent', 'is_avatar', 'is_adult', 'price',
  'wish_count', 'published_at', 'size_bytes', 'file_count', 'dl_state', 'has_update', 'favorite', 'hidden', 'delisted', 'related_count', 'display_name', 'labels', 'pinned', 'folder_missing', 'shop_icon'];
// Left out of the JSON when empty, so a missing key means "none".
const OPTIONAL_KEYS = ['short_name', 'short_name_ja', 'thumb_anim_url'];
function patchCard(d) {
  const i = S.indexById.get(d.id);
  if (i === undefined) return;
  const cur = S.items[i];
  let changed = false;
  const eq = (a, b) => (Array.isArray(a) || Array.isArray(b) ? JSON.stringify(a || []) === JSON.stringify(b || []) : a === b);
  for (const k of SUMMARY_KEYS) if (k in d && !eq(cur[k], d[k])) { cur[k] = d[k]; changed = true; }
  if ('name' in d) for (const k of OPTIONAL_KEYS) if (!eq(cur[k], d[k])) { cur[k] = d[k]; changed = true; }
  if (changed && cells[i]) replaceCell(i);
}

let listCtl = null;
async function loadItems({ silent = false, beforeRender = null } = {}) {
  updateFiltBadge();
  listCtl?.abort();
  const ctl = (listCtl = new AbortController());
  const p = new URLSearchParams();
  if (S.q) p.set('q', S.q);
  if (prefs.type !== 'all') p.set('type', prefs.type);
  if (prefs.status !== 'all') p.set('status', prefs.status);
  p.set('adult', prefs.adult);
  p.set('sort', prefs.sort);
  p.set('order', prefs.order);
  if (prefs.labels?.length) {
    p.set('labels', prefs.labels.join(','));
    if (prefs.labelMode === 'all' && !prefs.labels.includes('none')) p.set('label_mode', 'all');
  }
  let r;
  try { r = await api('/api/items?' + p, { signal: ctl.signal, quiet: silent }); }
  catch (e) {
    if (e.name === 'AbortError') return;
    if (beforeRender) await beforeRender();
    if (ctl.signal.aborted) return;
    // A background refresh that fails (server busy, connection blip) keeps the library on screen and
    // tries again; only a load the user is waiting for shows the error card.
    if (silent && S.loaded && !S.loadError) { scheduleListReload(5000); return; }
    S.loadError = e.message; S.loaded = true; S.items = []; S.indexById.clear(); S.total = 0;
    if (SEL.size) { SEL.clear(); selAnchor = -1; renderSelBar(); }
    renderGrid(); renderEmpty(); updateCount();
    return;
  }
  if (beforeRender) await beforeRender();
  if (ctl.signal.aborted) return;
  const items = Array.isArray(r?.items) ? r.items : [];
  const same = S.loaded && items.length === S.items.length && items.every((x, i) => x.id === S.items[i].id);
  S.loadError = null;
  // An unfiltered list is the whole library: it replaces the id set, so removed items drop out and new ones come in.
  if (!isFiltered()) { S.ids.clear(); S.idsFull = true; idsGen++; }
  for (const x of items) S.ids.add(x.id);
  if (same) {
    items.forEach((x, i) => { if (!itemSummaryEq(x, S.items[i])) { S.items[i] = x; replaceCell(i); } });
  } else {
    S.items = items;
    rebuildItemIndex();
    S.loaded = true;
    renderGrid();
    // Selected items that left the list (filter, search) are no longer selected.
    if (SEL.size) {
      const ids = new Set(items.map((x) => x.id));
      for (const id of [...SEL]) if (!ids.has(id)) SEL.delete(id);
      selAnchor = -1;
      renderSelBar();
    }
  }
  S.total = r?.total ?? items.length;
  S.loaded = true;
  renderEmpty(); updateCount();
  if (!S.idsFull) collectAllIds();
}
// Knowing every library id lets descriptions link to in-app items. A library-wide change
// (SSE item event "*") or an unknown new id sets idsFull back to false, so the next load refreshes the set.
let idsGen = 0;
const invalidateIds = () => { S.idsFull = false; idsGen++; };
async function collectAllIds() {
  S.idsFull = true;
  const gen = idsGen;
  try {
    const r = await api('/api/items?adult=show', { quiet: true });
    if (gen !== idsGen) return; // invalidated while this was in flight; the next load fetches anew
    S.ids.clear();
    for (const x of r?.items || []) S.ids.add(x.id);
  } catch { if (gen === idsGen) S.idsFull = false; }
}
// One reload at a time. A sooner request pulls a pending later one forward (the sync-end reload must
// not wait behind a slow one scheduled during the sync); a later request never delays a pending one.
const scheduleListReload = (() => {
  let t = null, due = 0;
  return (ms = 800) => {
    const at = Date.now() + ms;
    if (t) { if (at >= due) return; clearTimeout(t); }
    due = at;
    t = setTimeout(() => { t = null; loadItems({ silent: true }); }, ms);
  };
})();

function isFiltered() {
  return !!S.q || prefs.type !== 'all' || prefs.status !== 'all' || prefs.adult === 'hide' || prefs.adult === 'only' || prefs.labels?.length > 0;
}
function renderEmpty() {
  const box = el.empty;
  const onboard = isOnboarding();
  if (filtersHome.hidden !== onboard) {
    filtersHome.hidden = onboard;
    if (onboard) { closePop(); setFiltBtn(false); }
    renderBanner();
  }
  if (!S.loaded || S.items.length) {
    if (box._key !== '') { box._key = ''; box.hidden = true; fill(box); }
    return;
  }
  const st = S.status;
  const connected = st?.logged_in === true;
  const running = !!st?.sync?.running;
  const key = S.loadError ? 'err:' + S.loadError : isFiltered() ? 'filtered' : `onboard:${connected ? 1 : 0}:${running ? 1 : 0}`;
  if (box._key === key) return;
  box._key = key;
  box.hidden = false;
  if (S.loadError) {
    fill(box, h('div', { class: 'card-msg' }, h('h2', { text: 'Could not load your library' }), h('p', { class: 'muted', text: S.loadError }),
      h('button', { class: 'btn primary', type: 'button', onclick: () => loadItems(), text: 'Try again' })));
    return;
  }
  if (isFiltered()) {
    fill(box, h('div', { class: 'card-msg' }, h('h2', { text: 'Nothing matches' }),
      h('p', { class: 'muted', text: 'No items fit the current search and filters.' }),
      h('button', { class: 'btn', type: 'button', text: 'Clear search and filters', onclick: () => resetFilters(true) })));
    return;
  }
  fill(box, h('div', { class: 'card-msg onboard' },
    h('img', { src: 'icon.svg', alt: '', width: 56, height: 56 }),
    h('h2', { text: 'Welcome to BoothManager' }),
    h('p', { class: 'muted', text: 'Your library is empty. Two quick steps and your Booth purchases show up here.' }),
    h('ol', { class: 'steps' },
      h('li', { class: connected ? 'done' : '' }, h('span', { class: 'n' }, connected ? icon('check') : '1'),
        h('div', {}, h('b', { text: 'Connect your Booth account' }),
          h('span', { class: 'muted small', text: connected ? 'Connected.' : 'Paste your session cookie in the settings.' }),
          connected ? null : h('button', { class: 'btn primary sm', type: 'button', onclick: () => openSettings('account'), text: 'Open account settings' }))),
      h('li', {}, h('span', { class: 'n', text: '2' }),
        h('div', {}, h('b', { text: 'Press Sync' }),
          h('span', { class: 'muted small', text: running ? 'Sync is running, items will appear shortly...' : 'BoothManager reads your purchases and gifts, then fetches details and images.' }),
          h('button', { class: 'btn sm' + (connected ? ' primary' : ''), type: 'button', disabled: running, onclick: () => startSync(false), text: running ? 'Syncing...' : 'Sync now' })))),
    running ? null : h('button', { class: 'btn sm ghost', type: 'button', onclick: () => openOnboarding({ auto: false }), text: 'Open setup wizard' })));
}

/* ---------- grid interaction ---------- */
let selIdx = -1;
el.grid.addEventListener('click', (e) => {
  if (e.target.closest('.hero-act, .hero-tile')) return;
  const pill = e.target.closest('.st-rel');
  if (pill) {
    const it = S.items[+pill.closest('.cell')?.dataset.idx];
    if (it) openRelPop(pill, it, { keyboard: e.detail === 0, restore: pill.closest('.cell') });
    return;
  }
  const now = performance.now();
  if (now - popDismissedAt < 350 || now - ctxDismissedAt < 350 || now - floatDismissedAt < 350) return;
  const c = e.target.closest('.cell');
  if (!c) return;
  const idx = +c.dataset.idx;
  const it = S.items[idx];
  if (!it) return;
  if (e.shiftKey) {
    pickRange(selAnchor >= 0 ? selAnchor : idx, idx);
    selAnchor = idx; renderSelBar();
    return;
  }
  if (e.ctrlKey || e.metaKey || SEL.size) {
    setPicked(idx, !SEL.has(it.id));
    selAnchor = idx; renderSelBar();
    return;
  }
  // A click only remembers the position for the arrow keys; the visible highlight
  // is for keyboard use, otherwise it stays stuck on the card after the item closes.
  selectCell(idx, false, false); openItem(it.id);
});
// Shift+click would select page text.
el.grid.addEventListener('mousedown', (e) => { if (e.shiftKey && e.target.closest('.cell')) e.preventDefault(); });
el.grid.addEventListener('mouseover', (e) => {
  const c = e.target.closest('.cell');
  if (!c || (e.relatedTarget && c.contains(e.relatedTarget))) return;
  ensureGlow(c);
  startGif(c);
});
el.grid.addEventListener('mouseout', (e) => {
  const c = e.target.closest('.cell');
  if (!c || (e.relatedTarget && c.contains(e.relatedTarget))) return;
  syncGif(c);
});
el.grid.addEventListener('contextmenu', (e) => {
  const c = e.target.closest('.cell');
  const it = c && S.items[+c.dataset.idx];
  if (!it) return;
  if (SEL.size > 1 && SEL.has(it.id)) { showMenu(e, selMenu(), { title: `${SEL.size} selected`, target: c }); return; }
  const idx = +c.dataset.idx;
  const peek = it.related_count > 0 && { label: 'List linked items', icon: 'link', run: () => {
    const pill = c.querySelector('.st-rel');
    openRelPop(pill && pill.offsetParent ? pill : c, it, { keyboard: !e.clientX && !e.clientY, restore: c });
  } };
  showMenu(e, itemMenu(it, { extra: [peek, { label: SEL.has(it.id) ? 'Deselect' : 'Select', icon: 'check', hint: 'Ctrl+click or Shift+click cards to select several.',
    run: () => { setPicked(idx, !SEL.has(it.id)); selAnchor = idx; renderSelBar(); } }] }), { title: itemName(it), target: c });
});

/* ---------- item actions (grid cards, linked tiles, item header) ---------- */
function searchFor(q) {
  noteSearch(q);
  if (S.openId !== null) { searchFromModal(q); return; }
  setQuery(q); window.scrollTo({ top: 0 });
}
function boothUrl(it) {
  if (it.source === 'custom') return null;
  return it.url || (it.booth_id ? `https://booth.pm/items/${it.booth_id}` : null);
}
function itemMenu(it, { open = true, extra = [] } = {}) {
  const id = it.id;
  const connected = S.status?.logged_in === true;
  const url = boothUrl(it);
  const canDl = it.file_count > 0 && (it.dl_state === 'none' || it.dl_state === 'partial');
  return [
    open && { label: 'Open', icon: 'open', run: () => openItem(id) },
    canDl && { label: it.dl_state === 'partial' ? 'Download missing files' : 'Download files', icon: 'download', disabled: !connected,
      hint: connected ? '' : 'Connect your Booth account in Settings first.', run: () => itemDownload(id) },
    { label: 'Open folder', icon: 'folder', run: () => post(`/api/items/${ipath(id)}/open`).catch(() => {}) },
    '-',
    { label: it.favorite ? 'Remove from favorites' : 'Add to favorites', icon: 'star', run: () => toggleFavorite(it) },
    { label: it.hidden ? 'Unhide' : 'Hide', icon: it.hidden ? 'eye' : 'eyeOff', run: () => toggleHidden(it) },
    { label: 'Labels...', icon: 'tag', run: () => openLabelPicker(ctxPoint, [it]) },
    it.has_update && { label: 'Dismiss update', icon: 'check', run: () => dismissUpdate(id) },
    '-',
    it.related_count > 0 && { label: 'Show linked items', icon: 'link', run: () => searchFor('rel:' + id) },
    it.shop_name && { label: 'More from this shop', icon: 'shop', run: () => searchFor('shop:' + quoteVal(it.shop_name)) },
    '-',
    url && { label: 'Open on Booth', icon: 'external', run: () => openExternal(url) },
    url && { label: 'Copy Booth link', icon: 'copy', run: () => copyText(url, 'Link copied.') },
    { label: 'Rename...', icon: 'edit', run: () => renameDialog(it) },
    { label: 'Copy name', icon: 'copy', run: () => copyText(itemName(it), 'Name copied.') },
    fullName(it) !== itemName(it) && { label: 'Copy full title', icon: 'copy', run: () => copyText(fullName(it), 'Title copied.') },
    it.booth_id && it.source !== 'custom' && { label: 'Refresh from Booth', icon: 'sync', disabled: refreshingItems.has(id), run: () => refreshItem(id) },
    it.source === 'custom' && { label: 'Edit item', icon: 'edit', run: () => openCustomWizard(it.id) },
    ...extra,
    (it.source === 'manual' || it.source === 'custom' || it.source === 'local') && '-',
    (it.source === 'manual' || it.source === 'local') && { label: 'Remove from library', icon: 'trash', danger: true, run: () => removeItem(it) },
    it.source === 'custom' && { label: 'Delete item', icon: 'trash', danger: true, run: () => removeItem(it) },
  ];
}
/* ---------- rename ---------- */
// A user-given name replaces the title in the grid, the item view and downloads. It is searchable and
// counts for linking, like an alias. Saving the automatic name (or nothing) goes back to automatic.
async function saveName(it, value) {
  const v = String(value || '').trim().replace(/\s+/g, ' ');
  const name = !v || v === autoName(it) ? null : v;
  if (name === (it.display_name || null)) return true;
  try {
    const r = await post('/api/items/' + ipath(it.id), { display_name: name });
    it.display_name = r.display_name;
    patchCard(r);
    if (S.detail && S.detail.id === r.id) { touchDetail(); S.detail.display_name = r.display_name; renderHead(); }
    toast('success', name ? `Renamed to "${name}".` : 'Back to the automatic name.');
    return true;
  } catch { return false; }
}
function renameHint(it) {
  return it.is_avatar
    ? 'Shown instead of the Booth title. Assets that mention this name are linked to the avatar.'
    : 'Shown instead of the Booth title. It also counts for linking this item to avatars.';
}
function renameDialog(it) {
  const ov = makeOverlay('confirm-ov');
  function finish() { removeLayer(layer); hideOv(ov); setTimeout(() => ov.remove(), 260); }
  const input = h('input', { type: 'text', class: 'in', value: itemName(it), maxlength: 200, 'aria-label': 'Name', spellcheck: 'false', autocomplete: 'off' });
  const save = async () => { save.btn.disabled = true; if (await saveName(it, input.value)) finish(); else save.btn.disabled = false; };
  save.btn = h('button', { class: 'btn primary', type: 'button', onclick: save, text: 'Save' });
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); save(); } });
  const auto = autoName(it);
  const dlg = h('div', { class: 'dialog confirm rename', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Rename', tabindex: '-1' },
    h('div', { class: 'dlg-head' }, h('h3', { text: 'Rename' }), h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: finish }, icon('x'))),
    input,
    h('p', { class: 'muted small', text: renameHint(it) }),
    it.display_name ? h('p', { class: 'muted small' }, 'Automatic name: ', h('b', { text: auto })) : null,
    h('div', { class: 'row end' },
      it.display_name ? h('button', { class: 'btn', type: 'button', text: 'Use automatic name', onclick: async () => { if (await saveName(it, '')) finish(); } }) : null,
      h('button', { class: 'btn', type: 'button', onclick: finish, text: 'Cancel' }), save.btn));
  const layer = { lock: true, root: dlg, close: () => finish() };
  ov.append(dlg);
  backdropClose(ov, finish);
  pushLayer(layer); showOv(ov);
  setTimeout(() => { input.focus(); input.select(); }, 30);
}
// Click on the title in the item view: edit it in place. Enter or leaving the field saves, Escape cancels.
function editTitleInline(h2) {
  const d = S.detail;
  if (!d || d._stub || h2.querySelector('input')) return;
  const input = h('input', { type: 'text', class: 'in title-in', value: itemName(d), maxlength: 200, 'aria-label': 'Name', spellcheck: 'false', autocomplete: 'off' });
  let done = false;
  const end = async (keep) => {
    if (done) return;
    done = true;
    if (keep) await saveName(d, input.value);
    if (S.detail?.id === d.id) renderHead();
  };
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); end(true); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); end(false); }
  });
  input.addEventListener('blur', () => end(true));
  h2.replaceWith(input);
  input.focus(); input.select();
}
async function itemDownload(id) {
  try { const r = await post(`/api/items/${ipath(id)}/download`, {}); toast('success', r?.queued ? `Queued ${plural(r.queued, 'file', 'files')}.` : 'Nothing to download.'); }
  catch { /* toasted */ }
  if (S.openId === String(id)) refreshOpen();
}
const busyItemActs = new Set();
async function toggleFavorite(it) {
  const k = 'fav:' + it.id;
  if (busyItemActs.has(k)) return;
  busyItemActs.add(k);
  try {
    const r = await post('/api/items/' + ipath(it.id), { favorite: !it.favorite });
    it.favorite = r.favorite;
    patchCard(r);
    if (S.detail && S.detail.id === r.id) { touchDetail(); S.detail.favorite = r.favorite; renderHead(); }
    else if (S.detail) refreshOpen();
  } catch { /* toasted */ }
  finally { busyItemActs.delete(k); }
}
async function toggleHidden(it) {
  const k = 'hide:' + it.id;
  if (busyItemActs.has(k)) return;
  busyItemActs.add(k);
  const next = !it.hidden;
  try {
    const r = await post('/api/items/' + ipath(it.id), { hidden: next });
    it.hidden = r.hidden;
    if (SEL.delete(it.id)) renderSelBar();
    if (S.detail && S.detail.id === r.id) { touchDetail(); S.detail.hidden = r.hidden; renderHead(); }
    else if (S.detail) refreshOpen();
    loadItems({ silent: true });
    toast('info', r.hidden ? `Hid "${itemName(r)}". Switch Status to Hidden to find it.` : `Unhid "${itemName(r)}".`,
      r.hidden ? { label: 'Undo', run: () => toggleHidden(r) } : null);
  } catch { /* toasted */ }
  finally { busyItemActs.delete(k); }
}
async function dismissUpdate(id) {
  const k = 'upd:' + id;
  if (busyItemActs.has(k)) return;
  busyItemActs.add(k);
  try { const r = await post('/api/items/' + ipath(id), { dismiss_update: true }); patchCard(r); if (S.openId === r.id) setDetail(r); } catch { /* toasted */ }
  finally { busyItemActs.delete(k); }
}
const refreshingItems = new Set();
async function refreshItem(id, btn = null) {
  id = String(id);
  if (refreshingItems.has(id)) return;
  refreshingItems.add(id);
  const lbl = btn?.querySelector('span');
  if (btn) { btn.disabled = true; if (lbl) lbl.textContent = 'Refreshing...'; }
  toast('info', 'Refreshing from Booth...');
  try {
    const r = await post(`/api/items/${ipath(id)}/refresh`);
    if (S.openId === id) refreshOpen();
    if (!r?.delisted) toast('success', 'Refreshed from Booth.');
  } catch { /* toasted */ }
  finally {
    refreshingItems.delete(id);
    if (btn && btn.isConnected) { btn.disabled = false; if (lbl) lbl.textContent = 'Refresh from Booth'; }
  }
}
async function removeItem(it) {
  const custom = it.source === 'custom';
  const ok = custom
    ? await confirmDialog('Delete this custom item?', `"${itemName(it)}" is removed from BoothManager. Its folder in Assets, with all its images and files, goes to the Recycle Bin, so you can still restore it from there.`, 'Delete', true)
    : it.source === 'local'
      ? await confirmDialog('Remove from library?', `"${itemName(it)}" is removed from BoothManager. ${it.folder_missing ? 'Its folder is already gone from Assets.' : 'Its folder in Assets goes to the Recycle Bin, so you can still restore it from there.'}`, 'Remove', true)
      : await confirmDialog('Remove from library?', `"${itemName(it)}" is removed from BoothManager and its folder in Assets (downloaded files and images) goes to the Recycle Bin. You can add it again by its link.`, 'Remove', true);
  if (!ok) return;
  try {
    await post(`/api/items/${ipath(it.id)}/remove`);
    S.ids.delete(it.id);
    if (S.openId === it.id) closeItem();
    toast('success', custom ? 'Deleted. The folder is in the Recycle Bin.' : 'Removed.');
  } catch { /* toasted */ }
}
el.grid.addEventListener('mousemove', () => {
  if (selIdx >= 0) {
    const prev = cells[selIdx];
    if (prev?.classList.contains('sel')) { prev.classList.remove('sel'); syncGif(prev); }
    if (prev && document.activeElement === prev) prev.blur();
  }
});
function selectCell(i, scroll = true, mark = true) {
  i = Math.max(0, Math.min(cells.length - 1, i));
  if (!cells[i]) return;
  const prev = cells[selIdx] || cells[0];
  if (prev && prev !== cells[i]) { prev.classList.remove('sel'); prev.tabIndex = -1; syncGif(prev); }
  selIdx = i;
  const c = cells[i];
  c.tabIndex = 0;
  if (!mark) { c.classList.remove('sel'); syncGif(c); return; }
  c.classList.add('sel');
  ensureGlow(c);
  startGif(c);
  if (scroll) c.scrollIntoView({ block: 'nearest', behavior: 'auto' });
  c.focus({ preventScroll: true });
}
el.grid.addEventListener('focusin', (e) => {
  const c = e.target.closest?.('.cell');
  if (c && c.dataset.idx != null) selIdx = +c.dataset.idx;
});
function gridKey(e) {
  if (!cells.length) return false;
  // Enter/Space on a button inside a cell (the banner's actions) is that button's.
  const ae = document.activeElement;
  if ((e.key === 'Enter' || e.key === ' ') && ae?.closest?.('.cell') && !ae.classList.contains('cell')) return false;
  const hero = cells[0]?.classList.contains('hero');
  const cols = Math.max(1, getComputedStyle(el.grid).gridTemplateColumns.split(' ').length);
  let n = selIdx < 0 ? 0 : selIdx;
  switch (e.key) {
    case 'ArrowRight': n = selIdx < 0 ? 0 : n + 1; break;
    case 'ArrowLeft': n = selIdx < 0 ? 0 : n - 1; break;
    case 'ArrowDown': n = selIdx < 0 ? 0 : hero && n === 0 ? 1 : n + cols; break;
    case 'ArrowUp': n = selIdx < 0 ? 0 : hero && n >= 1 && n <= cols ? 0 : n - cols; break;
    case 'Home': n = 0; break;
    case 'End': n = cells.length - 1; break;
    case 'Enter':
    case ' ':
      if (selIdx >= 0 && S.items[selIdx] && (e.key === 'Enter' || document.activeElement === cells[selIdx])) {
        if (e.key === ' ' && SEL.size) { setPicked(selIdx, !SEL.has(S.items[selIdx].id)); renderSelBar(); }
        else openItem(S.items[selIdx].id);
        return true;
      }
      return false;
    default: return false;
  }
  selectCell(n);
  return true;
}

/* ============================================================ carousel + fullscreen viewer */
function openViewer(images, start, onChange) {
  const ov = makeOverlay('viewer-ov');
  ov.setAttribute('role', 'dialog');
  ov.setAttribute('aria-modal', 'true');
  ov.setAttribute('aria-label', 'Image viewer');
  ov.tabIndex = -1;
  let i = start;
  const img = h('img', { alt: '', draggable: 'false' });
  const counter = h('div', { class: 'v-count' });
  const show = () => { img.src = images[i]; counter.textContent = images.length > 1 ? `${i + 1} / ${images.length}` : ''; };
  const go = (d) => { i = (i + d + images.length) % images.length; show(); onChange?.(i); };
  const layer = {
    lock: true, root: ov, close: finish,
    key(e) { if (images.length < 2) return false; if (e.key === 'ArrowLeft') go(-1); else if (e.key === 'ArrowRight') go(1); else return false; return true; },
  };
  function finish() { removeLayer(layer); hideOv(ov); setTimeout(() => ov.remove(), 260); }
  const closeBtn = h('button', { class: 'v-close icon-btn', type: 'button', 'aria-label': 'Close', onclick: finish }, icon('x'));
  const nav = (cls, ic, d, label) => h('button', { class: 'v-btn ' + cls, type: 'button', 'aria-label': label, onclick: (e) => { e.stopPropagation(); go(d); } }, icon(ic));
  add(ov, [img, counter, closeBtn,
    images.length > 1 ? [nav('prev', 'chevL', -1, 'Previous image'), nav('next', 'chevR', 1, 'Next image')] : null]);
  ov.addEventListener('click', (e) => {
    if (performance.now() - ctxDismissedAt < 350) return;
    if (e.target === ov || e.target === img) finish();
  });
  ov.addEventListener('contextmenu', (e) => {
    if (e.target !== img && e.target !== ov) return;
    const src = images[i];
    showMenu(e, [
      { label: 'Copy image', icon: 'copy', run: () => copyImage(img, src) },
      safeUrl(src) && { label: 'Download image', icon: 'download', run: () => downloadImage(src) },
      safeUrl(src) && { label: 'Open image', icon: 'external', run: () => window.open(safeUrl(src), '_blank', 'noopener,noreferrer') },
      images.length > 1 && '-',
      images.length > 1 && { label: 'Next image', icon: 'chevR', run: () => go(1) },
      images.length > 1 && { label: 'Previous image', icon: 'chevL', run: () => go(-1) },
    ]);
  });
  ov.addEventListener('wheel', (e) => { e.preventDefault(); if (images.length > 1) go(e.deltaY > 0 || e.deltaX > 0 ? 1 : -1); }, { passive: false });
  show(); pushLayer(layer); showOv(ov);
  setTimeout(() => closeBtn.focus({ preventScroll: true }), 30);
}

const CAR_STRIP_MAX = 24;
// Local item images (/media/<id>/<file>) use cached downscaled variants in the carousel strip,
// backdrop, and main slides (for huge >2 MB images), while fullscreen/open-image keep originals.
function carImgUrl(src, kind) {
  const m = /^\/media\/([^/?#]+)\/([^/?#]+)$/.exec(src);
  return m ? `/thumbs/img/${m[1]}/${m[2]}?s=${kind}` : src;
}
function makeCarousel() {
  const root = h('div', { class: 'car' });
  const stage = h('div', { class: 'car-stage' });
  const bgA = h('canvas', { class: 'car-bg', width: 128, height: 128, 'aria-hidden': 'true' });
  const bgB = h('canvas', { class: 'car-bg', width: 128, height: 128, 'aria-hidden': 'true' });
  const bgs = h('div', { class: 'car-bgs', 'aria-hidden': 'true' }, bgA, bgB);
  const track = h('div', { class: 'car-track' });
  const prev = h('button', { class: 'car-btn prev', type: 'button', 'aria-label': 'Previous image', onclick: () => go(-1) }, icon('chevL'));
  const next = h('button', { class: 'car-btn next', type: 'button', 'aria-label': 'Next image', onclick: () => go(1) }, icon('chevR'));
  const dots = h('div', { class: 'car-dots' });
  const empty = h('div', { class: 'car-empty' }, icon('image'), h('span', { text: 'No images' }));
  stage.append(bgs, track, prev, next, dots, empty);
  const strip = h('div', { class: 'car-strip', role: 'tablist', 'aria-label': 'Images' });
  const stripWrap = h('div', { class: 'car-strip-wrap' }, strip);
  root.append(stage, stripWrap);
  let imgs = [], idx = 0, drag = null, lastWheel = 0, bgCur = 0, bgToken = 0, bgSrc = null, bgFadeTimer = 0;
  let cachedThumb = null, preloadTimer = 0;
  const miniUrl = (i) => (i === 0 && cachedThumb && /^\/media\/[^/?#]+\/[^/?#]+$/.test(imgs[0]) ? cachedThumb : carImgUrl(imgs[i], 'mini'));

  // Bake the blur once onto a small 128x128 canvas and crossfade two layers via pure GPU opacity.
  function paintBg(canvas, im) {
    const ctx = canvas.getContext('2d');
    if (!ctx || !im.naturalWidth || !im.naturalHeight) return;
    const w = canvas.width, h = canvas.height, pad = 18;
    const dw = w + pad * 2, dh = h + pad * 2;
    const boxRatio = (stage.clientWidth || 1) / (stage.clientHeight || 1);
    const imgRatio = im.naturalWidth / im.naturalHeight;
    let sx = 0, sy = 0, sw = im.naturalWidth, sh = im.naturalHeight;
    if (imgRatio > boxRatio) { sw = sh * boxRatio; sx = (im.naturalWidth - sw) / 2; }
    else { sh = sw / boxRatio; sy = (im.naturalHeight - sh) / 2; }
    ctx.clearRect(0, 0, w, h);
    ctx.filter = 'blur(9px) brightness(0.45)';
    ctx.drawImage(im, sx, sy, sw, sh, -pad, -pad, dw, dh);
    ctx.filter = 'none';
  }
  function setBg(src, slideImg) {
    if (!src) {
      bgSrc = null; bgToken++; clearTimeout(bgFadeTimer);
      bgA.classList.remove('on'); bgB.classList.remove('on');
      return;
    }
    if (src === bgSrc) return;
    bgSrc = src;
    const tok = ++bgToken;
    const show = (im) => {
      if (tok !== bgToken) return;
      clearTimeout(bgFadeTimer);
      const layers = [bgA, bgB];
      const nextIdx = 1 - bgCur;
      const incoming = layers[nextIdx], outgoing = layers[bgCur];
      paintBg(incoming, im);
      // Place incoming on top while still at opacity 0, then fade it in over outgoing (no brightness dip).
      incoming.style.transition = 'none';
      incoming.classList.remove('on');
      bgs.append(incoming);
      void incoming.offsetWidth;
      incoming.style.transition = '';
      incoming.classList.add('on');
      bgCur = nextIdx;
      bgFadeTimer = setTimeout(() => { if (bgCur === nextIdx) outgoing.classList.remove('on'); }, 380);
    };
    if (slideImg && slideImg.complete && slideImg.naturalWidth > 0) { show(slideImg); return; }
    const im = slideImg || new Image();
    if (!slideImg) { im.decoding = 'async'; im.src = src; }
    const ready = () => { if (im.naturalWidth > 0) show(im); };
    if (im.decode) im.decode().then(ready, () => im.addEventListener('load', ready, { once: true }));
    else im.addEventListener('load', ready, { once: true });
  }

  function updateStripEdges() {
    const max = strip.scrollWidth - strip.clientWidth;
    stripWrap.classList.toggle('fade-l', max > 2 && strip.scrollLeft > 2);
    stripWrap.classList.toggle('fade-r', max > 2 && strip.scrollLeft < max - 2);
  }
  function centerThumb(smooth) {
    const btn = strip.children[idx];
    if (!btn || !strip.clientWidth) return;
    const target = btn.offsetLeft - (strip.clientWidth - btn.offsetWidth) / 2;
    const clamped = Math.max(0, Math.min(strip.scrollWidth - strip.clientWidth, target));
    strip.scrollTo({ left: clamped, behavior: smooth ? 'smooth' : 'auto' });
    requestAnimationFrame(updateStripEdges);
  }
  strip.addEventListener('scroll', updateStripEdges, { passive: true });
  if (typeof ResizeObserver !== 'undefined') new ResizeObserver(() => { centerThumb(false); updateStripEdges(); }).observe(strip);

  function set(list, thumbUrl) {
    clearTimeout(preloadTimer);
    // Keep showing the item's stub thumbnail until the first full slide has loaded.
    const prevSrc = track.children[idx]?.firstChild?.getAttribute('src');
    cachedThumb = thumbUrl ? imgSrc(thumbUrl) : null;
    imgs = (list || []).map(imgSrc).filter(Boolean);
    idx = 0;
    fill(track, ...imgs.map(() => h('div', { class: 'slide' }, h('img', { alt: '', draggable: 'false', decoding: 'async' }))));
    if (prevSrc && prevSrc === cachedThumb && track.firstChild) {
      const sl = track.firstChild;
      sl.style.backgroundImage = `url("${cssStr(prevSrc)}")`;
      sl.firstChild?.addEventListener('load', () => { sl.style.backgroundImage = ''; }, { once: true });
    }
    // Kick off the active slide before building the strip so it gets first network/server priority.
    if (imgs.length && track.firstChild) {
      const im0 = track.firstChild.firstChild;
      im0.fetchPriority = 'high';
      im0.src = carImgUrl(imgs[0], 'view');
    }
    const useStrip = imgs.length >= 2 && imgs.length <= CAR_STRIP_MAX;
    root.classList.toggle('crowded', imgs.length > CAR_STRIP_MAX);
    if (useStrip) {
      fill(strip, ...imgs.map((_, i) => h('button', {
        type: 'button', class: 'car-th' + (i === 0 ? ' on' : ''), role: 'tab',
        'aria-selected': String(i === 0), 'aria-label': `Image ${i + 1} of ${imgs.length}`,
        onclick: () => goto(i),
      }, h('img', { src: miniUrl(i), fetchpriority: 'low', alt: '', loading: 'lazy', decoding: 'async', draggable: 'false' }))));
      strip.scrollLeft = 0;
    } else {
      fill(strip);
    }
    render(false);
    if (useStrip) requestAnimationFrame(() => { centerThumb(false); updateStripEdges(); });
  }
  // Neighbouring slides are only visible while the track moves; at rest a sliver of the next
  // image could show at the edge (e.g. while the dialog scales in).
  let moveTimer = 0;
  function moving() {
    track.classList.add('moving');
    clearTimeout(moveTimer);
    moveTimer = setTimeout(() => track.classList.remove('moving'), 450);
  }
  function render(smoothStrip = true, instant = false) {
    clearTimeout(preloadTimer);
    root.classList.toggle('none', !imgs.length);
    root.classList.toggle('single', imgs.length < 2);
    track.style.transition = instant ? 'none' : '';
    track.style.transform = `translate3d(${-idx * 100}%,0,0)`;
    if (instant) { void track.offsetWidth; track.style.transition = ''; }
    [...track.children].forEach((sl, i) => sl.classList.toggle('cur', i === idx));
    if (imgs.length) {
      const curIm = track.children[idx].firstChild;
      if (!curIm.getAttribute('src')) curIm.src = carImgUrl(imgs[idx], 'view');
      // Defer neighbor preloads until after the modal open/slide transition settles.
      const curIdx = idx;
      preloadTimer = setTimeout(() => {
        for (const i of [curIdx - 1, curIdx + 1]) {
          if (i < 0 || i >= imgs.length) continue;
          const im = track.children[i]?.firstChild;
          if (im && !im.getAttribute('src')) im.src = carImgUrl(imgs[i], 'view');
        }
      }, 220);
    }
    setBg(imgs.length ? miniUrl(idx) : null, strip.children[idx]?.firstChild || null);
    if (strip.children.length === imgs.length && imgs.length >= 2) {
      [...strip.children].forEach((b, i) => {
        b.classList.toggle('on', i === idx);
        b.setAttribute('aria-selected', String(i === idx));
      });
      centerThumb(smoothStrip);
    }
    // Dots/counter remain populated for crowded (>24 images) and compact responsive layouts.
    if (imgs.length <= 14) {
      fill(dots, ...imgs.map((_, i) => h('button', { type: 'button', class: 'dot' + (i === idx ? ' on' : ''), 'aria-label': 'Image ' + (i + 1), onclick: () => goto(i) })));
    } else fill(dots, h('span', { class: 'dot-n', text: `${idx + 1} / ${imgs.length}` }));
  }
  function goto(i, instant = false) { if (!imgs.length) return; const n = ((i % imgs.length) + imgs.length) % imgs.length; if (n !== idx && !instant) moving(); idx = n; render(!instant, instant); }
  function go(d) { goto(idx + d); }

  stage.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || !imgs.length || e.target.closest('button')) return;
    drag = { x: e.clientX, y: e.clientY, t: performance.now(), dx: 0, cap: false };
  });
  stage.addEventListener('pointermove', (e) => {
    if (!drag) return;
    drag.dx = e.clientX - drag.x;
    if (!drag.cap && Math.abs(drag.dx) > 6 && imgs.length > 1) { drag.cap = true; stage.setPointerCapture(e.pointerId); moving(); }
    if (drag.cap) moving();
    if (drag.cap) {
      track.style.transition = 'none';
      track.style.transform = `translate3d(calc(${-idx * 100}% + ${drag.dx}px),0,0)`;
    }
  });
  const end = (e, cancel) => {
    if (!drag) return;
    const d = drag; drag = null;
    if (d.cap) {
      try { stage.releasePointerCapture(e.pointerId); } catch { /* ignore */ }
      const v = d.dx / Math.max(1, performance.now() - d.t);
      moving();
      if (!cancel && (Math.abs(d.dx) > stage.clientWidth * 0.18 || Math.abs(v) > 0.5)) go(d.dx < 0 ? 1 : -1);
      else render(true);
    } else if (!cancel && Math.abs(e.clientX - d.x) < 6 && Math.abs(e.clientY - d.y) < 6) {
      openViewer(imgs, idx, (i) => goto(i, true));
    }
  };
  stage.addEventListener('pointerup', (e) => end(e, false));
  stage.addEventListener('pointercancel', (e) => end(e, true));
  stage.addEventListener('wheel', (e) => {
    if (imgs.length < 2) return;
    e.preventDefault();
    const now = performance.now();
    if (now - lastWheel < 320) return;
    const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
    if (Math.abs(d) < 4) return;
    lastWheel = now;
    go(d > 0 ? 1 : -1);
  }, { passive: false });
  strip.addEventListener('wheel', (e) => {
    if (imgs.length < 2) return;
    const delta = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
    if (strip.scrollWidth > strip.clientWidth + 2) {
      e.preventDefault();
      strip.scrollLeft += delta;
    } else if (Math.abs(delta) >= 4) {
      e.preventDefault();
      const now = performance.now();
      if (now - lastWheel < 320) return;
      lastWheel = now;
      go(delta > 0 ? 1 : -1);
    }
  }, { passive: false });

  stage.addEventListener('contextmenu', (e) => {
    if (!imgs.length) return;
    const src = imgs[idx];
    showMenu(e, [
      { label: 'View full screen', icon: 'image', run: () => openViewer(imgs, idx, (i) => goto(i, true)) },
      { label: 'Copy image', icon: 'copy', run: () => copyImage(null, src) },
      safeUrl(src) && { label: 'Download image', icon: 'download', run: () => downloadImage(src) },
      safeUrl(src) && { label: 'Open image', icon: 'external', run: () => window.open(safeUrl(src), '_blank', 'noopener,noreferrer') },
      imgs.length > 1 && '-',
      imgs.length > 1 && { label: 'Next image', icon: 'chevR', run: () => go(1) },
      imgs.length > 1 && { label: 'Previous image', icon: 'chevL', run: () => go(-1) },
    ]);
  });
  return { el: root, set, go, goto, stop: () => clearTimeout(preloadTimer), setAdult: (b) => root.classList.toggle('adult', !!b) };
}

/* ============================================================ item modal */
const M = {};
const STATE_L = { available: 'Not downloaded', queued: 'Queued', downloading: 'Downloading', done: 'Downloaded', failed: 'Failed', ignored: 'Ignored' };
const quoteVal = (v) => (/[\s"]/.test(v) ? '"' + v.replace(/"/g, '') + '"' : v);
const TABS = [['files', 'Files'], ['details', 'Details'], ['desc', 'Description']];

function buildItemModal() {
  if (M.ov) return;
  M.ov = makeOverlay('item-ov');
  M.car = makeCarousel();
  M.head = h('div', { class: 'info-head' });
  M.head.addEventListener('contextmenu', (e) => {
    if (!S.detail || S.detail._stub || e.target.closest('a')) return;
    showMenu(e, itemMenu(S.detail, { open: false }), { title: itemName(S.detail) });
  });
  M.tabBtns = {};
  const tabs = h('div', { class: 'tabs', role: 'tablist' }, TABS.map(([k, l]) => (M.tabBtns[k] = h('button', {
    type: 'button', role: 'tab', id: 'im-tab-' + k, 'aria-controls': 'im-pane-' + k, class: 'tab', onclick: () => setTab(k), dataset: { k } },
    h('span', { text: l }), h('span', { class: 'tc' })))));
  M.pFiles = h('div', { class: 'pane', role: 'tabpanel', id: 'im-pane-files', 'aria-labelledby': 'im-tab-files' });
  M.pDetails = h('div', { class: 'pane', role: 'tabpanel', id: 'im-pane-details', 'aria-labelledby': 'im-tab-details' });
  M.pDesc = h('div', { class: 'pane', role: 'tabpanel', id: 'im-pane-desc', 'aria-labelledby': 'im-tab-desc' });
  M.body = h('div', { class: 'info-body' }, M.pFiles, M.pDetails, M.pDesc);
  M.dialog = h('div', { class: 'dialog item-dlg', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Item details', tabindex: '-1' },
    h('div', { class: 'car-wrap' }, M.car.el),
    h('div', { class: 'info' }, M.head, tabs, M.body),
    h('button', { class: 'icon-btn close', type: 'button', 'aria-label': 'Close', onclick: closeItem }, icon('x')));
  M.ov.append(M.dialog);
  backdropClose(M.ov, closeItem);
  M.layer = {
    lock: true, root: M.dialog, close: closeItem,
    key(e) {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return false;
      const focusedTab = document.activeElement?.closest?.('.tabs .tab');
      if (focusedTab) {
        const ks = TABS.map(([k]) => k);
        const i = ks.indexOf(focusedTab.dataset.k);
        const next = ks[(i + (e.key === 'ArrowRight' ? 1 : -1) + ks.length) % ks.length];
        setTab(next);
        M.tabBtns[next]?.focus();
        return true;
      }
      if (e.key === 'ArrowLeft') M.car.go(-1); else M.car.go(1);
      return true;
    },
  };
  M.rows = new Map();
}
function setTab(k, resetScroll = true) {
  prefs.tab = k; savePrefs();
  for (const [kk, b] of Object.entries(M.tabBtns)) { b.classList.toggle('on', kk === k); b.setAttribute('aria-selected', String(kk === k)); }
  M.pFiles.hidden = k !== 'files'; M.pDetails.hidden = k !== 'details'; M.pDesc.hidden = k !== 'desc';
  // Lazily render tabs only when visible so opening an item with 100+ linked assets never stalls the open frame.
  if (S.detail) {
    if (k === 'files' && M.dirtyFiles) { M.dirtyFiles = false; renderFiles(); }
    else if (k === 'details' && M.dirtyDetails) { M.dirtyDetails = false; renderDetails(); }
    else if (k === 'desc' && M.dirtyDesc) { M.dirtyDesc = false; renderDesc(); }
  }
  if (resetScroll) { M.body.scrollTop = 0; M.dialog.scrollTop = 0; }
}

function stubDetail(id) {
  const s = S.items.find((x) => x.id === id);
  return {
    ...(s || { id, name: 'Loading...', is_adult: false, favorite: false, delisted: false, has_update: false, labels: [] }),
    _stub: true, description: null, description_en: null, tags: [], images: s?.thumb_url ? [s.thumb_url] : [],
    downloadables: [], local_files: [], avatars: [], assets: [], more_by_shop: [], features: {}, note: '', aliases: [],
  };
}

let openStubTimer = 0;
async function openItem(id, { fromUrl = false } = {}) {
  id = String(id);
  if (!fromUrl && S.q) noteSearch(S.q);
  buildItemModal();
  clearTimeout(openStubTimer);
  const wasOpen = S.openId !== null;
  S.openId = id;
  touchDetail();
  if (!fromUrl) setUrl({ id }, wasOpen ? 'replace' : 'push');
  if (!wasOpen) pushLayer(M.layer);
  M.imgKey = null; M.filesKey = null; M.detailsKey = null; M.descKey = null;
  // Delay showing the stub briefly so local fetches (<10ms) render the final layout directly without a jump.
  let shown = wasOpen;
  const focusModal = () => { if (!wasOpen && !M.dialog.contains(document.activeElement)) M.dialog.focus({ preventScroll: true }); };
  openStubTimer = setTimeout(() => {
    if (S.openId !== id) return;
    S.detail = stubDetail(id);
    M.dialog.classList.add('loading');
    renderModal(true);
    M.body.scrollTop = 0; M.dialog.scrollTop = 0;
    if (!shown) { shown = true; showOv(M.ov); setTimeout(focusModal, 30); }
  }, 80);
  try {
    const d = await api('/api/items/' + ipath(id));
    clearTimeout(openStubTimer);
    if (S.openId !== id) return;
    S.detail = d;
    M.dialog.classList.remove('loading');
    renderModal(true);
    M.body.scrollTop = 0; M.dialog.scrollTop = 0;
    if (!shown) { shown = true; showOv(M.ov); setTimeout(focusModal, 30); }
    patchCard(d);
  } catch {
    clearTimeout(openStubTimer);
    if (S.openId === id) closeItem();
  }
}
function closeItem() {
  if (S.openId === null) return;
  if (history.state && history.state.bmModal) history.back();
  else { hideItem(); setUrl({ id: '' }, 'clear'); }
}
function hideItem() {
  clearTimeout(openStubTimer);
  M.car?.stop?.();
  if (S.openId === null) return;
  S.openId = null; S.detail = null;
  if (FP.key === 'item-labels') closeFloat();
  removeLayer(M.layer); hideOv(M.ov);
}

// Counts local changes to the open item. A refresh GET that started before the latest change would
// bring back the older state, so its response is dropped (and fetched again once).
let detailSeq = 0;
const touchDetail = () => { detailSeq++; };
const refreshOpen = debounce(async () => {
  const id = S.openId;
  if (id === null) return;
  const seq = detailSeq;
  try {
    const d = await api('/api/items/' + ipath(id), { quiet: true });
    if (S.openId !== id) return;
    if (seq !== detailSeq) { refreshOpen(); return; }
    S.detail = d; renderModal(false); patchCard(d);
  } catch (e) {
    // Deleted or removed meanwhile: close quietly. Other errors are transient.
    if (e?.status === 404 && S.openId === id) { S.ids.delete(id); closeItem(); }
  }
}, 250);

// Linking/unlinking changes the other item's count too; hidden items aren't counted.
function bumpRelCount(id, by, from) {
  if (from?.hidden) return;
  const i = S.indexById.get(id);
  if (i === undefined) return;
  S.items[i].related_count = Math.max(0, (S.items[i].related_count || 0) + by);
  if (cells[i]) replaceCell(i);
}
function setDetail(d, rerender = true) {
  touchDetail();
  S.detail = d;
  if (rerender) renderModal(false);
  patchCard(d);
}

function renderModal(full) {
  const d = S.detail;
  if (!d || !M.ov) return;
  const scrollTop = M.body.scrollTop;
  const activeTab = prefs.tab in M.tabBtns ? prefs.tab : 'files';
  const renaming = M.head?.contains(document.activeElement) && document.activeElement.tagName === 'INPUT';
  if (full || !renaming) renderHead();
  const key = d.id + '|' + (d.images || []).join('|');
  if (key !== M.imgKey) { M.imgKey = key; M.car.set(d.images, d.thumb_url); }
  M.car.setAdult(d.is_adult);
  const fKey = JSON.stringify([d.id, d._stub, d.source, d.has_update, d.folder, d.downloadables, d.local_files, S.status?.logged_in === true, refreshingItems.has(d.id)]);
  if (full || fKey !== M.filesKey) { M.filesKey = fKey; M.dirtyFiles = true; }
  const editing = M.pDetails.contains(document.activeElement) && /^(INPUT|TEXTAREA)$/.test(document.activeElement.tagName);
  const dKey = JSON.stringify([d.id, d._stub, d.shop_name, d.shop_name_en, d.avatars, d.assets, d.tags, d.note, d.aliases, d.more_by_shop]);
  if (full || (!editing && dKey !== M.detailsKey)) { M.detailsKey = dKey; M.dirtyDetails = true; }
  const descKey = JSON.stringify([d.id, d._stub, d.description, d.description_en]);
  if (full || descKey !== M.descKey) { M.descKey = descKey; M.dirtyDesc = true; }
  { const n = (d.downloadables?.length || 0) + (d.local_files?.length || 0); M.tabBtns.files.querySelector('.tc').textContent = n ? String(n) : ''; }
  setTab(activeTab, full);
  if (!full) M.body.scrollTop = scrollTop;
}

function renderHead() {
  const d = S.detail;
  if (!d || !M.head) return;
  const main = itemName(d);
  M.dialog?.setAttribute('aria-label', main);
  // Under a short avatar name: the full title, then the title in the other language.
  const otherLang = prefs.english ? d.name : (d.name_en ? enTitle(d.name, d.name_en) : null);
  const subs = [...new Set([fullName(d), otherLang])].filter((t) => t && t !== main);
  const shop = shopName(d);

  // Inline quiet metadata on the byline (category, published date, wishes).
  const byMeta = [];
  if (d.category) byMeta.push(h('span', { class: 'by-item', text: d.category }));
  const pub = fmtDate(d.published_at);
  if (pub) byMeta.push(h('span', { class: 'by-item', title: 'Published', text: pub }));
  if (d.wish_count != null) byMeta.push(h('span', { class: 'by-item by-wish tnum', title: plural(d.wish_count, 'wish', 'wishes') }, icon('heart'), h('span', { text: d.wish_count.toLocaleString() })));

  // Clickable package ID with hover/click copy popover.
  let idTipTimer = 0;
  const idBtn = h('button', {
    type: 'button', class: 'idtag mono', 'aria-label': `Copy ID ${d.id}`, dataset: { tip: 'Copy ID' },
    onclick: async () => {
      try {
        if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(d.id);
        else {
          const t = h('textarea', { value: d.id, style: 'position:fixed;opacity:0' });
          document.body.append(t); t.select(); document.execCommand('copy'); t.remove();
        }
        clearTimeout(idTipTimer);
        idBtn.dataset.tip = 'Copied!';
        idBtn.classList.add('copied');
        idTipTimer = setTimeout(() => { idBtn.dataset.tip = 'Copy ID'; idBtn.classList.remove('copied'); }, 1500);
      } catch {
        toast('error', 'Could not copy ID.');
      }
    },
  }, '#' + d.id);

  // Unified highlights + links strip (price, hidden status, features, external links).
  const chips = [];
  if (d.hidden) chips.push(h('span', { class: 'hchip warn', text: 'Hidden' }));
  if (d.price) chips.push(h('span', { class: 'hchip price', text: d.price }));
  const f = d.features || {};
  if (f.face_tracking) chips.push(h('span', { class: 'hchip feat', text: 'Face tracking' }));
  if (f.quest) chips.push(h('span', { class: 'hchip feat', text: 'Quest' }));
  if (f.mochi) chips.push(h('span', { class: 'hchip feat', text: 'MochiFitter' }));
  const links = [];
  if (d.url) links.push(extLink(d.url, [d.source === 'custom' ? customStoreLabel(d.url) : 'Booth page', icon('external')], 'hchip link'));
  if (d.vrc_avatar) links.push(extLink(d.vrc_avatar, ['VRChat avatar', icon('external')], 'hchip link'));
  if (d.vrc_world) links.push(extLink(d.vrc_world, ['VRChat world', icon('external')], 'hchip link'));

  const favLabel = d.favorite ? 'Remove from favorites' : 'Add to favorites';
  const favBtn = h('button', { type: 'button', class: 'icon-btn fav' + (d.favorite ? ' on' : ''), 'aria-pressed': String(!!d.favorite),
    title: favLabel, 'aria-label': favLabel, disabled: d._stub, onclick: async () => {
      favBtn.disabled = true;
      try { const r = await post('/api/items/' + ipath(d.id), { favorite: !d.favorite }); if (S.openId === d.id) { touchDetail(); S.detail.favorite = r.favorite; renderHead(); } patchCard(r); } catch { /* toasted */ }
      finally { if (favBtn.isConnected) favBtn.disabled = false; }
    } }, icon('star'));
  const hideBtn = h('button', { type: 'button', class: 'icon-btn hide-btn' + (d.hidden ? ' on' : ''), 'aria-pressed': String(!!d.hidden),
    title: d.hidden ? 'Unhide item' : 'Hide item', 'aria-label': d.hidden ? 'Unhide item' : 'Hide item', disabled: d._stub,
    onclick: async () => { hideBtn.disabled = true; await toggleHidden(d); if (hideBtn.isConnected) hideBtn.disabled = false; } }, icon(d.hidden ? 'eye' : 'eyeOff'));

  const lpAddBtn = h('button', { type: 'button', class: 'lp-add', title: 'Add or remove labels', 'aria-haspopup': 'true', 'aria-expanded': 'false', disabled: d._stub, dataset: { fkey: 'item-labels' },
    onclick: (e) => openLabelPicker(e.currentTarget, [S.detail], 'item-labels') },
    icon(d.labels?.length ? 'plus' : 'tag'), h('span', { text: d.labels?.length ? 'Label' : 'Add label' }));

  const sep = () => h('span', { class: 'by-sep', 'aria-hidden': 'true', text: '·' });
  const byParts = [];
  if (shop) {
    byParts.push(h('span', { class: 'by-shop' },
      h('button', { type: 'button', class: 'shop-link', title: 'Search this shop', onclick: () => searchFromModal('shop:' + quoteVal(d.shop_name || shop)) }, h('span', { class: 'by', text: 'by ' }), d.shop_icon ? shopIcon(d.shop_icon, 'by-shop-ic') : null, h('b', { text: shop })),
      d.shop_url ? extLink(d.shop_url, icon('external'), 'ext-mini', { title: `Open ${shop} on Booth`, 'aria-label': `Open ${shop} on Booth` }) : null));
  }
  for (const m of byMeta) { if (byParts.length) byParts.push(sep()); byParts.push(m); }

  fill(M.head,
    h('div', { class: 'title-row' },
      h('div', { class: 'title-col' },
        d._stub ? h('h2', { class: 'title', text: main }) : h('h2', { class: 'title editable', role: 'button', text: main, title: 'Click or press F2 to rename', tabindex: 0,
          onclick: (e) => editTitleInline(e.currentTarget),
          onkeydown: (e) => { if (e.key === 'Enter' || e.key === 'F2' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); editTitleInline(e.currentTarget); } } }),
        subs.length ? h('div', { class: 'subtitles' }, subs.map((t) => h('div', { class: 'subtitle', text: t }))) : null),
      h('div', { class: 'head-acts' },
        d.source === 'custom' && !d._stub ? h('button', { type: 'button', class: 'icon-btn', title: 'Edit item', 'aria-label': 'Edit item', onclick: () => openCustomWizard(d) }, icon('edit')) : null,
        hideBtn,
        favBtn)),
    h('div', { class: 'byline-row' },
      h('div', { class: 'byline-meta' }, byParts),
      idBtn),
    chips.length || links.length ? h('div', { class: 'meta-bar' },
      chips.length ? h('div', { class: 'meta-grp' }, chips) : null,
      links.length ? h('div', { class: 'meta-grp meta-links' }, links) : null) : null,
    h('div', { class: 'lbl-row' },
      itemLabels(d).map((l) => labelPill(l, d._stub ? {} : { onClick: () => showLabel(l), remove: () => removeLabelFrom(S.detail, l) })),
      lpAddBtn),
    d.delisted ? h('div', { class: 'warn-box' }, icon('alert'), h('span', {}, h('b', { text: 'Delisted. ' }), 'This item is no longer available on Booth. Keep your local files safe, they may be impossible to download again.')) : null);
  if (FP.el && FP.key === 'item-labels') {
    FP.anchor = lpAddBtn;
    lpAddBtn.setAttribute('aria-expanded', 'true');
    placeFloat(false);
  }
}

function searchFromModal(q) {
  noteSearch(q);
  if (DP.open) closeDownloads();
  hideItem();
  S.q = q; el.q.value = q; el.qClear.hidden = !q;
  setUrl({ q, id: '' }, 'clear');
  loadItems();
  window.scrollTo({ top: 0 });
}

/* ---------- Files tab ---------- */
function fileRow(d) {
  const name = d.label || d.filename || 'File ' + d.id;
  const nameEl = d.state === 'done' && d.url && safeUrl(d.url)
    ? h('a', { class: 'f-name', href: d.url, target: '_blank', rel: 'noopener noreferrer', text: name })
    : h('span', { class: 'f-name', text: name });
  const sub = h('div', { class: 'f-sub' });
  const barEl = bar(d.bytes_done, d.size);
  barEl.hidden = !(d.state === 'downloading' || d.state === 'queued');
  const row = h('div', { class: 'file st-' + d.state + (d.removed ? ' removed' : ''), dataset: { did: d.id } },
    h('div', { class: 'f-main' },
      h('div', { class: 'f-top' }, nameEl,
        d.is_new ? h('span', { class: 'tag new', text: 'NEW' }) : null,
        d.removed ? h('span', { class: 'tag rm', text: 'removed from Booth' }) : null),
      sub, barEl,
      d.state === 'failed' && d.error ? h('div', { class: 'f-err', text: d.error }) : null),
    h('div', { class: 'f-act' }, fileActions(d)));
  M.rows.set(d.id, { sub, bar: barEl, d });
  fillSub(sub, d, 0);
  row.addEventListener('contextmenu', (e) => showMenu(e, fileMenu(d), { title: name, target: row }));
  return row;
}
function fillSub(sub, d, speed) {
  const parts = [];
  parts.push(h('span', { class: 'st-pill ' + d.state, text: STATE_L[d.state] || d.state }));
  if (d.state === 'downloading') {
    parts.push(d.size ? `${fmtBytes(d.bytes_done)} / ${fmtBytes(d.size)} (${pct(d.bytes_done, d.size)}%)` : fmtBytes(d.bytes_done));
    if (speed > 0) { parts.push(fmtSpeed(speed)); const eta = d.size ? fmtEta((d.size - d.bytes_done) / speed) : ''; if (eta) parts.push(eta + ' left'); }
  } else parts.push(d.size != null ? fmtBytes(d.size) : 'size unknown');
  if (d.filename && d.label && d.filename !== d.label) parts.push(d.filename);
  fill(sub, ...parts.flatMap((p, i) => (i ? [h('span', { class: 'sep', text: '·' }), p] : [p])));
}
/** Downloads need a Booth login; disable the button (with a hint) while not connected. */
function needLogin(b) {
  if (S.status?.logged_in !== true) { b.disabled = true; b.title = 'Connect your Booth account in Settings first.'; }
  return b;
}
function fileActions(d) {
  const btn = (label, ic, fn, cls = '') => h('button', { type: 'button', class: 'btn sm ' + cls, onclick: fn }, icon(ic), h('span', { text: label }));
  const act = (a) => (e) => fileAction(d, a, e.currentTarget);
  switch (d.state) {
    case 'available': return d.removed ? [] : [needLogin(btn('Download', 'download', act('download'), 'primary')), btn('Ignore', 'eyeOff', act('ignore'), 'ghost')];
    case 'queued': case 'downloading': return [btn('Cancel', 'x', act('cancel'))];
    case 'failed': return d.removed ? [] : [needLogin(btn('Retry', 'retry', act('download'), 'primary')), btn('Ignore', 'eyeOff', act('ignore'), 'ghost')];
    case 'ignored': return d.removed ? [] : [btn('Unignore', 'eye', act('unignore'))];
    case 'done': return [btn('Show in folder', 'folder', act('reveal')), btn('Delete local copy', 'trash', async (e) => {
      const b = e.currentTarget;
      const msg = d.removed
        ? `"${d.label || d.filename || 'This file'}" will be deleted from your disk. Booth no longer offers this file, so you won't be able to download it again.`
        : `"${d.label || d.filename || 'This file'}" will be deleted from your disk. You can download it again later if it is still on Booth.`;
      if (await confirmDialog('Delete local copy?', msg, 'Delete', true)) fileAction(d, 'delete', b);
    }, 'ghost danger-t')];
    default: return [];
  }
}
function fileMenu(d) {
  const act = (a) => () => fileAction(d, a);
  const connected = S.status?.logged_in === true;
  const need = connected ? {} : { disabled: true, hint: 'Connect your Booth account in Settings first.' };
  const name = d.filename || d.label;
  return [
    d.state === 'available' && !d.removed && { label: 'Download', icon: 'download', run: act('download'), ...need },
    d.state === 'failed' && !d.removed && { label: 'Retry', icon: 'retry', run: act('download'), ...need },
    (d.state === 'queued' || d.state === 'downloading') && { label: 'Cancel download', icon: 'x', run: act('cancel') },
    d.state === 'done' && safeUrl(d.url) && { label: 'Open file', icon: 'external', run: () => window.open(safeUrl(d.url), '_blank', 'noopener,noreferrer') },
    d.state === 'done' && { label: 'Show in folder', icon: 'folder', run: act('reveal') },
    '-',
    (d.state === 'available' || d.state === 'failed') && !d.removed && { label: 'Ignore', icon: 'eyeOff', run: act('ignore') },
    d.state === 'ignored' && !d.removed && { label: 'Unignore', icon: 'eye', run: act('unignore') },
    name && { label: 'Copy file name', icon: 'copy', run: () => copyText(name, 'File name copied.') },
    d.state === 'done' && '-',
    d.state === 'done' && { label: 'Delete local copy', icon: 'trash', danger: true, run: async () => {
      const msg = d.removed
        ? `"${d.label || d.filename || 'This file'}" will be deleted from your disk. Booth no longer offers this file, so you won't be able to download it again.`
        : `"${d.label || d.filename || 'This file'}" will be deleted from your disk. You can download it again later if it is still on Booth.`;
      if (await confirmDialog('Delete local copy?', msg, 'Delete', true)) fileAction(d, 'delete');
    } },
  ];
}
async function fileAction(d, action, btn = null) {
  if (btn) btn.disabled = true;
  try {
    const r = await post(`/api/downloadables/${ipath(d.id)}/${action}`);
    const det = S.detail;
    if (det && det.downloadables) {
      const i = det.downloadables.findIndex((x) => x.id === d.id);
      if (i >= 0 && r) {
        if (r.deleted) det.downloadables.splice(i, 1);
        else det.downloadables[i] = { ...det.downloadables[i], ...r };
      }
      renderFiles();
    }
    if (action === 'ignore') {
      toast('info', `Ignored "${d.label || d.filename || 'file'}".`, { label: 'Undo', run: () => fileAction(d, 'unignore') });
    }
    if (action !== 'reveal') refreshOpen();
  } catch { /* toasted */ }
  finally { if (btn && btn.isConnected) btn.disabled = false; }
}

function renderFiles() {
  const d = S.detail;
  const pane = M.pFiles;
  M.rows = new Map();
  if (!d) return;
  const dls = d.downloadables || [];
  const custom = d.source === 'custom';
  const canAll = dls.some((x) => !x.removed && (x.state === 'available' || x.state === 'failed'));
  const allDone = !canAll && dls.length > 0 && dls.every((x) => x.state === 'done' || x.state === 'ignored' || x.removed) && dls.some((x) => x.state === 'done');
  // Custom items have no Booth downloads: just their own files, plus a way to edit them.
  const dlAllBtn = needLogin(h('button', { class: 'btn sm' + (canAll ? ' primary' : ''), type: 'button', disabled: !canAll || d._stub, onclick: async (e) => {
    const b = e.currentTarget; b.disabled = true;
    try { const r = await post(`/api/items/${ipath(d.id)}/download`, {}); toast('success', r?.queued ? `Queued ${plural(r.queued, 'file', 'files')}.` : 'Nothing to download.'); refreshOpen(); } catch { /* toasted */ }
    finally { if (b.isConnected) b.disabled = !canAll || d._stub; }
  } }, icon(allDone ? 'check' : 'download'), h('span', { text: allDone ? 'All downloaded' : 'Download all' })));
  const openDirBtn = h('button', { class: 'btn sm' + (allDone ? ' primary' : ''), type: 'button', disabled: d._stub, onclick: () => post(`/api/items/${ipath(d.id)}/open`).catch(() => {}) }, icon('folder'), h('span', { text: 'Open folder' }));
  const tb = custom ? h('div', { class: 'toolbar' },
    h('button', { class: 'btn primary sm', type: 'button', disabled: d._stub, onclick: () => openCustomWizard(d) }, icon('edit'), h('span', { text: 'Edit item' })),
    h('button', { class: 'btn sm', type: 'button', disabled: d._stub, onclick: () => post(`/api/items/${ipath(d.id)}/open`).catch(() => {}) }, icon('folder'), h('span', { text: 'Open folder' })))
  : h('div', { class: 'toolbar' },
    allDone ? openDirBtn : dlAllBtn,
    allDone ? dlAllBtn : openDirBtn,
    h('button', { class: 'btn sm', type: 'button', disabled: d._stub || d.source === 'custom' || refreshingItems.has(d.id), title: 'Refetch metadata and images from Booth', onclick: (e) => refreshItem(d.id, e.currentTarget) },
      icon('sync'), h('span', { text: refreshingItems.has(d.id) ? 'Refreshing...' : 'Refresh from Booth' })));
  const upd = d.has_update ? h('div', { class: 'upd-box' }, icon('alert'),
    h('span', {}, h('b', { text: 'Update available. ' }), 'New files were added after you first downloaded this item (marked NEW).'),
    h('button', { class: 'btn sm', type: 'button', onclick: async () => {
      try { const r = await post('/api/items/' + ipath(d.id), { dismiss_update: true }); setDetail(r); } catch { /* toasted */ }
    }, text: 'Dismiss update' })) : null;

  const list = dls.length
    ? h('div', { class: 'files' }, dls.map(fileRow))
    : h('p', { class: 'muted empty-note', text: d._stub ? 'Loading...' : 'No downloadable files are listed for this item.' });
  const locals = (d.local_files || []);
  const localBox = locals.length ? h('div', {},
    h('div', { class: 'lbl sec', text: custom ? 'Files' : 'Local extra files' }),
    h('div', { class: 'files' }, locals.map((f) => h('div', { class: 'file st-done', oncontextmenu: (e) => showMenu(e, [
      safeUrl(f.url) && { label: 'Open file', icon: 'external', run: () => window.open(safeUrl(f.url), '_blank', 'noopener,noreferrer') },
      { label: 'Open folder', icon: 'folder', run: () => post(`/api/items/${ipath(d.id)}/open`).catch(() => {}) },
      '-',
      { label: 'Copy file name', icon: 'copy', run: () => copyText(f.name, 'File name copied.') },
    ], { title: f.name, target: e.currentTarget }) },
      h('div', { class: 'f-main' }, h('div', { class: 'f-top' },
        safeUrl(f.url) ? h('a', { class: 'f-name', href: f.url, target: '_blank', rel: 'noopener noreferrer', text: f.name }) : h('span', { class: 'f-name', text: f.name })),
      h('div', { class: 'f-sub' }, fmtBytes(f.size), f.path && f.path !== f.name ? [h('span', { class: 'sep', text: '·' }), h('span', { class: 'mono', text: f.path })] : null)))))) : null;
  const folder = d.folder ? h('div', { class: 'muted small mono folder-path', text: d.folder }) : null;
  if (custom) {
    fill(pane, tb, localBox || h('p', { class: 'muted empty-note', text: 'This item has no files yet. Use Edit item to add some.' }), folder);
    return;
  }
  fill(pane, tb, upd, h('div', { class: 'lbl sec', text: 'Downloadable files' }), list, localBox, folder);
}
function onModalDownload(e) {
  const d = S.detail;
  if (!d || S.openId !== String(e.item_id)) return;
  const f = (d.downloadables || []).find((x) => x.id === e.id);
  if (!f) { refreshOpen(); return; }
  const changed = f.state !== e.state;
  f.state = e.state; f.bytes_done = e.bytes_done ?? f.bytes_done;
  if (e.size != null) f.size = e.size;
  if (e.filename) f.filename = e.filename;
  f.error = e.error ?? null;
  if (changed) { renderFiles(); if (e.state === 'done' || e.state === 'failed') refreshOpen(); return; }
  const r = M.rows.get(f.id);
  if (r) { fillSub(r.sub, f, e.speed_bps || 0); setBar(r.bar, f.bytes_done, f.size); }
}

/* ---------- Details tab ---------- */
function relTile(m, extra) {
  const t = h('button', { class: 'rel' + (m.is_adult ? ' adult' : ''), type: 'button', title: fullName(m), onclick: () => openItem(m.id) },
    thumbImg(m.thumb_url, 'rel-th'),
    h('span', { class: 'rel-t' }, h('span', { class: 'rel-name', text: itemName(m) }), shopName(m) ? h('span', { class: 'rel-shop', text: shopName(m) }) : null));
  t.addEventListener('contextmenu', (e) => showMenu(e, itemMenu(m, { extra }), { title: itemName(m), target: t }));
  return t;
}
// One details section: a header (title, count, actions on the right) above its content.
function dsec(title, opts, ...kids) {
  const { count, action } = opts || {};
  return h('section', { class: 'dsec' },
    h('header', { class: 'dsec-h' }, h('h3', { text: title }), count ? h('span', { class: 'count-pill', text: String(count) }) : null,
      action ? h('div', { class: 'dsec-a' }, action) : null),
    kids);
}
// Search-as-you-type picker to link another library item (by name, id or Booth link).
function linkPicker(d) {
  const linked = new Set([...(d.avatars || []), ...(d.assets || [])].map((m) => m.id));
  const listId = 'lp-list-' + (++dlgUid);
  const input = h('input', { type: 'text', class: 'in', placeholder: 'Link an item: search by name, or paste an id or Booth link',
    'aria-label': 'Link an item', autocomplete: 'off', spellcheck: 'false', role: 'combobox', 'aria-expanded': 'false', 'aria-autocomplete': 'list', 'aria-controls': listId });
  const list = h('div', { id: listId, class: 'picker-list', role: 'listbox', hidden: true });
  let results = [], active = -1, ctl = null, done = false;
  const open = (v) => { list.hidden = !v; input.setAttribute('aria-expanded', String(v)); if (!v) input.removeAttribute('aria-activedescendant'); };
  function draw() {
    if (!input.value.trim()) { open(false); return; }
    fill(list, results.length ? results.map((m, i) => h('button', {
      id: `${listId}-o-${i}`, type: 'button', role: 'option', class: 'picker-opt' + (i === active ? ' on' : ''), disabled: linked.has(m.id),
      'aria-selected': String(i === active), onpointerdown: (e) => e.preventDefault(), onclick: () => pick(m),
    }, thumbImg(m.thumb_url, 'mini-th'), h('span', { class: 'po-t' }, h('span', { class: 'po-n', text: itemName(m) }),
      h('span', { class: 'po-s', text: [shopName(m), m.is_avatar ? 'Avatar' : 'Asset'].filter(Boolean).join(' · ') })),
      linked.has(m.id) ? h('span', { class: 'tag', text: 'linked' }) : null))
      : h('div', { class: 'picker-empty', text: done ? 'No matching item in your library.' : 'Searching...' }));
    if (active >= 0 && results[active]) input.setAttribute('aria-activedescendant', `${listId}-o-${active}`);
    else input.removeAttribute('aria-activedescendant');
    open(true);
  }
  async function pick(m) {
    if (!m || linked.has(m.id)) return;
    try {
      const r = await post(`/api/items/${ipath(d.id)}/relations`, { action: 'add', target: m.id });
      setDetail(r); bumpRelCount(m.id, 1, r); toast('success', `Linked "${itemName(m)}".`);
    } catch { /* toasted */ }
  }
  const lookup = debounce(async () => {
    const v = input.value.trim();
    ctl?.abort();
    if (!v) { results = []; draw(); return; }
    const idm = v.match(BOOTH_ITEM_RE);
    const id = idm ? idm[1] : (/^\d+$/.test(v) ? v : null);
    const p = new URLSearchParams({ q: id ? 'id:' + id : v, adult: 'show', sort: 'name', order: 'asc' });
    ctl = new AbortController();
    let r;
    try { r = await api('/api/items?' + p, { signal: ctl.signal, quiet: true }); } catch { return; }
    // Name matches first, then shop matches, then the rest (tags, descriptions, aliases).
    const lv = v.toLowerCase();
    const has = (x) => (x || '').toLowerCase().includes(lv);
    const rank = (m) => (has(m.name) || has(m.name_en) ? 0 : has(m.shop_name) || has(m.shop_name_en) ? 1 : 2);
    results = (r?.items || []).filter((m) => m.id !== d.id).map((m, i) => [rank(m), i, m])
      .sort((a, b) => a[0] - b[0] || a[1] - b[1]).slice(0, 8).map((x) => x[2]);
    active = results.findIndex((m) => !linked.has(m.id));
    done = true; draw();
  }, 150);
  function syncActive() {
    const opts = list.querySelectorAll('.picker-opt');
    opts.forEach((b, i) => {
      const on = i === active;
      b.classList.toggle('on', on);
      b.setAttribute('aria-selected', String(on));
      if (on) { b.scrollIntoView({ block: 'nearest' }); input.setAttribute('aria-activedescendant', b.id); }
    });
  }
  input.addEventListener('input', () => {
    done = false;
    if (!input.value.trim()) { results = []; active = -1; open(false); }
    else if (!results.length) draw();
    lookup();
  });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      if (!results.length) return;
      e.preventDefault();
      const step = e.key === 'ArrowDown' ? 1 : -1;
      for (let k = 0, i = active; k < results.length; k++) { i = (i + step + results.length) % results.length; if (!linked.has(results[i].id)) { active = i; break; } }
      syncActive();
    } else if (e.key === 'Enter') { e.preventDefault(); pick(results[active]); }
    else if (e.key === 'Escape' && !list.hidden) { e.preventDefault(); e.stopPropagation(); open(false); }
  });
  input.addEventListener('blur', () => open(false));
  input.addEventListener('focus', () => { if (input.value.trim()) draw(); });
  return h('div', { class: 'picker' }, h('span', { class: 'picker-ic' }, icon('link')), input, list);
}
function renderDetails() {
  const d = S.detail;
  const pane = M.pDetails;
  if (!d) return;

  // Linked items (relations), with the picker to add more.
  const unlinkItem = (m) => ['-', { label: 'Unlink from this item', icon: 'unlink', danger: true, run: async () => {
    if (!await confirmDialog('Unlink item?', `Remove the link between "${itemName(d)}" and "${itemName(m)}"?`, 'Unlink', true)) return;
    try { const r = await post(`/api/items/${ipath(d.id)}/relations`, { action: 'remove', target: m.id }); setDetail(r); bumpRelCount(m.id, -1, r); toast('success', 'Unlinked.'); } catch { /* toasted */ }
  } }];
  const av = d.avatars || [], as = d.assets || [];
  const group = (label, list) => (list.length ? h('div', { class: 'rel-group' }, label ? h('div', { class: 'sublbl', text: label }) : null,
    h('div', { class: 'rel-grid' }, list.map((m) => relTile(m, unlinkItem(m))))) : null);
  const both = av.length && as.length;
  const relTitle = both ? 'Linked items' : av.length ? 'Designed for' : as.length ? 'Compatible assets' : (d.is_avatar ? 'Compatible assets' : 'Designed for');
  const linkedSec = dsec(relTitle, {
    count: av.length + as.length,
    action: av.length || as.length ? h('button', { type: 'button', class: 'btn sm ghost', onclick: () => searchFromModal('rel:' + d.id) }, 'Show all') : null,
  },
    both ? [group('Designed for', av), group('Compatible assets', as)] : [group(null, av), group(null, as)],
    !av.length && !as.length ? h('p', { class: 'muted small', text: d.is_avatar ? 'No assets are linked to this avatar yet.' : 'Not linked to an avatar yet.' }) : null,
    d._stub ? null : linkPicker(d),
    h('p', { class: 'muted small hint', text: 'Links are found from item names and descriptions. Add missing ones above; right-click a linked item to unlink it.' }));

  const tags = d.tags || [];
  const tagsSec = dsec('Tags', { count: tags.length }, tags.length
    ? h('div', { class: 'tagrow' }, tags.map((t) => h('button', { type: 'button', class: 'tagpill', text: t, onclick: () => searchFromModal('tag:' + quoteVal(t)),
      oncontextmenu: (e) => showMenu(e, [
        { label: 'Show items with this tag', icon: 'tag', run: () => searchFromModal('tag:' + quoteVal(t)) },
        { label: 'Hide items with this tag', icon: 'minus', run: () => searchFromModal('-tag:' + quoteVal(t)) },
        '-',
        { label: 'Copy tag', icon: 'copy', run: () => copyText(t, 'Tag copied.') },
      ], { title: t, target: e.currentTarget }) })))
    : h('p', { class: 'muted small', text: 'No tags.' }));

  const noteSaved = h('span', { class: 'muted small saved', text: '' });
  const note = h('textarea', { class: 'note', rows: 3, maxlength: 20000, placeholder: 'Private notes about this item...', 'aria-label': 'Note', value: d.note || '' });
  note.addEventListener('blur', async () => {
    const det = S.detail;
    if (!det || det.id !== d.id || note.value === (det.note || '')) return;
    try {
      const r = await post('/api/items/' + ipath(d.id), { note: note.value });
      if (S.detail && S.detail.id === d.id) { touchDetail(); S.detail.note = r?.note ?? note.value; }
      noteSaved.textContent = 'Saved'; setTimeout(() => { noteSaved.textContent = ''; }, 1500);
    } catch { /* toasted */ }
  });
  const aliases = chipEditor({
    values: d.aliases || [], placeholder: 'Add an alias, press Enter', onChange: async (list) => {
      try { const r = await post('/api/items/' + ipath(d.id), { aliases: list }); if (S.detail && S.detail.id === d.id) { touchDetail(); S.detail.aliases = r?.aliases ?? list; } } catch { /* toasted */ }
    },
  });
  const notesSec = dsec('Your notes', { action: noteSaved }, note,
    h('div', { class: 'sublbl', text: 'Aliases' }), aliases,
    h('p', { class: 'muted small hint', text: 'Alternative names that make this item easier to find in search.' }));

  const more = d.more_by_shop || [];
  const moreSec = more.length ? dsec('More from ' + (shopName(d) || 'this shop'), {
    action: d.shop_name ? h('button', { type: 'button', class: 'btn sm ghost', onclick: () => searchFromModal('shop:' + quoteVal(d.shop_name)) }, 'Show all') : null,
  }, h('div', { class: 'rel-grid' }, more.map((m) => relTile(m)))) : null;

  fill(pane, linkedSec, moreSec, tagsSec, notesSec);
}

/* ---------- Description tab ---------- */
const URL_RE = /https?:\/\/[^\s<>"'`「」『』（）【】、。]+/g;
const BOOTH_ITEM_RE = /^https?:\/\/(?:[\w-]+\.)?booth\.pm\/(?:[a-z]{2}(?:-[a-z]+)?\/)?items\/(\d+)/i;
function linkify(text) {
  const frag = document.createDocumentFragment();
  let last = 0;
  for (const m of text.matchAll(URL_RE)) {
    let url = m[0];
    const trail = url.match(/[.,;:!?)\]}]+$/);
    if (trail) url = url.slice(0, -trail[0].length);
    if (m.index > last) frag.append(text.slice(last, m.index));
    const bm = url.match(BOOTH_ITEM_RE);
    if (bm && S.ids.has(bm[1])) {
      const id = bm[1];
      const a = h('a', { class: 'inapp', href: '?id=' + encodeURIComponent(id), title: 'Open in BoothManager', text: url });
      a.addEventListener('click', (e) => { if (e.ctrlKey || e.metaKey || e.shiftKey || e.button) return; e.preventDefault(); openItem(id); });
      frag.append(a);
    } else if (safeUrl(url)) {
      frag.append(h('a', { href: safeUrl(url), target: '_blank', rel: 'noopener noreferrer', text: url }));
    } else frag.append(url);
    last = m.index + url.length;
  }
  if (last < text.length) frag.append(text.slice(last));
  return frag;
}
function renderDesc() {
  const d = S.detail;
  if (!d) return;
  const hasEn = !!d.description_en;
  const useEn = hasEn && (prefs.descEn || (!d.description && hasEn));
  const text = (useEn ? d.description_en : d.description) || '';
  const body = h('div', { class: 'desc' });
  if (text) body.append(linkify(text)); else body.append(h('span', { class: 'muted', text: d._stub ? 'Loading...' : 'No description.' }));
  fill(M.pDesc, 
    hasEn && d.description ? h('div', { class: 'toolbar' }, h('button', { class: 'btn sm', type: 'button', onclick: () => { prefs.descEn = !useEn; savePrefs(); renderDesc(); } },
      useEn ? 'Show original' : 'Show translation'), h('span', { class: 'muted small', text: useEn ? 'Showing the translated description' : 'Showing the original description' })) : null,
    body);
}

/* ============================================================ downloads panel */
const DP = { open: false, data: null, rows: new Map() };
function buildPanel() {
  if (DP.ov) return;
  DP.ov = makeOverlay('panel-ov');
  DP.pause = h('button', { type: 'button', class: 'btn sm', onclick: async () => {
    DP.pause.disabled = true;
    try { await post(DP.data?.paused ? '/api/downloads/resume' : '/api/downloads/pause'); await loadDownloads(); } catch { /* toasted */ }
    finally { renderDlSummary(); }
  } });
  DP.summary = h('div', { class: 'muted small tnum' });
  DP.body = h('div', { class: 'panel-body' });
  DP.retry = h('button', { type: 'button', class: 'btn sm', onclick: async () => {
    DP.retry.disabled = true;
    try { await post('/api/downloads/retry-failed'); await loadDownloads(); } catch { /* toasted */ }
    finally { renderDlSummary(); }
  } }, icon('retry'), h('span', { text: 'Retry failed' }));
  DP.cancelAll = h('button', { type: 'button', class: 'btn sm', onclick: async () => {
      if (await confirmDialog('Cancel all downloads?', 'Every active and queued download will be stopped.', 'Cancel all', true)) {
        DP.cancelAll.disabled = true;
        try { await post('/api/downloads/cancel-all'); await loadDownloads(); } catch { /* toasted */ }
        finally { renderDlSummary(); }
      }
    } }, icon('x'), h('span', { text: 'Cancel all' }));
  const tb = h('div', { class: 'toolbar' },
    DP.pause, DP.retry, DP.cancelAll,
    DP.all = h('button', { type: 'button', class: 'btn sm primary', onclick: async () => {
      if (await confirmDialog('Download everything missing?', 'This queues every file in your library that is not downloaded yet. That can be a lot of data.', 'Download everything')) {
        DP.all.disabled = true;
        try { const r = await post('/api/downloads/all'); toast('success', `Queued ${plural(r?.queued ?? 0, 'file', 'files')}.`); await loadDownloads(); } catch { /* toasted */ }
        finally { renderDlSummary(); }
      }
    } }, icon('download'), h('span', { text: 'Download everything missing' })));
  DP.panel = h('aside', { class: 'panel', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Downloads', tabindex: '-1' },
    h('div', { class: 'panel-head' }, h('div', {}, h('h2', { text: 'Downloads' }), DP.summary),
      h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: closeDownloads }, icon('x'))),
    tb, DP.body);
  DP.ov.append(DP.panel);
  backdropClose(DP.ov, closeDownloads);
  DP.layer = { lock: true, root: DP.panel, close: closeDownloads };
}
function toggleDownloads() { DP.open ? closeDownloads() : openDownloads(); }
function openDownloads() {
  buildPanel();
  if (DP.open) return;
  closePop();
  DP.open = true;
  pushLayer(DP.layer); showOv(DP.ov);
  el.dlBtn.classList.add('on');
  setTimeout(() => { if (DP.open) DP.panel.focus({ preventScroll: true }); }, 30);
  loadDownloads();
}
function closeDownloads() {
  if (!DP.open) return;
  DP.open = false;
  removeLayer(DP.layer); hideOv(DP.ov);
  el.dlBtn.classList.remove('on');
}
async function loadDownloads() {
  try { DP.data = await api('/api/downloads', { quiet: true }); } catch { return; }
  if (DP.open) renderDownloads();
}
const loadDownloadsThrottled = throttleTrailing(loadDownloads, 1200);

function dlRow(r, kind) {
  const name = r.item_display_name || (prefs.english && r.item_name_en ? enTitle(r.item_name, r.item_name_en) : r.item_name);
  const sub = h('div', { class: 'f-sub' });
  const b = (kind === 'active' || kind === 'queued') ? bar(r.bytes_done, r.size) : null;
  const entry = { r, kind, sub, bar: b };
  DP.rows.set(r.id, entry);
  fillDlSub(entry, r.speed_bps);
  const act = [];
  if (kind === 'active' || kind === 'queued') act.push(h('button', { class: 'btn sm', type: 'button', onclick: (e) => dlAct(r, 'cancel', e.currentTarget) }, icon('x'), h('span', { text: 'Cancel' })));
  if (kind === 'failed') {
    act.push(
      h('button', { class: 'btn sm', type: 'button', onclick: (e) => dlAct(r, 'download', e.currentTarget) }, icon('retry'), h('span', { text: 'Retry' })),
      h('button', { class: 'icon-btn sm', type: 'button', title: 'Ignore file', 'aria-label': 'Ignore failed download', onclick: (e) => dlAct(r, 'ignore', e.currentTarget) }, icon('eyeOff')));
  }
  const menu = (e) => showMenu(e, [
    { label: 'Open item', icon: 'open', run: () => openItem(r.item_id) },
    '-',
    (kind === 'active' || kind === 'queued') && { label: 'Cancel download', icon: 'x', run: () => dlAct(r, 'cancel') },
    kind === 'failed' && { label: 'Retry', icon: 'retry', run: () => dlAct(r, 'download') },
    kind === 'failed' && { label: 'Ignore', icon: 'eyeOff', run: () => dlAct(r, 'ignore') },
    kind === 'recent' && { label: 'Show in folder', icon: 'folder', run: () => dlAct(r, 'reveal') },
    '-',
    (r.filename || r.label) && { label: 'Copy file name', icon: 'copy', run: () => copyText(r.filename || r.label, 'File name copied.') },
  ], { title: r.label || r.filename || name, target: e.currentTarget });
  return h('div', { class: 'dl-row ' + kind, dataset: { did: r.id }, oncontextmenu: menu },
    h('button', { class: 'dl-th', type: 'button', 'aria-label': 'Open item', onclick: () => openItem(r.item_id) }, thumbImg(r.thumb_url, 'dl-img')),
    h('div', { class: 'dl-main' },
      h('button', { class: 'dl-item', type: 'button', title: name, onclick: () => openItem(r.item_id), text: name || r.item_id }),
      h('div', { class: 'dl-file', text: r.label || r.filename || 'File ' + r.id }),
      b, sub,
      kind === 'failed' && r.error ? h('div', { class: 'f-err', text: r.error }) : null),
    h('div', { class: 'dl-act' }, act));
}
function fillDlSub(entry, speed) {
  const { r, kind, sub } = entry;
  const parts = [];
  if (kind === 'active') {
    parts.push(r.size ? `${fmtBytes(r.bytes_done)} / ${fmtBytes(r.size)} (${pct(r.bytes_done, r.size)}%)` : fmtBytes(r.bytes_done));
    if (speed > 0) { parts.push(fmtSpeed(speed)); const eta = r.size ? fmtEta((r.size - r.bytes_done) / speed) : ''; if (eta) parts.push(eta + ' left'); }
  } else if (kind === 'queued') parts.push('Waiting' + (r.size ? ' · ' + fmtBytes(r.size) : ''));
  else if (kind === 'recent') { if (r.size != null) parts.push(fmtBytes(r.size)); if (r.downloaded_at) parts.push(fmtTime(r.downloaded_at)); }
  else if (kind === 'failed') parts.push('Failed');
  fill(sub, parts.join(' · '));
}
async function dlAct(r, action, btn = null) {
  if (btn) btn.disabled = true;
  try {
    await post(`/api/downloadables/${ipath(r.id)}/${action}`);
    if (action === 'ignore') {
      toast('info', `Ignored "${r.label || r.filename || 'file'}".`, { label: 'Undo', run: () => dlAct(r, 'unignore') });
    }
    loadDownloads();
  } catch { /* toasted */ }
  finally { if (btn && btn.isConnected) btn.disabled = false; }
}
function renderDownloads() {
  const d = DP.data;
  if (!d) return;
  const scrollTop = DP.body.scrollTop;
  DP.rows = new Map();
  fill(DP.pause, icon(d.paused ? 'play' : 'pause'), h('span', { text: d.paused ? 'Resume' : 'Pause' }));
  const sec = (title, kind, list, emptyText) => h('section', { class: 'dl-sec' },
    h('div', { class: 'lbl sec' }, title, h('span', { class: 'count-pill', text: String(list.length) })),
    list.length ? h('div', { class: 'dl-list' }, list.map((r) => dlRow(r, kind))) : (emptyText ? h('p', { class: 'muted small', text: emptyText }) : null));
  const failed = d.failed || [];
  fill(DP.body,
    d.paused ? h('div', { class: 'warn-box soft' }, icon('pause'), h('span', { text: 'Downloads are paused.' })) : null,
    sec('Active', 'active', d.active || [], 'Nothing is downloading.'),
    sec('Queued', 'queued', d.queued || [], 'Nothing is queued.'),
    failed.length ? sec('Failed', 'failed', failed) : null,
    sec('Recently completed', 'recent', d.recent || [], 'No completed downloads yet.'));
  DP.body.scrollTop = scrollTop;
  renderDlSummary();
}
function renderDlSummary() {
  const s = S.status?.downloads;
  if (!DP.summary) return;
  const d = DP.data;
  const nFailed = s ? s.failed : (d?.failed || []).length;
  const nBusy = s ? s.active + s.queued : (d?.active || []).length + (d?.queued || []).length;
  const paused = !!(s ? s.paused : d?.paused);
  DP.pause.disabled = !nBusy && !paused;
  DP.retry.disabled = !nFailed;
  DP.cancelAll.disabled = !nBusy;
  const connected = S.status?.logged_in === true;
  DP.all.disabled = !connected;
  DP.all.title = connected ? '' : 'Connect your Booth account in Settings first.';
  DP.summary.textContent = s ? `${s.active} active · ${s.queued} queued · ${s.failed} failed` + (s.speed_bps > 0 ? ' · ' + fmtSpeed(s.speed_bps) : '') : '';
}
function onPanelDownload(e) {
  if (!DP.open) return;
  const row = DP.rows.get(e.id);
  if (row && row.kind === 'active' && e.state === 'downloading') {
    row.r.bytes_done = e.bytes_done ?? row.r.bytes_done;
    if (e.size != null) row.r.size = e.size;
    fillDlSub(row, e.speed_bps || 0);
    if (row.bar) setBar(row.bar, row.r.bytes_done, row.r.size);
  } else loadDownloadsThrottled();
}

/* ============================================================ settings */
const ST = { cur: 'account' };
const SECTIONS = [
  ['account', 'Account'], ['interface', 'Interface'], ['downloads', 'Downloads'], ['sync', 'Sync'], ['import', 'Import'],
  ['translation', 'Translation'], ['labels', 'Labels'], ['adult', 'Adult filter'], ['library', 'Library stats'], ['paths', 'Paths'], ['about', 'About'],
];
function buildSettings() {
  if (ST.ov) return;
  ST.ov = makeOverlay('settings-ov');
  ST.saved = h('span', { class: 'saved-note', 'aria-live': 'polite' });
  ST.nav = h('nav', { class: 'set-nav', 'aria-label': 'Settings sections' }, SECTIONS.map(([k, l]) => h('button', { type: 'button', class: 'set-tab', dataset: { k }, onclick: () => showSection(k), text: l })));
  ST.pane = h('div', { class: 'set-pane' });
  ST.dialog = h('div', { class: 'dialog settings-dlg', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Settings', tabindex: '-1' },
    h('div', { class: 'set-head' }, h('h2', { text: 'Settings' }), ST.saved, h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: closeSettings }, icon('x'))),
    h('div', { class: 'set-body' }, ST.nav, ST.pane));
  ST.ov.append(ST.dialog);
  backdropClose(ST.ov, closeSettings);
  ST.layer = { lock: true, root: ST.dialog, close: closeSettings };
}
async function openSettings(section = 'account') {
  buildSettings();
  renderUpdate();
  closePop();
  const hadSettings = !!S.settings;
  const prevJson = hadSettings ? JSON.stringify(S.settings) : null;
  const wasOpen = !!ST.open;
  ST.open = true;
  if (!wasOpen) pushLayer(ST.layer);
  const focusSet = () => {
    if (!wasOpen && ST.open && !ST.dialog.contains(document.activeElement)) {
      (ST.nav.querySelector('.set-tab.on') || ST.dialog).focus({ preventScroll: true });
    }
  };
  if (hadSettings) {
    showSection(section);
    if (!wasOpen) { showOv(ST.ov); setTimeout(focusSet, 30); }
  }
  try { S.settings = await api('/api/settings'); } catch { /* toasted */ }
  if (!ST.open) return;
  if (!hadSettings) {
    showSection(section);
    if (!wasOpen) { showOv(ST.ov); setTimeout(focusSet, 30); }
  } else if (ST.cur === section && JSON.stringify(S.settings) !== prevJson && !ST.pane.contains(document.activeElement)) {
    showSection(section);
  }
}
function closeSettings() {
  adultRevealed = false;
  if (!ST.open) return;
  ST.open = false; removeLayer(ST.layer); hideOv(ST.ov);
}
function showSection(k, { keepScroll = false } = {}) {
  ST.cur = k;
  const prevScroll = keepScroll ? ST.pane.scrollTop : 0;
  for (const b of ST.nav.children) {
    const on = b.dataset.k === k;
    b.classList.toggle('on', on);
    b.setAttribute('aria-current', on ? 'page' : 'false');
    if (on) b.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }
  fill(ST.pane, SECTION_FN[k]());
  ST.pane.scrollTop = prevScroll;
}
let savedTimer = 0;
function flashSaved() {
  ST.saved.textContent = 'Saved';
  clearTimeout(savedTimer);
  savedTimer = setTimeout(() => { ST.saved.textContent = ''; }, 1600);
}
async function saveSetting(patch) {
  try { S.settings = await post('/api/settings', patch); flashSaved(); return true; }
  catch { try { S.settings = await api('/api/settings', { quiet: true }); } catch { /* ignore */ } if (ST.open) showSection(ST.cur); return false; }
}
const saveTranslate = (changes) => {
  const t = S.settings?.translate || {};
  return saveSetting({ translate: { enabled: !!t.enabled, provider: t.provider || 'google', target_lang: t.target_lang || 'EN', local_quality: t.local_quality, local_gpu: t.local_gpu !== false, ...changes } });
};
function field(label, desc, control) {
  // `desc` is text, or a node the caller keeps updating (e.g. a live estimate).
  const d = !desc ? null : desc instanceof Node ? h('div', { class: 'muted small' }, desc) : h('div', { class: 'muted small', text: desc });
  return h('div', { class: 'field' }, h('div', { class: 'f-l' }, h('div', { class: 'f-t', text: label }), d), h('div', { class: 'f-c' }, control));
}
function switchEl(checked, onChange, label) {
  const b = h('button', { type: 'button', class: 'switch', role: 'switch', 'aria-checked': String(!!checked), 'aria-label': label }, h('span', { class: 'knob' }));
  b.addEventListener('click', () => { checked = !checked; b.setAttribute('aria-checked', String(checked)); onChange(checked); });
  return b;
}
const secTitle = (t, sub) => [h('h3', { class: sub ? 'set-title' : 'set-title solo', text: t }), sub ? h('p', { class: 'muted set-sub', text: sub }) : null];

function secAccount() {
  const s = S.settings || {};
  const st = S.status || {};
  const hasCookie = s.has_cookie ?? st.has_cookie;
  const logged = s.logged_in ?? st.logged_in;
  let cls = 'bad', label = 'Not connected';
  if (hasCookie && logged === true) { cls = 'ok'; label = 'Connected to Booth'; }
  else if (hasCookie && logged === false) { cls = 'bad'; label = 'Session invalid or expired'; }
  else if (hasCookie) { cls = 'neutral'; label = 'Cookie saved, not verified yet'; }
  const input = h('input', { type: 'password', class: 'in', placeholder: 'Paste the _plaza_session_nktz7u value', autocomplete: 'off', spellcheck: 'false', 'aria-label': 'Session cookie' });
  const msg = h('div', { class: 'form-msg', 'aria-live': 'polite' });
  const save = h('button', { type: 'button', class: 'btn primary', text: 'Validate & save', disabled: true });
  input.addEventListener('input', () => { save.disabled = !input.value.trim(); });
  const submit = async () => {
    const v = input.value.trim();
    if (!v) { msg.className = 'form-msg err'; msg.textContent = 'Paste your session cookie first.'; return; }
    save.disabled = true; msg.className = 'form-msg'; msg.textContent = 'Validating with Booth...';
    try {
      const r = await post('/api/login', { cookie: v }, { quiet: true });
      if (r?.ok && r.logged_in) {
        input.value = '';
        try { S.settings = await api('/api/settings', { quiet: true }); } catch { /* ignore */ }
        loadStatus();
        if (ST.open && ST.cur === 'account') showSection('account');
        return;
      }
      msg.className = 'form-msg err'; msg.textContent = r?.error || 'Booth did not accept this cookie. Make sure you are logged in and copied the full value.';
    } catch (e) { msg.className = 'form-msg err'; msg.textContent = e.message || 'Request failed.'; }
    finally { save.disabled = !input.value.trim(); }
  };
  save.addEventListener('click', submit);
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') submit(); });
  return h('div', {},
    secTitle('Account', 'BoothManager reads your library using your own Booth login session.'),
    h('div', { class: 'status-line' }, h('span', { class: 'dotp ' + cls }), h('b', { text: label }),
      hasCookie && s.cookie_hint ? h('span', { class: 'muted small mono', text: 'cookie ' + s.cookie_hint }) : null,
      hasCookie ? h('button', { type: 'button', class: 'btn sm ghost danger-t', onclick: async (e) => {
        const b = e.currentTarget;
        if (!await confirmDialog('Log out?', 'The stored session cookie will be removed from this PC. Your downloaded files stay.', 'Log out', true)) return;
        b.disabled = true;
        try { await post('/api/logout'); S.settings = await api('/api/settings', { quiet: true }); loadStatus(); showSection('account'); } catch { if (b.isConnected) b.disabled = false; }
      }, text: 'Log out' }) : null),
    h('div', { class: 'lbl sec', text: 'Session cookie' }),
    h('div', { class: 'row' }, input, save), msg,
    h('div', { class: 'lbl sec', text: 'How to get your cookie' }),
    h('ol', { class: 'howto' },
      h('li', {}, 'Log in at ', extLink('https://booth.pm', 'booth.pm'), ' in your browser.'),
      h('li', {}, 'Open the developer tools with ', h('kbd', { text: 'F12' }), '.'),
      h('li', {}, 'Go to ', h('b', { text: 'Application' }), ' (Chrome / Edge) or ', h('b', { text: 'Storage' }), ' (Firefox), then ', h('b', { text: 'Cookies' }),
        ' and pick ', h('code', { text: 'https://accounts.booth.pm' }), ' (or ', h('code', { text: 'https://booth.pm' }), ').'),
      h('li', {}, 'Copy the value of ', h('code', { text: '_plaza_session_nktz7u' }), ' and paste it above.')),
    h('p', { class: 'note-box' }, icon('check'), h('span', { text: 'The cookie stays on this PC, inside the database folder next to BoothManager. It is only ever sent to booth.pm.' })));
}

function secDownloads() {
  const s = S.settings || {};
  const opts = [
    ['all', 'All missing files', 'After every sync, download everything that is not on disk yet.'],
    ['new_items', 'New items only', 'Only download items you have never downloaded anything from. Updates to old items wait for you.'],
    ['off', 'Off', 'Never download automatically. You pick what to download.'],
  ];
  const radios = h('div', { class: 'radios', role: 'radiogroup', 'aria-label': 'Automatic downloads' }, opts.map(([v, l, d]) => {
    const inp = h('input', { type: 'radio', name: 'auto_dl', value: v, checked: s.auto_download === v });
    inp.addEventListener('change', () => saveSetting({ auto_download: v }));
    return h('label', { class: 'radio' }, inp, h('span', {}, h('b', { text: l }), h('span', { class: 'muted small', text: d })));
  }));
  const out = h('span', { class: 'tnum range-out', text: String(s.max_downloads ?? 3) });
  const range = h('input', { type: 'range', min: 1, max: 8, step: 1, value: s.max_downloads ?? 3, 'aria-label': 'Maximum parallel downloads' });
  const commit = debounce(() => saveSetting({ max_downloads: +range.value }), 400);
  range.addEventListener('input', () => { out.textContent = range.value; commit(); });
  return h('div', {}, secTitle('Downloads'),
    h('div', { class: 'lbl sec', text: 'Automatic downloads' }), radios,
    h('div', { class: 'lbl sec', text: 'Speed' }),
    field('Parallel downloads', 'How many files are downloaded at the same time (1 to 8).', h('div', { class: 'row range-row' }, range, out)));
}

function secSync() {
  const s = S.settings || {};
  const num = h('input', { type: 'number', class: 'in narrow', min: 0, max: 168, step: 1, value: s.sync_interval_hours ?? 0, 'aria-label': 'Sync interval in hours' });
  num.addEventListener('change', async () => {
    const v = Math.max(0, Math.min(168, Math.floor(+num.value || 0)));
    num.value = v;
    if (await saveSetting({ sync_interval_hours: v }) && S.settings) num.value = S.settings.sync_interval_hours ?? v;
  });
  return h('div', {}, secTitle('Sync', 'A sync reads your Booth library, gifts and free downloads, then fetches details and images for new items.'),
    field('Sync on start', 'Run a sync whenever BoothManager launches.', switchEl(s.sync_on_start, (v) => saveSetting({ sync_on_start: v }), 'Sync on start')),
    field('Sync interval', 'Hours between automatic syncs while the app is running. 0 turns it off.', h('div', { class: 'row' }, num, h('span', { class: 'muted', text: 'hours' }))),
    h('div', { class: 'row sec' },
      h('button', { type: 'button', class: 'btn', onclick: () => { closeSettings(); startSync(false); }, text: 'Sync now' }),
      h('button', { type: 'button', class: 'btn', onclick: () => { closeSettings(); startSync(true); }, text: 'Full sync' })),
    h('p', { class: 'muted small', text: 'A full sync refetches metadata for every item and can take a while.' }));
}

function secImport() {
  const st = { info: null, mode: 'move' };
  const input = h('input', { type: 'text', class: 'in mono', placeholder: 'e.g. D:\\BoothDownloader or D:\\BoothDownloader\\BoothDownloaderOut', spellcheck: 'false', 'aria-label': 'BoothDownloader folder' });
  const checkBtn = h('button', { type: 'button', class: 'btn', text: 'Check folder' });
  // Opens the Windows folder picker (on this PC, through the local server) and checks the pick right away.
  const browseBtn = h('button', { type: 'button', class: 'btn', title: 'Choose the folder in a file browser' }, icon('folder'), h('span', { text: 'Browse...' }));
  browseBtn.addEventListener('click', async () => {
    browseBtn.disabled = true;
    try {
      const r = await post('/api/pick-folder', { title: 'Choose your BoothDownloader folder', start: input.value.trim().replace(/^"|"$/g, '') });
      if (r?.path) { input.value = r.path; check(); }
    } catch { /* toasted */ }
    finally { browseBtn.disabled = false; }
  });
  const result = h('div', { class: 'import-result', 'aria-live': 'polite' });
  const goBtn = h('button', { type: 'button', class: 'btn primary', text: 'Import', disabled: true });
  const modes = [
    ['move', 'Move (recommended)', 'Moves the item folders into Assets. Instant when the folder is on the same drive as BoothManager, otherwise files are copied and then removed.'],
    ['copy', 'Copy', 'Leaves the BoothDownloader folder untouched. Needs enough free space for a second copy.'],
  ];
  const renderInspect = () => {
    const r = st.info;
    if (!r?.ok) return;
    const count = (r.folders || 0) + (r.zips || 0);
    const li = (t) => h('li', { text: t });
    fill(result, h('ul', { class: 'howto' },
      li(`Folder: ${r.folder}`),
      li(`${r.folders} item folder${r.folders === 1 ? '' : 's'}` + (r.zips ? `, ${r.zips} zipped item${r.zips === 1 ? '' : 's'} (will be extracted)` : '')),
      r.existing ? li(`${r.existing} already exist in Assets: missing files are merged in, nothing is overwritten.`) : null,
      li(r.has_cache ? 'BoothDownloader cache found: files are matched to their Booth downloads.' : 'No BoothDownloader cache: files are matched by name on the next sync.'),
      r.has_web_data ? li('BoothDownloader-web data found: English translations and aliases are imported too.') : null,
      st.mode === 'move' && !r.same_drive ? li('This folder is on a different drive, so "Move" copies every file first. That can take a long time for big libraries.') : null));
    goBtn.disabled = count === 0;
    if (!count) result.append(h('div', { class: 'form-msg err', text: 'No item folders found in this folder.' }));
  };
  const radios = h('div', { class: 'radios', role: 'radiogroup', 'aria-label': 'Import mode' }, modes.map(([v, l, d]) => {
    const inp = h('input', { type: 'radio', name: 'imp_mode', value: v, checked: v === 'move' });
    inp.addEventListener('change', () => { st.mode = v; renderInspect(); });
    return h('label', { class: 'radio' }, inp, h('span', {}, h('b', { text: l }), h('span', { class: 'muted small', text: d })));
  }));
  const check = async () => {
    const p = input.value.trim().replace(/^"|"$/g, '');
    if (!p) { fill(result, h('div', { class: 'form-msg err', text: 'Choose a folder with Browse, or paste its path.' })); return; }
    checkBtn.disabled = true; goBtn.disabled = true;
    fill(result, h('div', { class: 'form-msg', text: 'Checking...' }));
    try {
      const r = await post('/api/import/inspect', { path: p }, { quiet: true });
      st.info = r;
      if (!r?.ok) { fill(result, h('div', { class: 'form-msg err', text: r?.error || 'Not a BoothDownloader folder.' })); return; }
      renderInspect();
    } catch (e) { fill(result, h('div', { class: 'form-msg err', text: e.message || 'Request failed.' })); }
    finally { checkBtn.disabled = false; }
  };
  checkBtn.addEventListener('click', check);
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') check(); });
  input.addEventListener('input', () => { goBtn.disabled = true; });
  goBtn.addEventListener('click', async () => {
    const r = st.info; if (!r?.ok) return;
    const verb = st.mode === 'move' ? 'Move' : 'Copy';
    const ok = await confirmDialog(`${verb} ${(r.folders || 0) + (r.zips || 0)} items?`,
      st.mode === 'move' ? 'The items are moved out of the BoothDownloader folder into BoothManager\'s Assets folder. Existing files in Assets are never overwritten.' : 'The items are copied into BoothManager\'s Assets folder. The original folder is not changed.',
      verb, false);
    if (!ok) return;
    try { await post('/api/import', { path: r.folder, mode: st.mode }); closeSettings(); toast('info', 'Import started. Progress is shown in the top bar.'); loadStatus(); }
    catch { /* toasted */ }
  });
  return h('div', {}, secTitle('Import from BoothDownloader', 'Bring an existing BoothDownloader output folder into BoothManager. Zipped items (AutoZip) are extracted.'),
    h('div', { class: 'lbl sec', text: 'BoothDownloader folder' }),
    h('div', { class: 'row' }, input, browseBtn, checkBtn), result,
    h('div', { class: 'lbl sec', text: 'Mode' }), radios,
    h('div', { class: 'row sec' }, goBtn),
    h('p', { class: 'muted small', text: 'After importing, connect your account and run a sync so BoothManager can check for updates and files you have not downloaded yet.' }));
}

const KEYED = {
  deepl: { name: 'DeepL', field: 'deepl_key', set: 'deepl_key_set', hint: 'Free keys end in :fx and use the free API automatically.' },
  langbly: { name: 'Langbly', field: 'langbly_key', set: 'langbly_key_set', hint: 'Get a key at langbly.com (500,000 characters a month free).' },
};
// Live translation status card (Settings -> Translation). TR.info holds GET /api/translate.
const TR = { el: null, info: null };
async function loadTrInfo() {
  try { TR.info = await api('/api/translate', { quiet: true }); } catch { /* keep the last one */ }
  renderTrStatus();
  renderLocalBox();
}
function renderTrStatus() {
  if (!TR.el || !TR.el.isConnected) return;
  const on = !!((S.settings || {}).translate || {}).enabled;
  const st = S.status?.translate || TR.info?.status || {};
  const miss = TR.info?.missing;
  const missText = miss ? [
    miss.names && plural(miss.names, 'name', 'names'),
    miss.names_redo && plural(miss.names_redo, 'name to re-translate', 'names to re-translate'),
    miss.descriptions && plural(miss.descriptions, 'description', 'descriptions'),
    miss.descriptions_redo && plural(miss.descriptions_redo, 'description to re-translate', 'descriptions to re-translate'),
  ].filter(Boolean).join(', ').replace(/, ([^,]*)$/, ' and $1') : '';
  let head, sub = null, cls = '';
  if (st.running) {
    head = !st.phase ? 'Preparing translation' : st.phase === 'descriptions' ? 'Translating descriptions' : 'Translating names';
    sub = st.waiting || (!st.phase ? 'Getting the translation model ready...' : '') || `${(st.done || 0).toLocaleString()} of ${(st.total || 0).toLocaleString()} texts` + (st.failed ? ` (${st.failed} failed, retried next run)` : '');
    cls = ' busy';
  } else if (!on) {
    head = 'Translation is off';
    sub = missText ? `Untranslated: ${missText}.` : null;
  } else if (st.last_error) {
    head = 'Translation stopped';
    sub = st.last_error + (missText ? `. Still untranslated: ${missText}.` : '');
    cls = ' err';
  } else if (miss && !miss.names && !miss.names_redo && !miss.descriptions && !miss.descriptions_redo) {
    head = 'Everything is translated';
    cls = ' ok';
  } else {
    head = miss ? `To translate: ${missText}` : 'Checking...';
    sub = miss ? 'Translation runs after each sync and import, or right now with Translate now.' : null;
  }
  const when = !st.running && st.last_finished ? `Last run ${fmtTime(st.last_finished)}` + (st.last_count ? `, ${plural(st.last_count, 'text', 'texts')} translated` : '') + '.' : null;
  if (st.running && TR.el._live) {
    const lv = TR.el._live;
    lv.head.textContent = head;
    lv.sub.textContent = sub || '';
    setBar(lv.bar, st.done, st.total);
    return;
  }
  const busy = trBlocked(on, st);
  if (TR.redo) setBlocked(TR.redo, busy);
  if (TR.localDel) setBlocked(TR.localDel, localDelBlocked());
  if (TR.redoDesc) {
    setBlocked(TR.redoDesc, busy || (!miss ? 'Checking...' : !miss.redo_descriptions_texts
      ? (miss.descriptions_redo ? 'All translated descriptions are already queued.' : 'There are no translated descriptions yet.') : ''));
    TR.redoDescNote.textContent = redoDescNote(miss);
  }
  const key = JSON.stringify([!!on, !!st.running, cls, head, sub, when]);
  if (!st.running && TR.el._key === key) return;
  TR.el._key = key;
  const start = h('button', { type: 'button', class: 'btn', disabled: !!busy, title: busy, onclick: async () => {
    try { await post('/api/translate/start'); } catch { /* toasted */ }
  } }, icon('sync'), h('span', { text: st.running ? 'Translating...' : 'Translate now' }));
  if (st.running) {
    const lv = (TR.el._live = {
      head: h('b', { text: head }),
      sub: h('span', { class: 'muted small', text: sub || '' }),
      bar: bar(st.done, st.total),
    });
    fill(TR.el, h('div', { class: 'tr-card' + cls }, h('div', { class: 'tr-main' }, lv.head, lv.sub), start), lv.bar);
  } else {
    TR.el._live = null;
    fill(TR.el, h('div', { class: 'tr-card' + cls },
      h('div', { class: 'tr-main' }, h('b', { text: head }), sub && h('span', { class: 'muted small', text: sub }), when && h('span', { class: 'muted small', text: when })),
      start));
  }
}

const TR_NAMES = { google: 'Google', langbly: 'Langbly', deepl: 'DeepL', local: 'the local LLM' };
// Disables a button and says why in its tooltip; an empty reason enables it again without one.
function setBlocked(b, reason) {
  b.disabled = !!reason;
  b.title = reason || '';
}
// Why the translation actions are unavailable right now ('' when they are available).
function trBlocked(on, st) {
  if (!on) return 'Turn on translation first.';
  if (st.running) return 'A translation run is in progress. This is available again when it finishes.';
  return '';
}
function localDelBlocked() {
  if ((S.status?.translate || TR.info?.status)?.running) return 'The models are in use until the translation run finishes.';
  if (!TR.info?.local?.disk_bytes) return 'Nothing is downloaded yet.';
  return '';
}
const gb = (n) => (n / 1e9).toFixed(1) + ' GB';
// Settings for the local provider: quality tier, GPU, downloaded size. Filled from GET /api/translate -> local.
function renderLocalBox() {
  const box = TR.localBox;
  if (!box || !box.isConnected) return;
  const t = (S.settings || {}).translate || {};
  const L = TR.info?.local;
  if (!L) { fill(box, h('p', { class: 'muted small', text: 'Checking downloaded models...' })); return; }
  const key = JSON.stringify([t.local_quality, t.local_gpu, L]);
  if (box._key === key) return;
  box._key = key;
  const cur = L.tiers.find((x) => x.id === t.local_quality) || L.tiers[0];
  const q = h('select', { class: 'sel', 'aria-label': 'Translation quality', onchange: async () => { await saveTranslate({ local_quality: q.value }); renderLocalBox(); } },
    ...L.tiers.map((x) => h('option', { value: x.id, text: `${x.label} (${gb(x.size)}${x.downloaded ? ', downloaded' : ''})` })));
  q.value = cur.id;
  const pending = (cur.downloaded ? 0 : cur.size) + (L.runtime_downloaded ? 0 : L.runtime_size);
  const dl = pending
    ? `Downloads about ${gb(pending)} in the background the first time it translates, then works offline.`
    : 'Downloaded. Translates offline.';
  TR.localDel = h('button', { type: 'button', class: 'btn ghost danger-t', text: 'Delete models', onclick: async () => {
    if (!await confirmDialog('Delete downloaded models?', `Frees ${fmtBytes(L.disk_bytes)}. The model downloads again the next time it translates.`, 'Delete models', true)) return;
    TR.localDel.disabled = true;
    try { await post('/api/translate/local/delete'); toast('success', 'Local translation models deleted.'); } catch { /* toasted */ }
    loadTrInfo();
  } });
  setBlocked(TR.localDel, localDelBlocked());
  fill(box,
    field('Quality', `${cur.note} ${dl}`, q),
    field('Use graphics card', 'Much faster with a graphics card (any brand). Falls back to the processor when there is none.', switchEl(t.local_gpu !== false, (v) => saveTranslate({ local_gpu: v }), 'Use graphics card')),
    field('Downloaded models', L.disk_bytes ? `${fmtBytes(L.disk_bytes)} on disk.` : 'Nothing downloaded yet.', TR.localDel));
}
// What re-translating all descriptions costs with each provider. Descriptions are long: a library of a few thousand
// items easily holds millions of characters, more than a month of a free DeepL or Langbly quota.
function redoDescCost(provider, chars) {
  const amount = chars ? `about ${chars.toLocaleString()} characters` : 'every description again';
  if (provider === 'deepl') return `This sends ${amount} to DeepL. The free API allows 500,000 characters a month, and DeepL Pro bills every character.`;
  if (provider === 'langbly') return `This sends ${amount} to Langbly and counts against your monthly character quota (500,000 on the free plan).`;
  if (provider === 'google') return `This sends ${amount} to Google's free endpoint, which rate-limits heavy use, so it can take hours and pause in between.`;
  return 'Runs on this PC at no cost, but takes a while for a large library.';
}
function redoDescNote(miss) {
  const t = (S.settings || {}).translate || {};
  if (!miss) return 'Translate all descriptions again with the current provider.';
  if (!miss.redo_descriptions_texts) return miss.descriptions_redo ? 'All translated descriptions are already queued.' : 'No translated descriptions yet.';
  const n = plural(miss.redo_descriptions_texts, 'translated description', 'translated descriptions');
  const chars = miss.redo_descriptions_chars.toLocaleString();
  return KEYED[t.provider]
    ? `${n}, about ${chars} characters. Can use up a lot of your ${TR_NAMES[t.provider]} quota or cost money.`
    : `${n}, about ${chars} characters. Current translations stay until replaced.`;
}

function secTranslation() {
  const t = (S.settings || {}).translate || {};
  TR.el = h('div', { class: 'tr-status', 'aria-live': 'polite' });
  TR.redoDescNote = h('span', { text: redoDescNote(TR.info?.missing) });
  TR.redoDesc = h('button', { type: 'button', class: 'btn' + (KEYED[t.provider] ? ' danger-t' : ''), disabled: !t.enabled || !TR.info?.missing?.redo_descriptions_texts, onclick: async () => {
    const miss = TR.info?.missing || {};
    const name = TR_NAMES[t.provider] || 'the current provider';
    const what = `All ${plural(miss.redo_descriptions_texts || 0, 'translated description is', 'translated descriptions are')} translated again with ${name}. Current translations stay visible until the new ones replace them.`;
    if (!await confirmDialog(KEYED[t.provider] ? 'Re-translate all descriptions? This can be costly' : 'Re-translate all descriptions?',
      `${what} ${redoDescCost(t.provider, miss.redo_descriptions_chars)}`, 'Re-translate descriptions', !!KEYED[t.provider])) return;
    TR.redoDesc.disabled = true;
    try {
      const r = await post('/api/translate/redo-descriptions');
      toast('info', `Re-translating ${plural(r.descriptions, 'description', 'descriptions')}.`);
    } catch { /* toasted */ }
    loadTrInfo();
  } }, icon('sync'), h('span', { text: 'Re-translate' }));
  TR.redo = h('button', { type: 'button', class: 'btn', disabled: !t.enabled, onclick: async () => {
    const name = TR_NAMES[t.provider] || 'the current provider';
    const quota = KEYED[t.provider] ? ` This counts against your ${name} character quota (names are short).` : '';
    if (!await confirmDialog('Re-translate all names?', `All item and shop names are translated again with ${name}. Current translations stay visible until the new ones replace them.${quota}`, 'Re-translate')) return;
    TR.redo.disabled = true;
    try {
      const r = await post('/api/translate/redo-names');
      toast('info', `Re-translating ${plural(r.names, 'name', 'names')}.`);
    } catch { /* toasted */ }
    loadTrInfo();
  } }, icon('sync'), h('span', { text: 'Re-translate' }));
  const root = h('div', {}, secTitle('Translation', 'Translates item names, shop names and descriptions so you can browse in your own language.'),
    TR.el);
  const prov = h('select', { class: 'sel', 'aria-label': 'Translation provider', onchange: async () => {
    await saveTranslate({ provider: prov.value });
    if (ST.open) { showSection('translation', { keepScroll: true }); ST.pane.querySelector('select[aria-label="Translation provider"]')?.focus({ preventScroll: true }); }
  } },
    h('option', { value: 'google', text: 'Google (free, no key)' }),
    h('option', { value: 'langbly', text: 'Langbly' }),
    h('option', { value: 'deepl', text: 'DeepL' }),
    h('option', { value: 'local', text: 'Local LLM (free, offline)' }));
  prov.value = t.provider || 'google';
  const lang = h('input', { type: 'text', class: 'in narrow', value: (t.target_lang || 'en').toUpperCase(), maxlength: 12, 'aria-label': 'Target language code', spellcheck: 'false' });
  lang.addEventListener('change', () => { const v = lang.value.trim().toUpperCase() || 'EN'; lang.value = v; saveTranslate({ target_lang: v }); });
  const k = KEYED[prov.value];
  let keyBox = null;
  if (k) {
    const isSet = !!t[k.set];
    const key = h('input', { type: 'password', class: 'in', placeholder: isSet ? 'A key is saved (hidden)' : `${k.name} API key`, autocomplete: 'off', 'aria-label': `${k.name} API key` });
    const keyBtn = h('button', { type: 'button', class: 'btn', text: 'Save key', disabled: true, onclick: async () => {
      if (!key.value.trim()) return;
      keyBtn.disabled = true;
      if (await saveSetting({ [k.field]: key.value.trim() }) && ST.open) showSection('translation', { keepScroll: true });
      else if (keyBtn.isConnected) keyBtn.disabled = !key.value.trim();
    } });
    key.addEventListener('input', () => { keyBtn.disabled = !key.value.trim(); });
    key.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !keyBtn.disabled) keyBtn.click(); });
    const keyClear = isSet ? h('button', { type: 'button', class: 'btn ghost danger-t', text: 'Remove key', onclick: async () => {
      if (!await confirmDialog(`Remove ${k.name} API key?`, `Your stored ${k.name} key will be deleted. Because it is write-only, you will need to paste it again if you want to keep using ${k.name}.`, 'Remove key', true)) return;
      keyClear.disabled = true;
      if (await saveSetting({ [k.field]: '' }) && ST.open) showSection('translation', { keepScroll: true });
      else if (keyClear.isConnected) keyClear.disabled = false;
    } }) : null;
    keyBox = [
      h('div', { class: 'lbl sec', text: `${k.name} key` }),
      h('div', { class: 'row' }, key, keyBtn, keyClear),
      h('p', { class: 'muted small', text: (isSet ? `A ${k.name} key is stored. ` : `No ${k.name} key stored yet; translation stays paused until you add one. `) + 'The key is write-only and never shown again. ' + k.hint }),
    ];
  }
  TR.localBox = prov.value === 'local' ? h('div', { class: 'local-tr' }) : null;
  add(root, [
    field('Enable translation', 'Translations run in the background after each sync and import, and when items are added.', switchEl(t.enabled, (v) => saveTranslate({ enabled: v }), 'Enable translation')),
    field('Provider', 'Only new texts use a newly chosen provider; existing translations are kept.', prov),
    field('Target language', 'A language code such as EN, DE or FR.', lang),
    keyBox,
    TR.localBox,
    field('Re-translate names', 'Translate all item and shop names again with the current provider. Current translations stay until replaced.', TR.redo),
    field('Re-translate descriptions', TR.redoDescNote, TR.redoDesc),
    h('div', { class: 'lbl sec', text: 'Display' }),
    field('English titles', 'Show translated item and shop names instead of the originals when available.', switchEl(prefs.english, (v) => {
      setEnglish(v); flashSaved();
    }, 'English titles')),
    field('Clean up translated titles', 'Strip storefront noise like [SALE] or [PhysBones compatible] from translated titles.', switchEl(prefs.cleanTitles, (v) => {
      prefs.cleanTitles = v; savePrefs(); refreshNames(); if (DP.open) renderDownloads(); flashSaved();
    }, 'Clean up translated titles')),
    field('Translated descriptions by default', 'Open item descriptions in their translated version when available.', switchEl(prefs.descEn, (v) => {
      prefs.descEn = v; savePrefs(); if (S.detail && !M.pDesc.hidden) renderDesc(); flashSaved();
    }, 'Translated descriptions by default')),
  ]);
  // Render initial card synchronously (using cached info or "Checking...") so fields below don't jump when /api/translate returns.
  queueMicrotask(() => { renderTrStatus(); renderLocalBox(); loadTrInfo(); });
  return root;
}

function secInterface() {
  const uiToggle = (label, desc, key, extra) => field(label, desc, switchEl(prefs[key], (v) => {
    prefs[key] = v; savePrefs(); applyUiPrefs(); extra?.(v); flashSaved();
  }, label));

  const gapSeg = h('div', { class: 'seg', role: 'group', 'aria-label': 'Grid spacing' });
  const drawGap = () => fill(gapSeg, ...[['compact', 'Compact'], ['normal', 'Normal'], ['spacious', 'Spacious']].map(([v, l]) =>
    h('button', { type: 'button', class: 'seg-b' + (prefs.gridGap === v ? ' on' : ''), 'aria-pressed': String(prefs.gridGap === v), onclick: () => {
      if (prefs.gridGap === v) return;
      prefs.gridGap = v; savePrefs(); applyUiPrefs(); drawGap(); flashSaved();
    } }, h('span', { text: l }))));
  drawGap();

  const szOut = h('span', { class: 'range-out tnum', text: prefs.size + 'px' });
  const szIn = h('input', { type: 'range', min: 160, max: 400, step: 10, value: prefs.size, 'aria-label': 'Card size',
    oninput: () => { szOut.textContent = szIn.value + 'px'; applySize(+szIn.value, false); },
    onchange: () => { applySize(+szIn.value, true); flashSaved(); } });

  return h('div', {},
    secTitle('Interface', 'Visual and display preferences for this browser. Changes apply immediately.'),
    h('div', { class: 'lbl sec', text: 'Layout & cards' }),
    field('Grid spacing', 'Space between cards in the library grid.', gapSeg),
    field('Card size', 'Default width of each card (also adjustable in the filter bar).',
      h('div', { class: 'row range-row' }, szIn, szOut)),
    uiToggle('Card accent tint', 'Tint the bottom of each card with a subtle hue from its thumbnail.', 'cardTint'),
    uiToggle('Card hover glow', 'Soft ambient color glow behind cards when hovered or selected.', 'cardGlow'),
    uiToggle('Animate GIF thumbnails', 'Play animated thumbnails when hovering or selecting cards.', 'animGifs'),
    uiToggle('Show label pills on cards', 'Overlay assigned label pills at the bottom of card thumbnails.', 'cardLabels'),
    uiToggle('Show file info on cards', 'Display file count and total size beneath each card.', 'cardStats'),
    uiToggle('Show linked item count on cards', 'Display how many related items (avatars or assets) each item is linked to.', 'cardRels'),
    h('div', { class: 'lbl sec', text: 'Motion' }),
    uiToggle('Reduce motion', 'Disable UI animations and transitions inside BoothManager.', 'reduceMotion'),
    h('div', { class: 'row sec' }, h('button', { type: 'button', class: 'btn', text: 'Reset interface defaults', onclick: () => {
      Object.assign(prefs, {
        size: DEFAULT_PREFS.size, gridGap: DEFAULT_PREFS.gridGap,
        cardTint: DEFAULT_PREFS.cardTint, cardGlow: DEFAULT_PREFS.cardGlow, animGifs: DEFAULT_PREFS.animGifs,
        cardLabels: DEFAULT_PREFS.cardLabels, cardStats: DEFAULT_PREFS.cardStats, cardRels: DEFAULT_PREFS.cardRels,
        reduceMotion: DEFAULT_PREFS.reduceMotion,
      });
      savePrefs();
      applySize(prefs.size, false);
      applyUiPrefs();
      flashSaved();
      showSection('interface', { keepScroll: true });
    } })));
}

let adultRevealed = false;
function secAdult() {
  const s = S.settings || {};
  const n = (s.adult_keywords || []).length;
  // Like a spoiler: the explicit words stay hidden until asked for.
  const editor = chipEditor({ values: s.adult_keywords || [], placeholder: 'Add keyword, press Enter', onChange: (list) => saveSetting({ adult_keywords: list }) });
  // While covered, keep the words out of Tab order and screen readers too.
  editor.inert = !adultRevealed;
  const box = h('div', { class: 'spoiler' + (adultRevealed ? ' shown' : '') },
    editor,
    h('button', { type: 'button', class: 'spoiler-cover', onclick: () => { adultRevealed = true; editor.inert = false; box.classList.add('shown'); box.querySelector('.chip-in')?.focus(); } },
      icon('eye'), h('span', { text: `${plural(n, 'keyword', 'keywords')} hidden. Click to show.` })));
  return h('div', {},
    secTitle('Adult filter', 'Control how 18+ items are detected and displayed.'),
    field('Blur adult thumbnails', 'Blur thumbnails and gallery images of 18+ items until hovered or focused. Independent of the Adult filter in the toolbar.',
      switchEl(prefs.adultBlur, (v) => { prefs.adultBlur = v; savePrefs(); applyUiPrefs(); flashSaved(); }, 'Blur adult thumbnails')),
    h('div', { class: 'lbl sec', text: 'Detection keywords' }),
    h('p', { class: 'muted small', style: 'margin:0 0 10px', text: 'Items matching these keywords are flagged as adult (18+). The Adult filter in the toolbar can then show, hide, or isolate them.' }),
    box,
    h('p', { class: 'muted small', text: 'Changes apply right away.' }));
}

function fmtMoney(n, cur) {
  try { return new Intl.NumberFormat(undefined, { style: 'currency', currency: cur, maximumFractionDigits: 0 }).format(n); }
  catch { return `${Math.round(n).toLocaleString()} ${cur}`; }
}
function secLibrary() {
  const box = h('div', { class: 'stats' }, h('p', { class: 'muted', text: 'Loading...' }));
  api('/api/stats', { quiet: true }).then((st) => {
    if (!st) return;
    const tile = (l, v, sub) => h('div', { class: 'tile' }, h('div', { class: 'tile-v', text: v }), h('div', { class: 'lbl', text: l }), sub ? h('div', { class: 'muted small', text: sub }) : null);
    const spent = Object.entries(st.spent || {});
    const maxBar = (list) => Math.max(1, ...(list || []).map((x) => x.count));
    // withIcon: shop rows, with the shop's icon and translated name.
    const rank = (title, list, onPick, withIcon) => h('div', { class: 'rank' }, h('div', { class: 'lbl', text: title }),
      (list || []).length ? (list || []).slice(0, 10).map((x) => h('button', { type: 'button', class: 'rank-row', title: x.name, onclick: () => onPick(x.name) },
        withIcon ? h('span', { class: 'rk-n rk-shop' }, shopIcon(x.icon, 'rk-ic'), h('span', { text: (prefs.english && x.name_en) || x.name }))
          : h('span', { class: 'rk-n', text: x.name }),
        h('span', { class: 'rk-c tnum', text: String(x.count) }),
        h('span', { class: 'rk-bar' }, h('i', { style: `width:${Math.round((x.count / maxBar(list)) * 100)}%` })))) : h('p', { class: 'muted small', text: 'No data yet.' }));
    fill(box, 
      h('div', { class: 'tiles' },
        tile('Items', (st.items ?? 0).toLocaleString(), `${st.avatars ?? 0} avatars · ${st.assets ?? 0} assets · ${st.custom ?? 0} custom`),
        tile('Downloaded', fmtBytes(st.total_bytes), `${(st.downloaded_files ?? 0).toLocaleString()} of ${(st.file_count ?? 0).toLocaleString()} files`),
        tile('Images', fmtBytes(st.image_bytes)),
        tile('Shops', (st.shops ?? 0).toLocaleString())),
      h('div', { class: 'lbl sec', text: 'Estimated spend' }),
      spent.length ? h('div', { class: 'spend' }, spent.map(([c, n]) => h('div', { class: 'spend-i' }, h('b', { text: fmtMoney(n, c) })))) : h('p', { class: 'muted small', text: 'No price data yet.' }),
      h('p', { class: 'muted small', text: 'Estimated from the current prices on item pages. Free items, gifts you received and items no longer for sale are left out; sales and variations may differ.' }),
      h('div', { class: 'rank-grid' },
        rank('Top shops', st.top_shops, (n) => { closeSettings(); searchFor('shop:' + quoteVal(n)); }, true),
        rank('Top tags', st.top_tags, (n) => { closeSettings(); setQuery('tag:' + quoteVal(n)); })));
  }).catch(() => fill(box, h('p', { class: 'muted', text: 'Could not load statistics.' })));
  return h('div', {}, secTitle('Library stats'), box);
}

function secPaths() {
  const s = S.settings || {};
  const row = (label, value) => {
    const inp = h('input', { type: 'text', class: 'in mono', readonly: true, value: value || '', 'aria-label': label });
    return h('div', { class: 'field col' }, h('div', { class: 'f-t', text: label }),
      h('div', { class: 'row' }, inp, h('button', { type: 'button', class: 'btn', text: 'Copy', onclick: async () => {
        try { await navigator.clipboard.writeText(inp.value); toast('success', 'Copied.'); } catch { inp.select(); toast('info', 'Press Ctrl+C to copy.'); }
      } })));
  };
  return h('div', {}, secTitle('Paths', 'Read-only. BoothManager is portable: these sit next to the executable.'),
    row('Database folder', s.data_dir), row('Assets folder', s.assets_dir),
    s.port ? h('p', { class: 'muted small', text: 'Local web UI port: ' + s.port }) : null);
}

// Release notes are Markdown. This renders the parts GitHub release notes use (headings, lists, paragraphs,
// **bold**, *italic*, `code`, [links](url) and code blocks) as DOM nodes; nothing is parsed as HTML.
function mdInline(text) {
  const out = [];
  const re = /\*\*(.+?)\*\*|`([^`]+)`|\[([^\]]+)\]\((https?:[^)\s]+)\)|\*([^*\s][^*]*?)\*/g;
  let last = 0, m;
  while ((m = re.exec(text))) {
    if (m.index > last) out.push(text.slice(last, m.index));
    if (m[1] != null) out.push(h('b', {}, mdInline(m[1])));
    else if (m[2] != null) out.push(h('code', { text: m[2] }));
    else if (m[3] != null) out.push(extLink(m[4], m[3]));
    else out.push(h('i', {}, mdInline(m[5])));
    last = re.lastIndex;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}
function mdBlocks(md) {
  const lines = String(md || '').replace(/\r/g, '').split('\n');
  const out = [];
  let para = [], list = null, i = 0;
  const flush = () => {
    if (para.length) { out.push(h('p', {}, mdInline(para.join(' ')))); para = []; }
    list = null;
  };
  while (i < lines.length) {
    const line = lines[i];
    const t = line.trim();
    if (t.startsWith('```')) {
      flush();
      const code = [];
      for (i++; i < lines.length && !lines[i].trim().startsWith('```'); i++) code.push(lines[i]);
      i++;
      // Checksums are for verifying the download, not news.
      const prev = out[out.length - 1];
      if (prev && /^sha-?256:?$/i.test(prev.textContent.trim())) { out.pop(); continue; }
      out.push(h('pre', { text: code.join('\n') }));
      continue;
    }
    i++;
    let m;
    if (!t) { flush(); continue; }
    if ((m = /^(#{1,6})\s+(.*)$/.exec(t))) { flush(); out.push(h('div', { class: 'md-h' + (m[1].length <= 2 ? ' big' : '') }, mdInline(m[2]))); continue; }
    if ((m = /^[-*+]\s+(.*)$/.exec(t))) {
      if (para.length) { out.push(h('p', {}, mdInline(para.join(' ')))); para = []; }
      if (!list) { list = h('ul'); out.push(list); }
      list.append(h('li', {}, mdInline(m[1])));
      continue;
    }
    if (list && /^\s+\S/.test(line)) { list.lastChild.append(' ', ...mdInline(t)); continue; }
    list = null;
    para.push(t);
  }
  flush();
  return out;
}

const UPD = { el: null };
function renderUpdateCard() {
  if (!UPD.el) return;
  const u = S.status?.update || {};
  const auto = (S.settings || {}).check_updates !== false;
  const key = JSON.stringify([!!u.checking, u.last_error || '', !!u.available, u.tag || '', !!u.prerelease, u.published_at || '', u.url || '', u.notes || '', u.checked_at || 0, auto]);
  if (UPD.el._key === key) return;
  const prevDetails = UPD.el.querySelector('.upd-notes');
  const keepOpen = prevDetails && UPD.el._tag === u.tag ? prevDetails.open : true;
  const keepScroll = prevDetails && UPD.el._tag === u.tag ? (UPD.el.querySelector('.upd-body')?.scrollTop || 0) : 0;
  UPD.el._key = key;
  UPD.el._tag = u.tag || null;
  const checkBtn = h('button', { type: 'button', class: 'btn', disabled: !!u.checking, onclick: async () => {
    try {
      const r = await post('/api/update/check');
      if (S.status && r) S.status.update = r;
      if (r?.available && r.tag) {
        try { localStorage.removeItem('bm.updateDismissed'); } catch { /* ignore */ }
      }
      renderUpdate();
    } catch { /* toasted */ }
  } }, icon('sync'), h('span', { text: u.checking ? 'Checking...' : 'Check now' }));
  let head, sub = null, cls = '', extra = null, notes = null;
  if (u.checking) {
    head = 'Checking GitHub for updates...';
    cls = ' busy';
  } else if (u.last_error) {
    head = 'Update check failed';
    sub = u.last_error;
    cls = ' err';
  } else if (u.available && u.tag) {
    head = `Update available: ${u.tag}`;
    const when = fmtDate(u.published_at);
    sub = (u.prerelease ? 'Pre-release' : 'Release') + (when ? ` · ${when}` : '') + ' · Replace BoothManager.exe with the new one.';
    cls = ' busy';
    const href = safeUrl(u.url) || 'https://github.com/JustBuddy/BoothManager/releases';
    extra = h('a', { class: 'btn primary sm', href, target: '_blank', rel: 'noopener noreferrer' }, icon('external'), h('span', { text: 'Download' }));
    if (u.notes) {
      notes = h('details', { class: 'upd-notes', open: keepOpen },
        h('summary', { text: `What's new in ${u.tag}` }),
        h('div', { class: 'upd-body md' }, mdBlocks(u.notes)));
    }
  } else if (u.checked_at) {
    head = "You're up to date";
    sub = `Last checked ${fmtTime(u.checked_at)}.`;
    cls = ' ok';
  } else {
    head = auto ? 'Not checked yet' : 'Automatic update checks are off';
    sub = auto ? 'BoothManager checks GitHub Releases on startup.' : 'Use Check now to look for new versions manually.';
  }
  const acts = h('div', { class: 'upd-act' }, extra, checkBtn);
  fill(UPD.el, h('div', { class: 'tr-card' + cls },
    h('div', { class: 'tr-main' }, h('b', { text: head }), sub && h('span', { class: 'muted small', text: sub })),
    acts), notes);
  if (keepScroll) { const body = UPD.el.querySelector('.upd-body'); if (body) body.scrollTop = keepScroll; }
}

function secAbout() {
  const s = S.settings || {};
  const kb = (k, d) => h('div', { class: 'kb-row' }, h('kbd', { text: k }), h('span', { text: d }));
  UPD.el = h('div', { class: 'upd-status', 'aria-live': 'polite' });
  renderUpdateCard();
  const oflBody = h('pre', { class: 'upd-body lic-pre', text: 'Loading…' });
  let oflLoaded = false;
  const oflBox = h('details', { class: 'upd-notes', ontoggle: async (e) => {
    if (!e.currentTarget.open || oflLoaded) return;
    oflLoaded = true;
    try {
      const r = await fetch('OFL.txt');
      if (!r.ok) throw new Error();
      oflBody.textContent = await r.text();
    } catch {
      oflBody.textContent = 'Inter — Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter), licensed under SIL Open Font License 1.1.';
    }
  } }, h('summary', { text: 'Inter font license (SIL OFL 1.1)' }), oflBody);
  return h('div', {}, secTitle('About'),
    h('div', { class: 'about-head' }, h('img', { src: 'icon.svg', alt: '', width: 48, height: 48 }),
      h('div', {},
        h('b', { class: 'about-name', text: 'BoothManager' }),
        h('div', { class: 'muted' }, 'Version ' + (S.status?.version || 'unknown') + ' · ',
          h('a', { href: 'https://github.com/JustBuddy/BoothManager/releases', target: '_blank', rel: 'noopener noreferrer', text: 'GitHub Releases' })))),
    UPD.el,
    field('Check for updates automatically', 'Checks GitHub Releases on startup and every 12 hours.', switchEl(s.check_updates !== false, (v) => saveSetting({ check_updates: v }), 'Check for updates automatically')),
    h('p', { class: 'muted sec', text: 'A portable manager for your BOOTH purchases. Everything stays on this PC; network traffic only goes to booth.pm, GitHub for update checks (which you can turn off above), your chosen translation service if enabled, and for the Local LLM a one-time download of its model (Hugging Face) and runtime (GitHub).' }),
    h('p', { class: 'muted small', text: 'Not affiliated with BOOTH or pixiv.' }),
    oflBox,
    h('div', { class: 'lbl sec', text: 'Keyboard' }),
    kb('/', 'Focus the search box'), kb('Arrow keys', 'Move between cards'), kb('Home / End', 'Jump to the first / last card'),
    kb('Enter / Space', 'Open the selected card'), kb('F2', 'Rename the item title while focused'),
    kb('Ctrl+click', 'Select several cards (Shift+click for a range)'), kb('Ctrl+A', 'Select every card'),
    kb('Esc', 'Close menus/windows, clear search, or clear selection'), kb('Left / Right', 'Previous / next image in an item or viewer'),
    h('div', { class: 'row sec' }, h('button', { type: 'button', class: 'btn danger-t', onclick: async (e) => {
      const b = e.currentTarget;
      const st = S.status || {};
      const busy = st.sync?.running || st.downloads?.active || st.downloads?.queued;
      if (!await confirmDialog('Quit BoothManager?', busy ? 'Downloads or a sync are still running. Unfinished downloads continue where they stopped next time.' : 'The app closes. Your library stays as it is.', 'Quit', true)) return;
      b.disabled = true;
      try { await post('/api/quit'); } catch { if (b.isConnected) b.disabled = false; return; }
      document.body.replaceChildren(h('p', { class: 'muted', style: 'padding:40px;text-align:center', text: 'BoothManager has quit. You can close this tab.' }));
    } }, h('span', { text: 'Quit BoothManager' }))));
}
const LS = { el: null };
function secLabels() {
  LS.el = h('div', { class: 'lset' });
  renderLabelSettings();
  const input = h('input', { type: 'text', class: 'in', placeholder: 'New label, e.g. Outfits or To try', maxlength: 40, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'New label name' });
  let adding = false;
  const addBtn = h('button', { type: 'button', class: 'btn primary', onclick: add }, icon('plus'), h('span', { text: 'Add label' }));
  async function add() {
    const name = input.value.trim();
    if (!name || adding) { input.focus(); return; }
    adding = true; addBtn.disabled = true;
    try {
      const r = await post('/api/labels', { name });
      input.value = '';
      if (r?.label) setLabels([...L.list.filter((x) => x.id !== r.label.id), r.label]);
    } catch { /* toasted */ }
    finally { adding = false; addBtn.disabled = false; }
    input.focus();
  }
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); add(); } });
  return h('div', {}, secTitle('Labels', 'Your own groups for organizing the library. An item can have any number of labels. They stay on this PC and are never sent to Booth.'),
    h('div', { class: 'row lset-new' }, input, addBtn),
    LS.el,
    h('div', { class: 'lbl sec', text: 'Using labels' }),
    h('ul', { class: 'muted small lset-tips' },
      h('li', { text: 'Right-click a card and choose Labels, or use the label row in an item.' }),
      h('li', { text: 'Ctrl+click or Shift+click cards to select several, then label them together.' }),
      h('li', {}, 'Filter with the Labels menu above the grid, sort by Label, or search ', h('code', { text: 'label:name' }), ' and ', h('code', { text: 'is:unlabeled' }), '.')));
}
function renderLabelSettings() {
  if (!LS.el) return;
  // Don't pull a name field away from someone typing in it; it re-renders after they leave it.
  const a = document.activeElement;
  if (LS.el.isConnected && LS.el.contains(a) && a.tagName === 'INPUT') return;
  if (!L.list.length) { fill(LS.el, h('p', { class: 'muted lset-empty', text: 'No labels yet. Add your first one above.' })); return; }
  fill(LS.el, L.list.map((l, i) => labelSettingsRow(l, i)));
}
function labelSettingsRow(l, i) {
  const name = h('input', { type: 'text', class: 'in lset-name', value: l.name, maxlength: 40, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Label name' });
  name.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); name.blur(); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); name.value = l.name; name.blur(); }
  });
  name.addEventListener('blur', async () => {
    const v = name.value.trim().replace(/\s+/g, ' ');
    if (!v || v === l.name) { name.value = l.name; return; }
    try { const r = await post('/api/labels/' + l.id, { name: v }); setLabels(r?.labels); flashSaved(); }
    catch { name.value = l.name; renderLabelSettings(); }
  });
  const sw = tint(h('button', { type: 'button', class: 'lset-sw', title: 'Change color', 'aria-label': `Color of ${l.name}`, onclick: (e) => openColorPicker(e.currentTarget, l) }), l);
  let rowBusy = false;
  const move = async (d) => {
    if (rowBusy) return;
    const ids = L.list.map((x) => x.id);
    const j = i + d;
    if (j < 0 || j >= ids.length) return;
    rowBusy = true;
    [ids[i], ids[j]] = [ids[j], ids[i]];
    try {
      const r = await post('/api/labels/reorder', { ids });
      setLabels(r?.labels);
      const row = LS.el?.querySelector(`.lset-row[data-lid="${l.id}"]`);
      const targetBtn = row?.querySelector(d < 0 ? '.up' : '.dn');
      (targetBtn && !targetBtn.disabled ? targetBtn : row?.querySelector(d < 0 ? '.dn' : '.up'))?.focus({ preventScroll: true });
    } catch { /* toasted */ }
    finally { rowBusy = false; }
  };
  const del = async () => {
    if (rowBusy) return;
    if (l.count && !await confirmDialog(`Delete the label "${l.name}"?`, `It is taken off ${plural(l.count, 'item', 'items')}. The items themselves stay as they are.`, 'Delete label', true)) return;
    rowBusy = true;
    try { const r = await post(`/api/labels/${l.id}/delete`); setLabels(r?.labels); } catch { /* toasted */ }
    finally { rowBusy = false; }
  };
  return h('div', { class: 'lset-row', dataset: { lid: String(l.id) } }, sw, name,
    h('button', { type: 'button', class: 'lset-cnt tnum', text: plural(l.count, 'item', 'items'), title: 'Show these items', disabled: !l.count, onclick: () => showLabel(l) }),
    h('button', { type: 'button', class: 'icon-btn sm up', title: 'Move up', 'aria-label': `Move ${l.name} up`, disabled: i === 0, onclick: () => move(-1) }, icon('arrow')),
    h('button', { type: 'button', class: 'icon-btn sm dn', title: 'Move down', 'aria-label': `Move ${l.name} down`, disabled: i === L.list.length - 1, onclick: () => move(1) }, icon('arrow')),
    h('button', { type: 'button', class: 'icon-btn sm danger-i', title: 'Delete label', 'aria-label': `Delete ${l.name}`, onclick: del }, icon('trash')));
}
function openColorPicker(anchor, l) {
  const cur = labelColor(l).toLowerCase();
  const pick = async (c) => {
    closeFloat();
    if (c.toLowerCase() === cur) return;
    try { const r = await post('/api/labels/' + l.id, { color: c }); setLabels(r?.labels); flashSaved(); } catch { /* toasted */ }
  };
  const custom = h('input', { type: 'color', value: cur, 'aria-label': 'Custom color', onchange: () => pick(custom.value) });
  const panel = h('div', { class: 'lcolors' },
    h('div', { class: 'swatches' }, L.palette.map((c) => tint(h('button', { type: 'button', class: 'swatch' + (c === cur ? ' on' : ''), title: c, 'aria-label': 'Color ' + c, onclick: () => pick(c) },
      c === cur ? icon('check') : null), { color: c }))),
    h('label', { class: 'lp-row custom' }, custom, h('span', { text: 'Custom color' })));
  openFloat(anchor, panel);
}
const SECTION_FN = { interface: secInterface, labels: secLabels, account: secAccount, downloads: secDownloads, sync: secSync, import: secImport, translation: secTranslation, adult: secAdult, library: secLibrary, paths: secPaths, about: secAbout };

/* ============================================================ first-run onboarding */
const OB_FALLBACK_TIERS = [
  { id: 'fast', label: 'Fast', note: 'Hy-MT3 1.8B, compressed. Good names and readable descriptions.', size: 1348432160, downloaded: false },
  { id: 'balanced', label: 'Balanced', note: 'Hy-MT3 1.8B at full precision. A little more accurate than Fast, a little slower.', size: 1908528448, downloaded: false },
  { id: 'best', label: 'Best', note: 'Hy-MT3 7B. Most natural translations, about three times slower. Best with a graphics card.', size: 5145531232, downloaded: false },
];
const OB_LANGS = [['EN', 'English'], ['DE', 'Deutsch'], ['FR', 'Français'], ['ES', 'Español'], ['KO', '한국어'], ['ZH', '中文']];
const OB_STEP_LABELS = ['Account', 'Translation', 'Downloads & Sync', 'Finish'];
const OB = {
  open: false, autoOpened: false, step: 0, visited: new Set([0]),
  busy: false, dirty: false, err: '', cookieDraft: '',
  draft: null, localInfo: null, assetsDir: '',
};

function makeOnboardingDraft(s) {
  const t = s?.translate || {};
  return {
    translate_mode: t.enabled ? (t.provider || 'google') : 'off',
    translate_target: (t.target_lang || 'en').toUpperCase(),
    deepl_key: '',
    langbly_key: '',
    local_quality: t.local_quality || 'balanced',
    local_gpu: t.local_gpu !== false,
    auto_download: s?.auto_download || 'all',
    sync_on_start: !!s?.sync_on_start,
    sync_interval_hours: s?.sync_interval_hours ?? 0,
    adultBlur: prefs.adultBlur,
    check_updates: s?.check_updates !== false,
    importPath: '',
    importMode: 'move',
    importInfo: null,
    importErr: '',
    importChecking: false,
  };
}

function obConnected() {
  const s = S.settings || {};
  const st = S.status || {};
  const hasCookie = s.has_cookie ?? st.has_cookie;
  const logged = s.logged_in ?? st.logged_in;
  return !!(hasCookie && logged === true);
}

async function openOnboarding({ auto = false } = {}) {
  closeMenu(); closeFloat(); closePop(); closeSettings();
  OB.open = true;
  OB.autoOpened = auto;
  OB.step = 0;
  OB.visited = new Set([0]);
  OB.busy = false;
  OB.dirty = false;
  OB.err = '';
  OB.cookieDraft = '';
  OB.assetsDir = S.settings?.assets_dir || '';
  OB.draft = makeOnboardingDraft(S.settings);
  document.body.classList.add('onboarding-mode');
  el.onboarding.hidden = false;
  renderOnboarding(true);
  window.scrollTo({ top: 0 });
  const [settingsRes, trRes] = await Promise.all([
    api('/api/settings', { quiet: true }).catch(() => null),
    api('/api/translate', { quiet: true }).catch(() => null),
  ]);
  if (!OB.open) return;
  let changed = false;
  if (settingsRes) {
    S.settings = settingsRes;
    OB.assetsDir = settingsRes.assets_dir || OB.assetsDir;
    if (!OB.dirty) { OB.draft = makeOnboardingDraft(settingsRes); changed = true; }
  }
  if (trRes?.local) {
    OB.localInfo = trRes.local;
    if (OB.step === 1) changed = true;
  }
  if (changed && !el.onboarding.contains(document.activeElement)) renderOnboarding();
}

function closeOnboarding() {
  if (!OB.open) return;
  OB.open = false;
  OB.autoOpened = false;
  OB.busy = false;
  el.onboarding.hidden = true;
  fill(el.onboarding);
  document.body.classList.remove('onboarding-mode');
  renderBanner();
  renderUpdate();
  renderEmpty();
}

function obGo(step) {
  if (OB.busy) return;
  const next = Math.max(0, Math.min(OB_STEP_LABELS.length - 1, step));
  if (next === OB.step) return;
  OB.step = next;
  OB.visited.add(OB.step);
  OB.err = '';
  renderOnboarding(true);
}

async function skipOnboarding() {
  if (OB.busy) return;
  if (OB.autoOpened || S.settings?.onboarding_done === false || S.status?.onboarding_done === false) {
    OB.busy = true; OB.err = ''; renderOnboarding();
    try {
      const saved = await post('/api/settings', { onboarding_done: true }, { quiet: true });
      if (saved) S.settings = saved;
      if (S.status) S.status.onboarding_done = true;
    } catch (e) {
      OB.busy = false; OB.err = e.message || 'Could not save settings.'; renderOnboarding(); return;
    }
  }
  closeOnboarding();
  loadStatus();
  loadItems({ silent: true });
}

async function finishOnboarding(action = 'open') {
  if (OB.busy) return;
  const d = OB.draft;
  OB.busy = true; OB.err = ''; renderOnboarding();
  const trOn = d.translate_mode !== 'off';
  const patch = {
    auto_download: d.auto_download,
    sync_on_start: !!d.sync_on_start,
    sync_interval_hours: d.sync_interval_hours,
    check_updates: !!d.check_updates,
    onboarding_done: true,
    translate: {
      enabled: trOn,
      provider: trOn ? d.translate_mode : (S.settings?.translate?.provider || 'google'),
      target_lang: (d.translate_target || 'EN').trim().toUpperCase() || 'EN',
      local_quality: d.local_quality,
      local_gpu: !!d.local_gpu,
    },
  };
  if (d.translate_mode === 'deepl' && d.deepl_key.trim()) patch.deepl_key = d.deepl_key.trim();
  if (d.translate_mode === 'langbly' && d.langbly_key.trim()) patch.langbly_key = d.langbly_key.trim();
  try {
    const saved = await post('/api/settings', patch, { quiet: true });
    if (saved) S.settings = saved;
    if (S.status) S.status.onboarding_done = true;
  } catch (e) {
    OB.busy = false; OB.err = e.message || 'Could not save settings.'; renderOnboarding(); return;
  }
  prefs.adultBlur = !!d.adultBlur;
  if (trOn) prefs.english = true;
  savePrefs();
  applyUiPrefs();

  if (action === 'import' && d.importInfo?.ok) {
    try {
      await post('/api/import', { path: d.importInfo.folder, mode: d.importMode }, { quiet: true });
    } catch (e) {
      OB.busy = false; OB.err = e.message || 'Could not start import.'; renderOnboarding(); return;
    }
    closeOnboarding();
    toast('info', 'Import started. Progress is shown in the top bar.');
    loadStatus();
    loadItems({ silent: true });
    return;
  }
  closeOnboarding();
  if (action === 'sync') {
    await startSync(false);
    loadStatus();
    renderEmpty();
  } else {
    loadStatus();
    loadItems({ silent: true });
  }
}

function renderObAccount() {
  const s = S.settings || {};
  const st = S.status || {};
  const hasCookie = s.has_cookie ?? st.has_cookie;
  const logged = s.logged_in ?? st.logged_in;
  const connected = hasCookie && logged === true;

  const input = h('input', {
    type: 'password', class: 'in', value: OB.cookieDraft,
    placeholder: 'Paste your _plaza_session_nktz7u cookie value',
    autocomplete: 'off', spellcheck: 'false', 'aria-label': 'BOOTH session cookie',
  });
  const msg = h('div', { class: 'form-msg', 'aria-live': 'polite' });
  const save = h('button', { type: 'button', class: 'btn primary', text: 'Connect', disabled: !OB.cookieDraft.trim() || OB.busy });
  input.addEventListener('input', () => { OB.cookieDraft = input.value; save.disabled = !input.value.trim() || OB.busy; });
  const submit = async () => {
    const v = input.value.trim();
    if (!v) { msg.className = 'form-msg err'; msg.textContent = 'Paste your session cookie first.'; return; }
    save.disabled = true; msg.className = 'form-msg'; msg.textContent = 'Checking with BOOTH...';
    try {
      const r = await post('/api/login', { cookie: v }, { quiet: true });
      if (r?.ok && r.logged_in) {
        OB.cookieDraft = '';
        try { S.settings = await api('/api/settings', { quiet: true }); } catch { /* ignore */ }
        await loadStatus();
        if (OB.open) renderOnboarding();
        return;
      }
      msg.className = 'form-msg err';
      msg.textContent = r?.error || 'BOOTH rejected this cookie. Make sure you are signed in and copied the full value.';
    } catch (e) {
      msg.className = 'form-msg err'; msg.textContent = e.message || 'Request failed.';
    } finally {
      if (save.isConnected) save.disabled = !input.value.trim() || OB.busy;
    }
  };
  save.addEventListener('click', submit);
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); submit(); } });

  const statusOrInput = connected
    ? h('div', { class: 'status-line' },
        h('span', { class: 'dotp ok' }),
        h('b', { text: 'Connected to BOOTH' }),
        h('span', { class: 'muted small', text: 'Ready to sync your purchases and gifts.' }),
        h('button', { type: 'button', class: 'btn sm ghost danger-t', text: 'Log out', onclick: async (e) => {
          const b = e.currentTarget;
          if (!await confirmDialog('Log out?', 'The stored session cookie will be removed from this PC.', 'Log out', true)) return;
          b.disabled = true;
          try { await post('/api/logout'); S.settings = await api('/api/settings', { quiet: true }); await loadStatus(); if (OB.open) renderOnboarding(); }
          catch { if (b.isConnected) b.disabled = false; }
        } }))
    : [
        h('div', { class: 'row' }, input, save),
        msg,
        h('div', { class: 'ob-howto' },
          h('div', { class: 'lbl', text: 'How to find your cookie' }),
          h('ol', { class: 'howto' },
            h('li', {}, 'Sign in at ', extLink('https://booth.pm', 'booth.pm'), ' and press ', h('kbd', { text: 'F12' }), '.'),
            h('li', {}, 'Open ', h('b', { text: 'Application' }), ' (Chrome/Edge) or ', h('b', { text: 'Storage' }), ' (Firefox) → ', h('b', { text: 'Cookies' }), ' → ', h('code', { text: 'accounts.booth.pm' }), '.'),
            h('li', {}, 'Copy the value of ', h('code', { text: '_plaza_session_nktz7u' }), ' and paste it above.'))),
      ];

  return h('div', { class: 'ob-body' },
    h('div', { class: 'ob-head' },
      h('h1', { text: 'Welcome to BoothManager' }),
      h('p', { text: 'Connect your BOOTH account to sync your library, or skip for now.' })),
    statusOrInput,
    h('p', { class: 'ob-privacy' }, icon('check'),
      h('span', { text: 'Stored locally in database/config.json — only ever sent to booth.pm.' })));
}

function renderObTranslation() {
  const d = OB.draft;
  const s = S.settings?.translate || {};
  const providers = [
    { id: 'off', name: 'Off', badge: null, wide: true,
      desc: 'Keep original Japanese titles, shops, and descriptions.' },
    { id: 'google', name: 'Google Translate', badge: 'Free', acc: true,
      desc: 'Works right away with no key. May pause on huge libraries.' },
    { id: 'local', name: 'Local LLM', badge: 'Offline', acc: true,
      desc: 'Private, runs on this PC. Downloads 1.3–5.1 GB on first use.' },
    { id: 'langbly', name: 'Langbly', badge: 'API key',
      desc: 'BOOTH-tuned translations. 500k chars/month free.' },
    { id: 'deepl', name: 'DeepL', badge: 'API key',
      desc: 'High-quality translations. 500k chars/month free (:fx).' },
  ];

  const subSlot = h('div');
  const cardBtns = new Map();
  const buildSubpanel = () => {
    if (d.translate_mode === 'off') { fill(subSlot); return; }
    const langBtns = new Map();
    const langIn = h('input', {
      type: 'text', class: 'in ob-lang-in', value: d.translate_target, maxlength: 12,
      spellcheck: 'false', placeholder: 'EN', 'aria-label': 'Custom target language code',
    });
    const syncLang = (code) => {
      const v = code.trim().toUpperCase();
      d.translate_target = v || 'EN';
      OB.dirty = true;
      for (const [k, b] of langBtns) {
        const on = k === d.translate_target;
        b.classList.toggle('on', on);
        b.setAttribute('aria-pressed', String(on));
      }
    };
    const langSeg = h('div', { class: 'seg', role: 'group', 'aria-label': 'Common languages' },
      OB_LANGS.map(([code, name]) => {
        const on = d.translate_target === code;
        const b = h('button', {
          type: 'button', class: 'seg-b' + (on ? ' on' : ''), title: name, 'aria-pressed': String(on),
          onclick: () => { langIn.value = code; syncLang(code); },
        }, h('span', { text: code }));
        langBtns.set(code, b);
        return b;
      }));
    langIn.addEventListener('input', () => syncLang(langIn.value));
    langIn.addEventListener('blur', () => { langIn.value = d.translate_target; });

    let extra = null;
    if (d.translate_mode === 'langbly' || d.translate_mode === 'deepl') {
      const k = KEYED[d.translate_mode];
      const isSet = !!s[k.set];
      const keyIn = h('input', {
        type: 'password', class: 'in', value: d[k.field] || '',
        placeholder: isSet ? `${k.name} key saved (paste to replace)` : `${k.name} API key (optional now — can add later in Settings)`,
        autocomplete: 'off', spellcheck: 'false', 'aria-label': `${k.name} API key`,
      });
      keyIn.addEventListener('input', () => { d[k.field] = keyIn.value; OB.dirty = true; });
      const hintNode = d.translate_mode === 'langbly'
        ? h('span', {}, 'Free key at ', extLink('https://langbly.com', 'langbly.com'), ' · stored locally, write-only.')
        : h('span', {}, 'Free keys end in ', h('code', { text: ':fx' }), ' · stored locally, write-only.');
      extra = [keyIn, h('div', { class: 'muted small' }, isSet ? `A ${k.name} key is already saved · ` : '', hintNode)];
    } else if (d.translate_mode === 'local') {
      const tiers = OB.localInfo?.tiers || OB_FALLBACK_TIERS;
      const qSel = h('select', { class: 'sel', 'aria-label': 'Local model quality', onchange: () => {
        d.local_quality = qSel.value; OB.dirty = true;
      } }, ...tiers.map((x) => h('option', { value: x.id, text: `${x.label} · ${gb(x.size)}${x.downloaded ? ' (ready)' : ''}` })));
      qSel.value = tiers.some((x) => x.id === d.local_quality) ? d.local_quality : tiers[0].id;
      d.local_quality = qSel.value;
      extra = h('div', { class: 'ob-local-row' },
        qSel,
        h('label', { class: 'row', style: 'gap:8px;cursor:pointer' },
          h('span', { class: 'small', style: 'font-weight:600;color:#ddd', text: 'Use GPU' }),
          switchEl(d.local_gpu, (v) => { d.local_gpu = v; OB.dirty = true; }, 'Use graphics card')));
    }

    fill(subSlot, h('div', { class: 'ob-subpanel' },
      h('div', { class: 'ob-subrow' },
        h('span', { class: 'f-t', text: 'Target language' }),
        h('div', { class: 'ob-langs' }, langSeg, langIn)),
      extra));
  };

  const cards = h('div', { class: 'ob-provs', role: 'radiogroup', 'aria-label': 'Translation provider' },
    providers.map((p) => {
      const on = d.translate_mode === p.id;
      const btn = h('button', {
        type: 'button', role: 'radio', 'aria-checked': String(on),
        class: 'ob-prov' + (on ? ' on' : '') + (p.wide ? ' wide' : ''),
        onclick: () => {
          if (d.translate_mode === p.id) return;
          d.translate_mode = p.id; OB.dirty = true;
          for (const [id, b] of cardBtns) {
            const active = id === p.id;
            b.classList.toggle('on', active);
            b.setAttribute('aria-checked', String(active));
          }
          buildSubpanel();
        },
      },
      p.wide
        ? [h('b', { text: p.name }), h('span', { class: 'ob-prov-desc', text: p.desc }), h('span', { class: 'ob-prov-dot', 'aria-hidden': 'true' })]
        : [
            h('span', { class: 'ob-prov-top' },
              h('b', { text: p.name }),
              p.badge ? h('span', { class: 'ob-badge' + (p.acc ? ' acc' : ''), text: p.badge }) : null,
              h('span', { class: 'ob-prov-dot', 'aria-hidden': 'true' })),
            h('span', { class: 'ob-prov-desc', text: p.desc }),
          ]);
      cardBtns.set(p.id, btn);
      return btn;
    }));

  buildSubpanel();

  return h('div', { class: 'ob-body' },
    h('div', { class: 'ob-head' },
      h('h1', { text: 'Translation' }),
      h('p', { text: 'Choose whether and how to translate Japanese BOOTH listings.' })),
    cards,
    subSlot);
}

function renderObDownloads() {
  const d = OB.draft;
  const dlOpts = [
    ['all', 'All missing', 'Download every file not on disk yet after sync.'],
    ['new_items', 'New items only', 'Download new purchases; updates wait for you.'],
    ['off', 'Manual only', 'Index only; choose what to download yourself.'],
  ];
  const dlBtns = new Map();
  const dlCards = h('div', { class: 'ob-dl-grid', role: 'radiogroup', 'aria-label': 'Automatic downloads' },
    dlOpts.map(([v, l, desc]) => {
      const on = d.auto_download === v;
      const btn = h('button', {
        type: 'button', role: 'radio', 'aria-checked': String(on),
        class: 'ob-prov' + (on ? ' on' : ''),
        onclick: () => {
          if (d.auto_download === v) return;
          d.auto_download = v; OB.dirty = true;
          for (const [id, b] of dlBtns) {
            const active = id === v;
            b.classList.toggle('on', active);
            b.setAttribute('aria-checked', String(active));
          }
        },
      },
      h('span', { class: 'ob-prov-top' }, h('b', { text: l }), h('span', { class: 'ob-prov-dot', 'aria-hidden': 'true' })),
      h('span', { class: 'ob-prov-desc', text: desc }));
      dlBtns.set(v, btn);
      return btn;
    }));

  const intervals = [[0, 'Off'], [1, 'Every hour'], [3, 'Every 3 hours'], [6, 'Every 6 hours'], [12, 'Every 12 hours'], [24, 'Every 24 hours']];
  if (!intervals.some(([v]) => v === d.sync_interval_hours)) intervals.push([d.sync_interval_hours, `Every ${d.sync_interval_hours} hours`]);
  const intSel = h('select', { class: 'sel', 'aria-label': 'Automatic sync interval', onchange: () => {
    d.sync_interval_hours = +intSel.value; OB.dirty = true;
  } }, ...intervals.map(([v, l]) => h('option', { value: String(v), text: l })));
  intSel.value = String(d.sync_interval_hours);

  const pathBox = OB.assetsDir ? h('div', { class: 'ob-path', title: 'BoothManager is portable and stores everything next to BoothManager.exe.' },
    icon('folder'),
    h('span', { text: 'Library folder:' }),
    h('code', { text: OB.assetsDir })) : null;

  return h('div', { class: 'ob-body' },
    h('div', { class: 'ob-head' },
      h('h1', { text: 'Downloads & Sync' }),
      h('p', { text: 'Decide what downloads automatically and when BoothManager checks for updates.' })),
    dlCards,
    field('Sync on start', 'Check BOOTH for new items whenever BoothManager launches.',
      switchEl(d.sync_on_start, (v) => { d.sync_on_start = v; OB.dirty = true; }, 'Sync on start')),
    field('Background sync', 'Sync automatically while the app stays open.', intSel),
    pathBox);
}

function renderObFinish() {
  const d = OB.draft;
  const impCount = d.importInfo?.ok ? (d.importInfo.folders || 0) + (d.importInfo.zips || 0) : 0;

  const inspectPath = async (p) => {
    d.importPath = p;
    d.importInfo = null;
    d.importErr = '';
    d.importChecking = true; OB.dirty = true; renderOnboarding();
    try {
      const r = await post('/api/import/inspect', { path: p }, { quiet: true });
      d.importChecking = false;
      if (!r?.ok) d.importErr = r?.error || 'Not a BoothDownloader folder.';
      else if (!((r.folders || 0) + (r.zips || 0))) d.importErr = 'No item folders found in that folder.';
      else d.importInfo = r;
    } catch (e) {
      d.importChecking = false; d.importErr = e.message || 'Could not inspect folder.';
    }
    if (OB.open) renderOnboarding();
  };

  const browseBtn = h('button', { type: 'button', class: 'btn sm', disabled: d.importChecking || OB.busy, onclick: async () => {
    browseBtn.disabled = true;
    try {
      const r = await post('/api/pick-folder', { title: 'Choose your BoothDownloader folder', start: d.importPath });
      if (r?.path) await inspectPath(r.path);
    } catch { /* toasted */ }
    finally { if (browseBtn.isConnected) browseBtn.disabled = false; }
  } }, icon('folder'), h('span', { text: d.importChecking ? 'Checking...' : impCount ? 'Change...' : 'Browse...' }));

  const impModeSeg = impCount ? h('div', { class: 'seg', role: 'radiogroup', 'aria-label': 'Import mode' },
    [['move', 'Move'], ['copy', 'Copy']].map(([v, l]) =>
      h('button', {
        type: 'button', role: 'radio', 'aria-checked': String(d.importMode === v),
        class: 'seg-b' + (d.importMode === v ? ' on' : ''),
        onclick: () => { d.importMode = v; OB.dirty = true; renderOnboarding(); },
      }, h('span', { text: l })))) : null;

  const impRow = h('div', { class: 'ob-imp-row' },
    h('div', { class: 'ob-imp-top' },
      impCount
        ? h('div', { class: 'ob-imp-info' }, icon('check'),
            h('div', {},
              h('div', { class: 'f-t', text: `Import ${plural(impCount, 'item', 'items')} from BoothDownloader` }),
              h('div', { class: 'muted small', text: d.importInfo.folder })))
        : h('div', {},
            h('div', { class: 'f-t', text: 'Migrating from BoothDownloader?' }),
            h('div', { class: 'muted small', text: 'Optional — import an existing folder into Assets/.' })),
      h('div', { class: 'ob-imp-acts' },
        impModeSeg,
        browseBtn,
        impCount ? h('button', { type: 'button', class: 'icon-btn sm', title: 'Clear import', 'aria-label': 'Clear import', onclick: () => {
          d.importInfo = null; d.importErr = ''; renderOnboarding();
        } }, icon('x')) : null)),
    d.importErr ? h('div', { class: 'form-msg err', text: d.importErr }) : null);

  // Summary bar
  const connected = obConnected();
  const s = S.settings?.translate || {};
  const trLabels = { off: 'Off', google: 'Google', local: 'Local LLM', langbly: 'Langbly', deepl: 'DeepL' };
  const needsKey = (d.translate_mode === 'langbly' && !d.langbly_key.trim() && !s.langbly_key_set)
    || (d.translate_mode === 'deepl' && !d.deepl_key.trim() && !s.deepl_key_set);
  const trSub = d.translate_mode === 'off' ? 'Original Japanese'
    : d.translate_mode === 'local' ? `${d.translate_target} · ${d.local_quality}`
    : needsKey ? `${d.translate_target} · key later`
    : d.translate_target;
  const dlLabels = { all: 'All missing', new_items: 'New items only', off: 'Manual only' };
  const syncSub = d.sync_on_start
    ? (d.sync_interval_hours ? `On start · every ${d.sync_interval_hours}h` : 'Sync on start')
    : (d.sync_interval_hours ? `Every ${d.sync_interval_hours}h` : 'Manual sync');

  const sumItem = (lbl, val, sub, targetStep, dot = null) => h('button', { type: 'button', class: 'ob-sum-i', title: 'Edit this step', onclick: () => obGo(targetStep) },
    h('span', { class: 'lbl', text: lbl }),
    h('span', { class: 'ob-sum-v' }, dot ? h('span', { class: 'ob-sum-dot' + (dot === 'ok' ? ' ok' : '') }) : null, h('span', { text: val })),
    h('span', { class: 'ob-sum-s', text: sub }));

  const summary = h('div', { class: 'ob-summary' + (impCount ? ' cols-4' : '') },
    sumItem('Account', connected ? 'Connected' : 'Skipped', connected ? 'BOOTH account' : 'Connect anytime', 0, connected ? 'ok' : 'off'),
    sumItem('Translation', trLabels[d.translate_mode] || 'Off', trSub, 1),
    sumItem('Downloads', dlLabels[d.auto_download] || 'All missing', syncSub, 2),
    impCount ? sumItem('Import', plural(impCount, 'item', 'items'), d.importMode === 'move' ? 'Move' : 'Copy', 3) : null);

  return h('div', { class: 'ob-body' },
    h('div', { class: 'ob-head' },
      h('h1', { text: 'Ready to start' }),
      h('p', { text: 'A couple of quick defaults — everything is adjustable in Settings anytime.' })),
    field('Blur 18+ thumbnails', 'Blur adult previews until hovered or focused.',
      switchEl(d.adultBlur, (v) => { d.adultBlur = v; OB.dirty = true; }, 'Blur 18+ thumbnails')),
    field('Check for updates automatically', 'Check GitHub Releases on startup.',
      switchEl(d.check_updates, (v) => { d.check_updates = v; OB.dirty = true; }, 'Check for updates automatically')),
    impRow,
    h('div', { class: 'lbl ob-sum-lbl', text: 'Summary' }),
    summary);
}

function renderOnboarding(animate = false) {
  if (!OB.open) return;
  const connected = obConnected();
  const impReady = !!(OB.draft?.importInfo?.ok && ((OB.draft.importInfo.folders || 0) + (OB.draft.importInfo.zips || 0) > 0));

  const top = h('div', { class: 'ob-top' },
    h('div', { class: 'ob-brand' },
      h('img', { src: 'icon.svg', alt: '', width: 32, height: 32 }),
      h('span', { text: 'BoothManager' }),
      h('span', { class: 'ob-pill', text: OB.autoOpened ? 'First-time setup' : 'Setup wizard' })),
    h('button', { type: 'button', class: 'btn sm ghost', disabled: OB.busy, onclick: () => skipOnboarding(),
      text: OB.autoOpened ? 'Skip setup' : 'Close' }));

  const steps = h('ol', { class: 'ob-steps' },
    OB_STEP_LABELS.map((label, i) => {
      const done = i === 0 && connected;
      const cls = (i === OB.step ? 'on' : '') + (done ? ' done' : '') + (OB.visited.has(i) ? ' visited' : '');
      return h('li', { class: cls.trim() },
        h('button', { type: 'button', 'aria-current': i === OB.step ? 'step' : 'false', disabled: OB.busy, onclick: () => obGo(i) },
          h('span', { class: 'ob-sn' }, done ? icon('check') : String(i + 1)),
          h('span', { class: 'ob-sl', text: label })));
    }));

  const body = [renderObAccount, renderObTranslation, renderObDownloads, renderObFinish][OB.step]();
  if (animate) body.classList.add('ob-anim');

  const footRight = [];
  if (OB.step < OB_STEP_LABELS.length - 1) {
    const skipStep1 = OB.step === 0 && !connected;
    footRight.push(h('button', {
      type: 'button', class: skipStep1 ? 'btn' : 'btn primary', disabled: OB.busy,
      onclick: () => obGo(OB.step + 1),
      text: skipStep1 ? 'Skip for now' : 'Continue',
    }));
  } else if (impReady) {
    footRight.push(h('button', {
      type: 'button', class: 'btn primary', disabled: OB.busy,
      onclick: () => finishOnboarding('import'),
      text: OB.busy ? 'Starting...' : 'Finish & start import',
    }));
  } else if (connected) {
    footRight.push(
      h('button', {
        type: 'button', class: 'btn', disabled: OB.busy,
        onclick: () => finishOnboarding('open'),
        text: 'Open without syncing',
      }),
      h('button', {
        type: 'button', class: 'btn primary', disabled: OB.busy,
        onclick: () => finishOnboarding('sync'),
        text: OB.busy ? 'Saving...' : 'Finish & sync library',
      }));
  } else {
    footRight.push(h('button', {
      type: 'button', class: 'btn primary', disabled: OB.busy,
      onclick: () => finishOnboarding('open'),
      text: OB.busy ? 'Saving...' : 'Finish & open library',
    }));
  }

  const foot = h('div', { class: 'ob-foot' },
    OB.err ? h('div', { class: 'ob-foot-err', role: 'alert', text: OB.err }) : null,
    OB.step > 0 ? h('button', { type: 'button', class: 'btn', disabled: OB.busy, onclick: () => obGo(OB.step - 1), text: 'Back' }) : h('span', { class: 'muted small', text: `Step ${OB.step + 1} of ${OB_STEP_LABELS.length}` }),
    h('div', { class: 'ob-foot-r' }, footRight));

  fill(el.onboarding, h('div', { class: 'ob-shell' }, top, steps, h('div', { class: 'ob-card' }, body, foot)));
}

/* ============================================================ live events + boot */
async function loadStatus() {
  try { onStatus(await api('/api/status', { quiet: true })); } catch { /* ignore */ }
}
function onStatus(s) {
  if (!s) return;
  const was = S.status?.sync?.running;
  const trWas = S.status?.translate?.running;
  const wasObDone = S.status?.onboarding_done;
  const prevDl = S.status?.downloads;
  const dlChanged = !prevDl || !s.downloads || prevDl.active !== s.downloads.active
    || prevDl.queued !== s.downloads.queued || prevDl.failed !== s.downloads.failed || prevDl.paused !== s.downloads.paused;
  S.status = s;
  if (OB.open && OB.autoOpened && wasObDone === false && s.onboarding_done === true) closeOnboarding();
  if (ST.open && ST.cur === 'translation') { if (trWas && !s.translate?.running) loadTrInfo(); else renderTrStatus(); }
  renderSync(); renderDlBadge(); renderBanner(); renderUpdate(); updateFilterCounts();
  if (!S.items.length && S.loaded) renderEmpty();
  if (was && !s.sync.running) scheduleListReload(500);
  if (DP.open) { renderDlSummary(); if (dlChanged) loadDownloadsThrottled(); }
  if (ST.open && ST.cur === 'account' && S.settings && (S.settings.has_cookie !== s.has_cookie || S.settings.logged_in !== s.logged_in)) {
    S.settings.has_cookie = s.has_cookie; S.settings.logged_in = s.logged_in;
    if (!ST.pane.contains(document.activeElement)) showSection('account');
  }
}

const lastDl = new Map();
const pendingCards = new Set();
const flushCards = throttleTrailing(async () => {
  const ids = [...pendingCards].slice(0, 20);
  ids.forEach((i) => pendingCards.delete(i));
  await Promise.all(ids.map(async (id) => {
    try { patchCard(await api('/api/items/' + ipath(id), { quiet: true })); }
    catch (e) { if (e?.status === 404) S.ids.delete(id); }
  }));
  if (pendingCards.size) flushCards();
}, 1000);
function onDownloadEvent(e) {
  if (!e) return;
  onModalDownload(e); onPanelDownload(e);
  if (lastDl.get(e.id) !== e.state) {
    if (lastDl.size > 2000) lastDl.clear();
    lastDl.set(e.id, e.state);
    if (e.item_id != null && S.indexById.has(String(e.item_id))) { pendingCards.add(String(e.item_id)); flushCards(); }
  }
}
function onItemEvent(e) {
  if (!e) return;
  if (e.id === '*') { invalidateIds(); scheduleListReload(); if (S.openId !== null) refreshOpen(); return; }
  const id = String(e.id);
  if (S.openId === id) refreshOpen();
  if (S.indexById.has(id)) { pendingCards.add(id); flushCards(); }
  else {
    if (!S.ids.has(id)) invalidateIds(); // an item we have not seen: the id set is out of date
    // During a sync there is one event per item; reloading the whole list for each would never stop.
    // The sync-end status change and the "*" event reload once at the end.
    scheduleListReload(S.status?.sync?.running ? 5000 : 1500);
  }
}

let es = null, esTimer = 0, esDelay = 1000, esWasDown = false;
function connectEvents() {
  clearTimeout(esTimer);
  try { es?.close(); } catch { /* ignore */ }
  es = new EventSource('/api/events');
  const parse = (fn) => (ev) => { let d; try { d = JSON.parse(ev.data); } catch { return; } fn(d); };
  es.addEventListener('open', () => {
    esDelay = 1000; setConnected(true);
    if (esWasDown) { esWasDown = false; loadStatus(); loadLabels(); loadItems({ silent: true }); if (S.openId !== null) refreshOpen(); if (DP.open) loadDownloads(); }
  });
  es.addEventListener('error', () => {
    setConnected(false); esWasDown = true;
    try { es.close(); } catch { /* ignore */ }
    clearTimeout(esTimer);
    esTimer = setTimeout(connectEvents, esDelay);
    esDelay = Math.min(10000, Math.round(esDelay * 1.7));
  });
  es.addEventListener('status', parse(onStatus));
  es.addEventListener('download', parse(onDownloadEvent));
  es.addEventListener('item', parse(onItemEvent));
  es.addEventListener('labels', parse((d) => setLabels(d.labels)));
  es.addEventListener('toast', parse((d) => toast(d.level, d.message)));
}

/* ---------- keyboard + history ---------- */
document.addEventListener('keydown', (e) => {
  const t = e.target;
  const typing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
  if (e.key === 'Tab' && layers.length) {
    const root = layers[layers.length - 1].root;
    if (root) {
      const list = getFocusables(root);
      if (list.length) {
        const first = list[0], last = list[list.length - 1];
        if (e.shiftKey) {
          if (document.activeElement === first || !root.contains(document.activeElement)) { e.preventDefault(); last.focus(); }
        } else if (document.activeElement === last || !root.contains(document.activeElement)) {
          e.preventDefault(); first.focus();
        }
      } else {
        e.preventDefault();
        root.focus();
      }
    }
    return;
  }
  if (e.key === 'Escape') {
    // A menu opened with the mouse has no focus; Escape closes just the menu, not the modal below it.
    if (ctxMenu) { closeMenu(true); e.preventDefault(); return; }
    if (FP.el) { closeFloat(true); e.preventDefault(); return; }
    if (openPop) { closePop(true); e.preventDefault(); return; }
    const top = layers[layers.length - 1];
    if (top) { e.preventDefault(); top.close(); } else if (typing) t.blur(); else if (SEL.size) { e.preventDefault(); clearPicked(); }
    return;
  }
  if (ctxMenu || FP.el || openPop) return;
  if (OB.open) return;
  if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'a' && !typing && !layers.length && S.items.length) {
    e.preventDefault(); pickAll(); return;
  }
  if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
  const top = layers[layers.length - 1];
  if (top) { if (top.key && top.key(e)) e.preventDefault(); return; }
  if (e.key === '/') { e.preventDefault(); el.q.focus(); el.q.select(); return; }
  if (gridKey(e)) e.preventDefault();
});

function syncFromUrl() {
  const p = new URLSearchParams(location.search);
  const q = p.get('q') || '';
  if (q !== S.q) { S.q = q; el.q.value = q; el.qClear.hidden = !q; loadItems(); }
  const id = p.get('id');
  if (id) { if (id !== S.openId) openItem(id, { fromUrl: true }); } else hideItem();
}
window.addEventListener('popstate', syncFromUrl);

if (history.state && history.state.bmModal) history.replaceState(null, '', location.href);
setConnected(true);
// Fetch status, labels and the first page in parallel, then apply status & labels right before the initial grid renders
// so the banner, filter counts and card labels land in one paint without shifting the page.
const bootMeta = Promise.all([
  api('/api/status', { quiet: true }).catch(() => null),
  api('/api/labels', { quiet: true }).catch(() => null),
]).then(([st, lb]) => {
  if (st) onStatus(st);
  if (lb) setLabels(lb.labels, lb.palette);
  if (st && st.onboarding_done === false) openOnboarding({ auto: true });
});
renderSkeleton();
loadItems({ beforeRender: () => bootMeta });
connectEvents();
if (URLQ.get('id')) bootMeta.then(() => { if (!OB.open) openItem(URLQ.get('id'), { fromUrl: true }); });
