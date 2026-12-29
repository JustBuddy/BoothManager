// Top bar, filter bar, multi-select, library grid, avatar banner, and item actions.
import { $, add, fill, h, icon, debounce, fmtBytes, fmtDate, plural, pct, safeUrl, imgSrc, validAccent, ipath, quoteVal, bar, setBar, placeholder, shopIcon, thumbImg } from './dom.js';
import { toast, openPop, togglePop, closePop, ctxMenu, showMenu, FP, ctxPoint, closeFloat, openFloat, placeFloat, wasTransientDismissed, openDialog, confirmDialog, copyText, openExternal } from './overlays.js';
import { GRID_GAPS, DEFAULT_PREFS, prefs, savePrefs, S, el, rebuildItemIndex, enTitle, fullName, autoName, itemName, shopName, api, post, setUrl } from './state.js';
import { cardLabelsKey, cardLabels, openLabelPicker, btnLabels, renderLabelFilter } from './labels.js';
import { openAddItem, openCustomWizard } from './wizard.js';
import { openItem, closeItem, touchDetail, refreshOpen, setDetail, renderHead, searchFromModal } from './item-modal.js';
import { toggleDownloads } from './downloads.js';
import { ST, openSettings, renderUpdateCard } from './settings.js';
import { openOnboarding } from './onboarding.js';

export function applyUiPrefs() {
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

export function runSearch() {
  const v = el.q.value.trim();
  if (v === S.q) return;
  S.q = v;
  setUrl({ q: v }, 'replace');
  loadItems();
}
const runSearchDebounced = debounce(runSearch, 250);

const RECENT_KEY = 'bm.recentSearches';
const RECENT_MAX = 8;
let recent = [];
try { recent = (JSON.parse(localStorage.getItem(RECENT_KEY) || '[]') || []).filter((x) => typeof x === 'string' && x.trim()).slice(0, RECENT_MAX); } catch { /* ignore */ }
let recentAt = 0;
function saveRecent() { try { localStorage.setItem(RECENT_KEY, JSON.stringify(recent)); } catch { /* ignore */ } }
export function noteSearch(q, { needHits = false } = {}) {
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

export function setQuery(v) {
  el.q.value = v; el.qClear.hidden = !v;
  S.q = v.trim();
  setUrl({ q: S.q }, 'replace');
  loadItems();
}

let syncBusy = false;
export async function startSync(full) {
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

const PHASES = {
  idle: 'Idle', library: 'Reading library',
  metadata: 'Fetching details', images: 'Fetching images', scan: 'Scanning files',
  relations: 'Linking items', downloads: 'Downloading', translate: 'Translating', import: 'Importing',
};
let dismissedSyncError = null;
export function renderSync() {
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

export function renderDlBadge() {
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

export function isOnboarding() {
  return !!(S.loaded && !S.items.length && !S.loadError && !isFiltered());
}
// Slides a banner in or out. `key` names its content ('' hides it); true means it is shown and has to be filled again.
export function toggleBanner(wrap, box, key) {
  if (box._key === key) return false;
  box._key = key;
  clearTimeout(box._clearT);
  wrap.classList.toggle('show', !!key);
  wrap.inert = !key;
  if (!key) box._clearT = setTimeout(() => { if (!wrap.classList.contains('show')) fill(box); }, 260);
  return !!key;
}
export function renderBanner() {
  const s = S.status;
  let dismissed = false;
  try { dismissed = sessionStorage.getItem('bm.bannerDismissed') === '1'; } catch { /* ignore */ }
  const show = !!(s && (!s.has_cookie || s.logged_in === false) && !dismissed && !isOnboarding());
  if (!toggleBanner(el.bannerWrap, el.banner, show ? (s.has_cookie ? 'expired' : 'noconn') : '')) return;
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

export function renderUpdate() {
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
  if (!toggleBanner(el.updateBannerWrap, el.updateBanner, show ? `${u.tag}|${u.url || ''}|${s.version || ''}` : '')) return;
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

export function setConnected(v) {
  S.connected = v;
  el.conn.hidden = v;
  document.body.classList.toggle('offline', !v);
}


/* ---------- linked items popover (card pill) ---------- */
// Lists an item's linked avatars/assets. Built for items with hundreds of links: rows render in chunks
// (more on scroll), a filter box appears for longer lists, and a late or failed fetch never touches a newer panel.
const RP_CHUNK = 60;
const RP_FILTER_MIN = 8;
export function relPill(it) {
  const n = it.related_count;
  const label = plural(n, 'linked item', 'linked items');
  return h('button', { type: 'button', class: 'st-rel tnum', tabindex: '-1', title: label + ' (click to list)', 'aria-label': label, 'aria-haspopup': 'dialog',
    'aria-expanded': 'false', dataset: { fkey: 'rel:' + it.id } }, icon('link'), h('span', { text: String(n) }));
}
export function openRelPop(anchor, it, { keyboard = false, restore = null } = {}) {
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
      if (pill) {
        if (total) { pill.lastChild.textContent = String(total); pill.setAttribute('aria-label', plural(total, 'linked item', 'linked items')); }
        else pill.remove();
      }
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


/* ---------- multi-select in the grid ---------- */
// Ctrl+click toggles a card, Shift+click selects a range. While anything is selected a plain click toggles too.
export const SEL = new Set();
let selAnchor = -1;
const selBar = h('div', { class: 'selbar', role: 'toolbar', 'aria-label': 'Selected items', inert: true });
function setPicked(i, on) {
  const it = S.items[i];
  if (!it) return;
  if (on) SEL.add(it.id); else SEL.delete(it.id);
  cells[i]?.classList.toggle('picked', on);
}
function pickRange(a, b) {
  for (let i = Math.min(a, b); i <= Math.max(a, b); i++) setPicked(i, true);
}
export function clearPicked() {
  SEL.clear(); selAnchor = -1;
  for (const c of el.grid.querySelectorAll('.cell.picked')) c.classList.remove('picked');
  renderSelBar();
}
export function pickAll() {
  S.items.forEach((_, i) => setPicked(i, true));
  renderSelBar();
}
const pickedItems = () => S.items.filter((x) => SEL.has(x.id));
// Posts the same change to many items, 8 at a time. Returns how many failed.
async function bulkPost(items, patch, onOk) {
  let fail = 0;
  for (let i = 0; i < items.length; i += 8) {
    await Promise.all(items.slice(i, i + 8).map((it) => post('/api/items/' + ipath(it.id), patch, { quiet: true })
      .then((r) => onOk(r, it))
      .catch(() => { fail++; })));
  }
  return fail;
}
async function bulkFavorite(items, fav) {
  const todo = items.filter((it) => !!it.favorite !== fav);
  if (!todo.length) return;
  let ok = 0;
  const fail = await bulkPost(todo, { favorite: fav }, (r) => { ok++; patchCard(r); });
  if (fail && !ok) toast('error', `Could not update ${plural(fail, 'item', 'items')}.`);
  else if (fail) toast('warn', `${fav ? 'Added' : 'Removed'} ${plural(ok, 'item', 'items')}, ${fail} failed.`);
  else toast('success', fav ? `Added ${plural(ok, 'item', 'items')} to favorites.` : `Removed ${plural(ok, 'item', 'items')} from favorites.`);
}
async function bulkHidden(items, hidden) {
  const todo = items.filter((it) => !!it.hidden !== hidden);
  if (!todo.length) return;
  const done = [];
  const fail = await bulkPost(todo, { hidden }, (r, it) => { it.hidden = hidden; done.push(r || it); });
  for (const it of done) SEL.delete(it.id);
  renderSelBar();
  loadItems({ silent: true });
  if (fail && !done.length) { toast('error', `Could not ${hidden ? 'hide' : 'unhide'} ${plural(fail, 'item', 'items')}.`); return; }
  const undo = hidden && done.length ? { label: 'Undo', run: () => bulkHidden(done, false) } : null;
  if (fail) toast('warn', `${hidden ? 'Hid' : 'Unhid'} ${plural(done.length, 'item', 'items')}, ${fail} failed.`, undo);
  else toast('success', hidden ? `Hid ${plural(done.length, 'item', 'items')}. Switch Status to Hidden to see them.` : `Unhid ${plural(done.length, 'item', 'items')}.`, undo);
}
export function selMenu(restore = null) {
  const items = pickedItems();
  return [
    { label: 'Labels...', icon: 'tag', run: () => openLabelPicker(ctxPoint, items, { restore }) },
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
  showMenu({ preventDefault() {}, stopPropagation() {}, clientX: r.left, clientY: r.top - 4, target: e.currentTarget }, selMenu(e.currentTarget), { title: `${SEL.size} selected`, target: e.currentTarget, keyboard: e.detail === 0 });
} }, h('span', { text: 'More' }), icon('chevD'));
const selAllBtn = h('button', { type: 'button', class: 'btn sm ghost', text: 'Select all', onclick: pickAll });
const selClearBtn = h('button', { type: 'button', class: 'icon-btn sm', title: 'Clear selection (Esc)', 'aria-label': 'Clear selection', onclick: clearPicked }, icon('x'));

export function renderSelBar() {
  const n = SEL.size;
  document.body.classList.toggle('picking', n > 0);
  selBar.classList.toggle('show', n > 0);
  selBar.inert = !n;
  if (!n) { if (FP.key === 'sel-labels') closeFloat(); return; }
  selCount.textContent = `${n.toLocaleString()} selected`;
  const hideAll = !(n < S.items.length);
  if (hideAll && document.activeElement === selAllBtn) selClearBtn.focus({ preventScroll: true });
  selAllBtn.hidden = hideAll;
  if (FP.el && FP.key === 'sel-labels') placeFloat(false);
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
  wrap.btns = btns; wrap.sync = sync;
  return wrap;
}
const segType = segmented('Type', [['all', 'All'], ['avatar', 'Avatars'], ['asset', 'Assets']], 'type', () => loadItems());
const STATUS_OPTS = [
  ['all', 'All'], ['downloaded', 'Downloaded'], ['not_downloaded', 'Not downloaded'],
  ['updates', 'Updates'], ['favorites', 'Favorites'], ['delisted', 'Delisted'], ['custom', 'Custom'], ['hidden', 'Hidden'],
];
const ADULT_OPTS = [['show', 'Show'], ['hide', 'Hide'], ['only', 'Only']];

function statusCount(v) {
  const c = S.status?.counts;
  if (!c) return 0;
  if (v === 'updates') return c.updates || 0;
  if (v === 'not_downloaded') return c.not_downloaded || 0;
  if (v === 'hidden') return c.hidden || 0;
  return 0;
}
function openFilterMenu(anchor, { key, label, opts, prefKey, cls = '', getCount = null, isHot = null, onPick, keyboard = false }) {
  const panel = h('div', { class: 'fmenu' + (cls ? ' ' + cls : ''), role: 'dialog', 'aria-label': label });
  const listEl = h('div', { class: 'lp-list', role: 'menu' });
  panel.append(listEl);
  function draw() {
    const activeVal = listEl.contains(document.activeElement) ? document.activeElement.dataset?.val : null;
    fill(listEl, opts.map(([v, text]) => {
      const on = prefs[prefKey] === v;
      const cnt = getCount ? getCount(v) : 0;
      const hot = isHot ? isHot(v, cnt) : false;
      return h('button', {
        type: 'button', class: 'lp-row' + (on ? ' on' : ''), role: 'menuitemradio', 'aria-checked': String(on),
        dataset: { val: v },
        onclick: (e) => {
          const changed = prefs[prefKey] !== v;
          if (changed) { prefs[prefKey] = v; savePrefs(); onPick(v); loadItems(); }
          closeFloat(e.detail === 0);
        },
      },
      h('span', { class: 'fm-chk', 'aria-hidden': 'true' }, on ? icon('check') : null),
      h('span', { class: 'lp-n', text }),
      cnt > 0 ? h('span', { class: 'lp-c tnum' + (hot ? ' hot' : ''), text: cnt.toLocaleString() }) : null);
    }));
    if (activeVal) listEl.querySelector(`.lp-row[data-val="${activeVal}"]`)?.focus({ preventScroll: true });
  }
  listEl.addEventListener('keydown', (e) => {
    const rows = [...listEl.querySelectorAll('.lp-row')];
    if (!rows.length) return;
    const i = rows.indexOf(document.activeElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      rows[(i + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length]?.focus();
    } else if (e.key === 'Home') { e.preventDefault(); rows[0]?.focus(); }
    else if (e.key === 'End') { e.preventDefault(); rows[rows.length - 1]?.focus(); }
  });
  draw();
  if (openFloat(anchor, panel, { refresh: draw, key }) && keyboard) {
    setTimeout(() => (listEl.querySelector('.lp-row.on') || listEl.querySelector('.lp-row'))?.focus({ preventScroll: true }), 0);
  }
}

export const btnStatus = h('button', {
  type: 'button', class: 'fdrop fdrop-status', 'aria-haspopup': 'true', 'aria-expanded': 'false', 'aria-label': 'Filter by status',
  onclick: (e) => openFilterMenu(e.currentTarget, {
    key: 'status-filter', label: 'Filter by status', opts: STATUS_OPTS, prefKey: 'status',
    getCount: statusCount, isHot: (v, n) => v === 'updates' && n > 0,
    onPick: renderStatusFilter, keyboard: e.detail === 0,
  }),
});
export function renderStatusFilter() {
  const cur = STATUS_OPTS.find(([v]) => v === prefs.status) || STATUS_OPTS[0];
  const isAll = cur[0] === 'all';
  const cnt = statusCount(cur[0]);
  const hasUpdates = (S.status?.counts?.updates || 0) > 0;
  const showUpdDot = hasUpdates && cur[0] !== 'updates';
  fill(btnStatus,
    isAll ? h('span', { class: 'fd-k', text: 'Status' }) : null,
    h('span', { class: 'fd-v', text: cur[1] }),
    !isAll && cnt > 0 ? h('span', { class: 'fd-c tnum', text: `(${cnt.toLocaleString()})` }) : null,
    showUpdDot ? h('span', { class: 'fd-dot', 'aria-hidden': 'true' }) : null,
    icon('chevD'));
  btnStatus.classList.toggle('on', !isAll);
  btnStatus.title = showUpdDot ? `${plural(S.status.counts.updates, 'item has', 'items have')} an update` : `Status: ${cur[1]}`;
}

export const btnAdult = h('button', {
  type: 'button', class: 'fdrop fdrop-adult', 'aria-haspopup': 'true', 'aria-expanded': 'false', 'aria-label': 'Filter adult content',
  onclick: (e) => openFilterMenu(e.currentTarget, {
    key: 'adult-filter', label: 'Adult content', opts: ADULT_OPTS, prefKey: 'adult', cls: 'sm',
    onPick: renderAdultFilter, keyboard: e.detail === 0,
  }),
});
export function renderAdultFilter() {
  const cur = ADULT_OPTS.find(([v]) => v === prefs.adult) || ADULT_OPTS[0];
  const active = cur[0] !== 'show';
  fill(btnAdult, h('span', { class: 'fd-k', text: '18+' }), h('span', { class: 'fd-v', text: cur[1] }), icon('chevD'));
  btnAdult.classList.toggle('on', active);
  btnAdult.title = `Adult content: ${cur[1]}`;
}

const SORTS = [['library', 'Purchase order'], ['added', 'Date added'], ['name', 'Name'], ['published', 'Published'],
  ['size', 'Size'], ['price', 'Price'], ['wishes', 'Wishes'], ['id', 'ID'], ['shop', 'Shop'], ['label', 'Label']];
const selSort = h('select', { class: 'sel', 'aria-label': 'Sort by', onchange: () => { prefs.sort = selSort.value; savePrefs(); loadItems(); } },
  SORTS.map(([v, l]) => h('option', { value: v, text: l })));
selSort.value = prefs.sort;
const btnOrder = h('button', { type: 'button', class: 'icon-btn bordered', onclick: () => {
  prefs.order = prefs.order === 'desc' ? 'asc' : 'desc'; savePrefs(); syncOrder(); loadItems();
} }, icon('arrow'));
export function syncOrder() {
  btnOrder.classList.toggle('asc', prefs.order === 'asc');
  btnOrder.title = prefs.order === 'asc' ? 'Ascending' : 'Descending';
  btnOrder.setAttribute('aria-label', btnOrder.title + ' (toggle)');
}
const savePrefsDebounced = debounce(savePrefs, 250);
let sizeRaf = 0;
const sizeOut = h('button', { type: 'button', class: 'size-reset muted small tnum', text: prefs.size + 'px',
  onclick: () => applySize(DEFAULT_PREFS.size, true) });
const sizeRange = h('input', { type: 'range', min: 160, max: 400, step: 10, value: prefs.size, 'aria-label': 'Card size',
  oninput: () => { applySize(+sizeRange.value, false); savePrefsDebounced(); },
  onchange: () => savePrefs() });
const sizeBtnText = h('span', { class: 'fd-v tnum', text: prefs.size + 'px' });
export const btnSize = h('button', {
  type: 'button', class: 'fdrop size-btn', 'aria-haspopup': 'true', 'aria-expanded': 'false',
  'aria-label': `Card size: ${prefs.size}px`,
  onclick: (e) => openSizePop(e.currentTarget, e.detail === 0),
}, icon('grid'), sizeBtnText);
export function openSizePop(anchor = btnSize, keyboard = false) {
  const panel = h('div', { class: 'size-pop', role: 'dialog', 'aria-label': 'Card size' },
    h('div', { class: 'size-pop-head' }, h('span', { class: 'lbl', text: 'Card size' }), sizeOut),
    sizeRange);
  if (openFloat(anchor, panel, { key: 'size-pop' }) && keyboard) {
    setTimeout(() => sizeRange.focus({ preventScroll: true }), 0);
  }
}
export function applySize(val, persist = true) {
  prefs.size = val;
  sizeRange.value = String(val);
  sizeOut.textContent = val + 'px';
  sizeBtnText.textContent = val + 'px';
  const isDef = val === DEFAULT_PREFS.size;
  sizeOut.classList.toggle('dirty', !isDef);
  sizeOut.title = isDef ? `Default card size (${DEFAULT_PREFS.size}px)` : `Reset card size to ${DEFAULT_PREFS.size}px`;
  sizeOut.setAttribute('aria-label', sizeOut.title);
  btnSize.classList.toggle('dirty', !isDef);
  btnSize.title = `Card size: ${val}px`;
  btnSize.setAttribute('aria-label', btnSize.title);
  if (!sizeRaf) sizeRaf = requestAnimationFrame(() => { sizeRaf = 0; el.grid.style.setProperty('--card-size', prefs.size + 'px'); });
  if (persist) savePrefs();
}
export function setEnglish(v) {
  prefs.english = !!v;
  savePrefs();
  refreshNames();
}
// Result count lives inside the search box; the input's right padding follows its width.
const countEl = $('#qCount');
export function resetFilters(clearSearch = false) {
  Object.assign(prefs, { type: 'all', status: 'all', adult: 'show', labels: [] });
  savePrefs(); renderLabelFilter(); renderStatusFilter(); renderAdultFilter();
  segType.sync();
  if (clearSearch) setQuery('');
  else loadItems();
}
const filtResetBtn = h('button', { type: 'button', class: 'btn sm ghost filt-reset', text: 'Reset', title: 'Reset all filters', hidden: true, onclick: () => resetFilters(false) });
const filtersHome = h('div', { class: 'filters-home' });
const filtersOut = () => el.filters.parentNode === el.filtPop;
let filtersAbove = false;
function setFiltBtn(show) {
  el.filtSlot.classList.toggle('show', show);
  el.filtSlot.inert = !show;
}
let draggingSize = false;
const endSizeDrag = () => {
  if (!draggingSize) return;
  draggingSize = false;
  if (filtersOut() && !filtersAbove) {
    if (FP.el && el.filters.contains(FP.anchor)) closeFloat();
    closePop();
  }
};
export function updateFiltBadge() {
  const n = (prefs.type !== 'all') + (prefs.status !== 'all') + (prefs.adult !== 'show') + (prefs.labels?.length > 0);
  const b = el.filtBtn.querySelector('.badge');
  b.hidden = !n; b.textContent = String(n);
  el.filtBtn.classList.toggle('on', !!n);
  filtResetBtn.hidden = !n;
}

export function updateFilterCounts() {
  renderStatusFilter();
  if (FP.key === 'status-filter') FP.refresh?.();
}
export function updateCount() {
  countEl.textContent = !S.loaded ? 'Loading...' : S.loadError ? '' : plural(S.total, 'item', 'items');
}


/* ============================================================ grid */
export const cells = [];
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
function cellEl(it, idx, cls, label, card) {
  const li = h('li', { class: cls + (it.is_adult ? ' adult' : '') + (SEL.has(it.id) ? ' picked' : ''), tabindex: idx === 0 ? '0' : '-1', role: 'button', 'aria-label': label, dataset: { idx, id: it.id } }, card);
  li._lkey = cardLabelsKey(it);
  li._item = it;
  const ac = validAccent(it.accent);
  if (ac) li.style.setProperty('--accent', ac);
  return li;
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
  return cellEl(it, idx, 'cell', a11y, card);
}
/* ---------- avatar banner (search hit) ---------- */
// A search for an avatar's name puts it first (`pinned`); index 0 then renders as a full-row banner instead of a card.
// It is still a grid cell, so click, selection, context menu, keyboard and live patching work unchanged.
const heroCache = new Map(); // id -> { at, data, p }: detail for the linked-items strip
export function invalidateHero(id = null) {
  if (id == null) heroCache.clear();
  else heroCache.delete(String(id));
}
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
      : it.dl_state === 'complete' && act('', 'folder', 'Open folder', () => openFolder(it.id)),
    act('ghost', 'chevD', 'More', (e) => { const r = e.currentTarget.getBoundingClientRect(); showMenu({ clientX: r.left, clientY: r.bottom + 4, preventDefault() {}, stopPropagation() {} }, itemMenu(it, { open: false }), { title: name, target: e.currentTarget, keyboard: e.detail === 0 }); },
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
  const li = cellEl(it, idx, 'cell hero', a11y, card);
  const hac = heroAccent(validAccent(it.accent));
  if (hac) li.style.setProperty('--hero-acc', hac);
  return li;
}
function ensureGlow(cell) {
  if (!prefs.cardGlow || cell._glow) return;
  cell._glow = true;
  const it = cell._item || S.items[+cell.dataset.idx];
  const src = it && imgSrc(it.thumb_url);
  if (src) cell.prepend(h('img', { class: 'glow', src, alt: '', draggable: 'false', 'aria-hidden': 'true' }));
}
function startGif(cell) {
  if (!prefs.animGifs) return;
  const it = cell._item || S.items[+cell.dataset.idx];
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
  img._owner = cell;
  const show = () => requestAnimationFrame(() => {
    const owner = img._owner;
    if (owner && owner._anim === img && !owner._animTimer) img.classList.add('loaded');
  });
  img.onload = show;
  img.onerror = () => {
    const owner = img._owner;
    if (owner && owner._anim === img) { clearTimeout(owner._animTimer); owner._animTimer = null; img.remove(); owner._anim = null; }
  };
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
// Moves an already-loaded thumbnail (and its blur veil) to the cell's new version, so patching a card never blinks black.
function adoptThumb(old, n) {
  const oldImg = old.querySelector('img.th.loaded');
  const newImg = n.querySelector('img.th');
  if (!oldImg || !newImg || oldImg.dataset.src !== newImg.dataset.src) return;
  io.unobserve(newImg);
  oldImg.classList.add('instant');
  const oldVeil = old.querySelector('.blur-veil');
  const newVeil = n.querySelector('.blur-veil');
  newImg.replaceWith(oldImg);
  if (oldVeil && newVeil && oldVeil.querySelector('.th-blur')?.dataset.src === oldImg.dataset.src) {
    newVeil.replaceWith(oldVeil);
  } else if (newVeil && prefs.adultBlur) {
    const vi = newVeil.querySelector('.th-blur');
    if (vi) vi.src = oldImg.dataset.src;
  }
}
export function replaceCell(idx) {
  // Cells are mounted in chunks: one that is not mounted yet is built from S.items when its chunk comes.
  // Writing it here would leave a hole in `cells` and shift every later card's index.
  const old = cells[idx];
  if (!old) return;
  const n = makeCell(S.items[idx], idx);
  const focused = document.activeElement === old;
  n.tabIndex = old.tabIndex;
  if (old.classList.contains('sel')) n.classList.add('sel');
  if (old.classList.contains('ctx-on')) { n.classList.add('ctx-on'); if (ctxMenu?.target === old) ctxMenu.target = n; }
  const loadedSrc = old.querySelector('img.th.loaded')?.dataset.src;
  adoptThumb(old, n);
  const oldGlow = old.querySelector('.glow');
  if (oldGlow && loadedSrc && loadedSrc === imgSrc(S.items[idx]?.thumb_url)) {
    n._glow = true;
    n.prepend(oldGlow);
  }
  if (old._animTimer) { clearTimeout(old._animTimer); old._animTimer = null; old._anim?.remove(); old._anim = null; }
  const oldAnim = old._anim;
  const newAnimSrc = imgSrc(S.items[idx]?.thumb_anim_url);
  if (oldAnim && oldAnim.dataset.src === newAnimSrc) {
    const nThumb = n.querySelector('.thumb');
    if (nThumb) {
      old._anim = null;
      oldAnim._owner = n;
      n._anim = oldAnim;
      nThumb.insertBefore(oldAnim, nThumb.querySelector('.blur-veil, .bdgs'));
    }
  } else if ((old.matches(':hover') || n.classList.contains('sel')) && newAnimSrc) {
    startGif(n);
  }
  old.replaceWith(n);
  if (focused) n.focus({ preventScroll: true });
  cells[idx] = n;
}
export function refreshNames() {
  S.items.forEach((it, i) => {
    const c = cells[i]; if (!c) return;
    if (c.classList.contains('hero')) { replaceCell(i); return; }
    const n = itemName(it);
    const nameEl = c.querySelector('.name');
    if (nameEl && nameEl.textContent !== n) nameEl.textContent = n;
    const full = fullName(it);
    const cardEl = c.querySelector('.card');
    if (cardEl && cardEl.title !== full) cardEl.title = full;
    const sh = shopName(it) || ' ';
    const shopEl = c.querySelector('.shop');
    if (shopEl && shopEl.textContent !== sh) shopEl.textContent = sh;
  });
  if (S.detail) renderHead();
}

function sameValue(a, b) {
  if (a === b) return true;
  if (!Array.isArray(a) && !Array.isArray(b)) return false;
  const aa = a || [], bb = b || [];
  if (aa.length !== bb.length) return false;
  for (let i = 0; i < aa.length; i++) if (aa[i] !== bb[i]) return false;
  return true;
}
const itemSummaryEq = (a, b) => !!a && !!b && [...SUMMARY_KEYS, ...OPTIONAL_KEYS].every((k) => sameValue(a[k], b[k]));

// Placeholder cards while the first page loads. On a slow drive (a network share) that takes a few
// seconds; locally they never show, because they fade in only after a short delay (see .cell.skel).
export function renderSkeleton() {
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

export function renderGrid() {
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
      const maxBatch = 48;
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
    let work = 0, scanned = 0;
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
          adoptThumb(hit.cell, cell);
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
      scanned++;
      if (((work >= 36 && (work & 3) === 0) || (scanned & 127) === 0) && performance.now() - t0 >= 8) break;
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
  'wish_count', 'published_at', 'size_bytes', 'file_count', 'dl_state', 'has_update', 'favorite', 'hidden', 'delisted', 'related_count', 'display_name', 'labels', 'pinned'];
// Left out of the JSON when empty/false, so a missing key means "none".
const OPTIONAL_KEYS = ['short_name', 'short_name_ja', 'thumb_anim_url', 'folder_missing', 'shop_icon'];
export function patchCard(d) {
  invalidateHero(d.id);
  const i = S.indexById.get(d.id);
  if (i === undefined) return;
  const cur = S.items[i];
  let changed = false;
  for (const k of SUMMARY_KEYS) if (k in d && !sameValue(cur[k], d[k])) { cur[k] = d[k]; changed = true; }
  if ('name' in d) for (const k of OPTIONAL_KEYS) if (!sameValue(cur[k], d[k])) { cur[k] = d[k]; changed = true; }
  if (changed && cells[i]) replaceCell(i);
}

let listCtl = null;
export async function loadItems({ silent = false, beforeRender = null } = {}) {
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
}
// Knowing every library id lets descriptions link to in-app items. Loaded lazily only when a
// description actually mentions a Booth item link not yet in S.ids.
let idsGen = 0;
let idsPromise = null;
export const invalidateIds = () => { S.idsFull = false; idsGen++; idsPromise = null; };
export function collectAllIds() {
  if (S.idsFull) return Promise.resolve();
  if (idsPromise) return idsPromise;
  const gen = idsGen;
  idsPromise = (async () => {
    try {
      const r = await api('/api/items?adult=show', { quiet: true });
      if (gen !== idsGen) return;
      S.ids.clear();
      for (const x of r?.items || []) S.ids.add(x.id);
      S.idsFull = true;
    } catch { /* retry lazily next time */ }
    finally { if (gen === idsGen) idsPromise = null; }
  })();
  return idsPromise;
}
// One reload at a time. A sooner request pulls a pending later one forward (the sync-end reload must
// not wait behind a slow one scheduled during the sync); a later request never delays a pending one.
export const scheduleListReload = (() => {
  let t = null, due = 0;
  return (ms = 800) => {
    const at = Date.now() + ms;
    if (t) { if (at >= due) return; clearTimeout(t); }
    due = at;
    t = setTimeout(() => { t = null; loadItems({ silent: true }); }, ms);
  };
})();

export function isFiltered() {
  return !!S.q || prefs.type !== 'all' || prefs.status !== 'all' || prefs.adult === 'hide' || prefs.adult === 'only' || prefs.labels?.length > 0;
}
export function renderEmpty() {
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
function cellItem(c) {
  if (!c) return null;
  const id = c._item?.id ?? c.dataset?.id;
  if (id != null) {
    const idx = S.indexById.get(id);
    if (idx !== undefined) return { idx, it: S.items[idx] };
  }
  const idx = +c.dataset.idx;
  return S.items[idx] ? { idx, it: S.items[idx] } : null;
}

/* ---------- item actions (grid cards, linked tiles, item header) ---------- */
export function searchFor(q) {
  noteSearch(q);
  if (S.openId !== null) { searchFromModal(q); return; }
  setQuery(q); window.scrollTo({ top: 0 });
}
export function boothUrl(it) {
  if (it.source === 'custom') return null;
  return it.url || (it.booth_id ? `https://booth.pm/items/${it.booth_id}` : null);
}
export function itemMenu(it, { open = true, extra = [] } = {}) {
  const id = it.id;
  const connected = S.status?.logged_in === true;
  const url = boothUrl(it);
  const canDl = it.file_count > 0 && (it.dl_state === 'none' || it.dl_state === 'partial');
  return [
    open && { label: 'Open', icon: 'open', run: () => openItem(id) },
    canDl && { label: it.dl_state === 'partial' ? 'Download missing files' : 'Download files', icon: 'download', disabled: !connected,
      hint: connected ? '' : 'Connect your Booth account in Settings first.', run: () => itemDownload(id) },
    { label: 'Open folder', icon: 'folder', run: () => openFolder(id) },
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
export const openFolder = (id) => post(`/api/items/${ipath(id)}/open`).catch(() => {});
// Copies one changed field into the item view. False when that item is not the open one.
export function patchDetail(r, key) {
  if (S.detail?.id !== r.id) return false;
  touchDetail(); S.detail[key] = r[key]; renderHead();
  return true;
}
/* ---------- rename ---------- */
// A user-given name replaces the title in the grid, the item view and downloads. It is searchable and
// counts for linking, like an alias. Saving the automatic name (or nothing) goes back to automatic.
export async function saveName(it, value) {
  const v = String(value || '').trim().replace(/\s+/g, ' ');
  const name = !v || v === autoName(it) ? null : v;
  if (name === (it.display_name || null)) return true;
  try {
    const r = await post('/api/items/' + ipath(it.id), { display_name: name });
    const gridIt = S.items[S.indexById.get(it.id)];
    if (gridIt !== it) it.display_name = r.display_name;
    patchCard(r);
    patchDetail(r, 'display_name');
    toast('success', name ? `Renamed to "${name}".` : 'Back to the automatic name.');
    return true;
  } catch { return false; }
}
export function renameDialog(it) {
  const finish = () => hide();
  const input = h('input', { type: 'text', class: 'in', value: itemName(it), maxlength: 200, 'aria-label': 'Name', spellcheck: 'false', autocomplete: 'off' });
  const save = async () => { save.btn.disabled = true; if (await saveName(it, input.value)) finish(); else save.btn.disabled = false; };
  save.btn = h('button', { class: 'btn primary', type: 'button', onclick: save, text: 'Save' });
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); save(); } });
  const auto = autoName(it);
  const dlg = h('div', { class: 'dialog confirm rename', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Rename', tabindex: '-1' },
    h('div', { class: 'dlg-head' }, h('h3', { text: 'Rename' }), h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: finish }, icon('x'))),
    input,
    h('p', { class: 'muted small', text: it.is_avatar
      ? 'Shown instead of the Booth title. Assets that mention this name are linked to the avatar.'
      : 'Shown instead of the Booth title. It also counts for linking this item to avatars.' }),
    it.display_name ? h('p', { class: 'muted small' }, 'Automatic name: ', h('b', { text: auto })) : null,
    h('div', { class: 'row end' },
      it.display_name ? h('button', { class: 'btn', type: 'button', text: 'Use automatic name', onclick: async () => { if (await saveName(it, '')) finish(); } }) : null,
      h('button', { class: 'btn', type: 'button', onclick: finish, text: 'Cancel' }), save.btn));
  const hide = openDialog(dlg, finish);
  setTimeout(() => { input.focus(); input.select(); }, 30);
}
// Click on the title in the item view: edit it in place. Enter or leaving the field saves, Escape cancels.
export function editTitleInline(h2) {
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
export async function itemDownload(id) {
  try { const r = await post(`/api/items/${ipath(id)}/download`, {}); toast('success', r?.queued ? `Queued ${plural(r.queued, 'file', 'files')}.` : 'Nothing to download.'); }
  catch { /* toasted */ }
  if (S.openId === String(id)) refreshOpen();
}
const busyItemActs = new Set();
// Runs one action per key at a time: a second click while it is running does nothing.
async function runOnce(key, fn) {
  if (busyItemActs.has(key)) return;
  busyItemActs.add(key);
  try { await fn(); } catch { /* toasted */ }
  finally { busyItemActs.delete(key); }
}
export const toggleFavorite = (it) => runOnce('fav:' + it.id, async () => {
  const r = await post('/api/items/' + ipath(it.id), { favorite: !it.favorite });
  const gridIt = S.items[S.indexById.get(it.id)];
  if (gridIt !== it) it.favorite = r.favorite;
  patchCard(r);
  if (!patchDetail(r, 'favorite') && S.detail) refreshOpen();
});
export const toggleHidden = (it) => runOnce('hide:' + it.id, async () => {
  const r = await post('/api/items/' + ipath(it.id), { hidden: !it.hidden });
  it.hidden = r.hidden;
  if (SEL.delete(it.id)) renderSelBar();
  if (!patchDetail(r, 'hidden') && S.detail) refreshOpen();
  loadItems({ silent: true });
  toast('info', r.hidden ? `Hid "${itemName(r)}". Switch Status to Hidden to find it.` : `Unhid "${itemName(r)}".`,
    r.hidden ? { label: 'Undo', run: () => toggleHidden(r) } : null);
});
export const dismissUpdate = (id) => runOnce('upd:' + id, async () => {
  const r = await post('/api/items/' + ipath(id), { dismiss_update: true });
  patchCard(r);
  if (S.openId === r.id) setDetail(r);
});
export const refreshingItems = new Set();
export async function refreshItem(id, btn = null) {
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
export async function removeItem(it) {
  const custom = it.source === 'custom';
  const ok = custom
    ? await confirmDialog('Delete this custom item?', `"${itemName(it)}" is removed from BoothManager. Its folder in Assets, with all its images and files, goes to the Recycle Bin, so you can still restore it from there.`, 'Delete', true)
    : it.source === 'local'
      ? await confirmDialog('Remove from library?', `"${itemName(it)}" is removed from BoothManager. ${it.folder_missing ? 'Its folder is already gone from Assets.' : 'Its folder in Assets goes to the Recycle Bin, so you can still restore it from there.'}`, 'Remove', true)
      : await confirmDialog('Remove from library?', `"${itemName(it)}" is removed from BoothManager and its folder in Assets (downloaded files and images) goes to the Recycle Bin. You can add it again by its link.`, 'Remove', true);
  if (!ok) return;
  try {
    await post(`/api/items/${ipath(it.id)}/remove`);
    invalidateHero(it.id);
    S.ids.delete(it.id);
    if (S.openId === it.id) closeItem();
    toast('success', custom ? 'Deleted. The folder is in the Recycle Bin.' : 'Removed.');
  } catch { /* toasted */ }
}

export function selectCell(i, scroll = true, mark = true) {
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

export function gridKey(e) {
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


export function initTopBar() {
  new ResizeObserver(() => document.documentElement.style.setProperty('--head-h', el.top.offsetHeight + 'px')).observe(el.top);

  el.searchIc.append(icon('search'));
  el.qClear.append(icon('x'));
  el.qHelpBtn.append(icon('help'));
  el.q.value = S.q;
  el.qClear.hidden = !S.q;
  el.q.addEventListener('input', () => { el.qClear.hidden = !el.q.value; runSearchDebounced(); noteTypedSearch(); });
  el.q.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { runSearch(); noteSearch(S.q); el.q.blur(); }
    else if (e.key === 'ArrowDown' && !el.q.value && openPop?.pop !== el.qRecent) { e.preventDefault(); openRecent(true); }
    else if (e.key === 'Escape') {
      if (openPop) { closePop(); e.stopPropagation(); return; }
      if (el.q.value) { setQuery(''); } else el.q.blur();
      e.stopPropagation();
    }
  });
  el.qClear.addEventListener('click', () => { setQuery(''); el.q.focus(); });
  el.q.addEventListener('blur', () => { if (el.q.value.trim() === S.q) noteSearch(S.q, { needHits: true }); });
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
}

export function initGrid() {
  document.body.append(selBar);
  selBar.append(selCount, selLblBtn, selMoreBtn, selAllBtn, selClearBtn);
  syncOrder();
  applySize(prefs.size, false);
  {
    const tail = $('#qTail');
    new ResizeObserver(() => { el.q.style.paddingRight = (tail.offsetWidth + 14) + 'px'; }).observe(tail);
  }
  el.filters.append(
    h('div', { class: 'filters-l' }, segType, btnStatus, btnLabels, btnAdult, filtResetBtn),
    h('div', { class: 'filters-r' }, selSort, btnOrder, btnSize));
  renderStatusFilter();
  renderAdultFilter();
  renderLabelFilter();

  // Filters stay reachable after scrolling: once they leave the screen, a header button shows
  // them in a popover. A placeholder keeps the page from jumping while they are borrowed.
  el.filters.replaceWith(filtersHome);
  filtersHome.append(el.filters);
  sizeRange.addEventListener('pointerdown', () => { draggingSize = true; });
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
  el.grid.addEventListener('click', (e) => {
    if (e.target.closest('.hero-act, .hero-tile')) return;
    const pill = e.target.closest('.st-rel');
    if (pill) {
      const hit = cellItem(pill.closest('.cell'));
      if (hit) openRelPop(pill, hit.it, { keyboard: e.detail === 0, restore: pill.closest('.cell') });
      return;
    }
    if (wasTransientDismissed()) return;
    const c = e.target.closest('.cell');
    const hit = cellItem(c);
    if (!hit) return;
    const { idx, it } = hit;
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
    const hit = cellItem(c);
    if (!hit) return;
    const { idx, it } = hit;
    if (SEL.size > 1 && SEL.has(it.id)) { showMenu(e, selMenu(c), { title: `${SEL.size} selected`, target: c }); return; }
    const peek = it.related_count > 0 && { label: 'List linked items', icon: 'link', run: () => {
      const pill = c.querySelector('.st-rel');
      openRelPop(pill && pill.offsetParent ? pill : c, it, { keyboard: !e.clientX && !e.clientY, restore: c });
    } };
    showMenu(e, itemMenu(it, { extra: [peek, { label: SEL.has(it.id) ? 'Deselect' : 'Select', icon: 'check', hint: 'Ctrl+click or Shift+click cards to select several.',
      run: () => { setPicked(idx, !SEL.has(it.id)); selAnchor = idx; renderSelBar(); } }] }), { title: itemName(it), target: c });
  });
  el.grid.addEventListener('mousemove', () => {
    if (selIdx >= 0) {
      const prev = cells[selIdx];
      if (prev?.classList.contains('sel')) { prev.classList.remove('sel'); syncGif(prev); }
      if (prev && document.activeElement === prev) { prev.blur(); selIdx = -1; }
    }
  });
  el.grid.addEventListener('focusin', (e) => {
    const c = e.target.closest?.('.cell');
    if (c && c.dataset.idx != null) selIdx = +c.dataset.idx;
  });
}