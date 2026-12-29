// Live SSE connection, global keyboard/history handlers, and app boot.
import { URLQ, throttleTrailing, ipath } from './dom.js';
import { toast, layers, getFocusables, openPop, closePop, ctxMenu, closeMenu, FP, closeFloat } from './overlays.js';
import { S, el, api, touchStatusAt, consumeIgnorePop } from './state.js';
import { setLabels, loadLabels } from './labels.js';
import { initTopBar, initGrid, renderSync, renderDlBadge, renderBanner, renderUpdate, setConnected, updateFilterCounts, renderSkeleton, renderEmpty, patchCard, loadItems, scheduleListReload, invalidateIds, invalidateHero, SEL, clearPicked, pickAll, gridKey } from './grid.js';
import { M, openItem, hideItem, refreshOpen, renderModal, onModalDownload } from './item-modal.js';
import { DP, loadDownloads, loadDownloadsThrottled, renderDlSummary, onPanelDownload } from './downloads.js';
import { ST, showSection, loadTrInfo, renderTrStatus } from './settings.js';
import { OB, openOnboarding, closeOnboarding } from './onboarding.js';

initTopBar();
initGrid();

/* ============================================================ live events + boot */
export async function loadStatus() {
  try { onStatus(await api('/api/status', { quiet: true })); } catch { /* ignore */ }
}
export function onStatus(s) {
  if (!s) return;
  const was = S.status?.sync?.running;
  const trWas = S.status?.translate?.running;
  const wasObDone = S.status?.onboarding_done;
  const wasLoggedIn = S.status?.logged_in === true;
  const prevDl = S.status?.downloads;
  const dlChanged = !prevDl || !s.downloads || prevDl.active !== s.downloads.active
    || prevDl.queued !== s.downloads.queued || prevDl.failed !== s.downloads.failed || prevDl.paused !== s.downloads.paused;
  S.status = s;
  touchStatusAt();
  if (OB.open && OB.autoOpened && !OB.busy && wasObDone === false && s.onboarding_done === true) closeOnboarding();
  if (ST.open && ST.cur === 'translation') { if (trWas && !s.translate?.running) loadTrInfo(); else renderTrStatus(); }
  renderSync(); renderDlBadge(); renderBanner(); renderUpdate(); updateFilterCounts();
  if (wasLoggedIn !== (s.logged_in === true) && S.detail && M.ov) renderModal(false);
  if (!S.items.length && S.loaded) renderEmpty();
  if (was && !s.sync?.running) scheduleListReload(500);
  if (DP.open) { renderDlSummary(); if (dlChanged) loadDownloadsThrottled(); }
  if (ST.open && ST.cur === 'account' && S.settings && (S.settings.has_cookie !== s.has_cookie || S.settings.logged_in !== s.logged_in)) {
    S.settings.has_cookie = s.has_cookie; S.settings.logged_in = s.logged_in;
    if (!ST.pane.contains(document.activeElement)) showSection('account');
  }
}

const lastDl = new Map();
const pendingCards = new Set();
let flushingCards = false;
const flushCards = throttleTrailing(async () => {
  if (flushingCards || !pendingCards.size) return;
  if (S.status?.sync?.running) { pendingCards.clear(); return; }
  flushingCards = true;
  try {
    const ids = [...pendingCards].slice(0, 20);
    ids.forEach((i) => pendingCards.delete(i));
    await Promise.all(ids.map(async (id) => {
      try { patchCard(await api('/api/items/' + ipath(id), { quiet: true })); }
      catch (e) { if (e?.status === 404) S.ids.delete(id); }
    }));
  } finally {
    flushingCards = false;
    if (pendingCards.size) flushCards();
  }
}, 1000);
function onDownloadEvent(e) {
  if (!e) return;
  onModalDownload(e); onPanelDownload(e);
  if (lastDl.get(e.id) !== e.state) {
    if (lastDl.size >= 2000) lastDl.delete(lastDl.keys().next().value);
    lastDl.set(e.id, e.state);
    if (e.item_id != null && S.indexById.has(String(e.item_id))) { pendingCards.add(String(e.item_id)); flushCards(); }
  }
}
function onItemEvent(e) {
  if (!e) return;
  if (e.id === '*') { invalidateHero(); invalidateIds(); scheduleListReload(); if (S.openId !== null) refreshOpen(); return; }
  const id = String(e.id);
  invalidateHero(id);
  if (S.openId === id) refreshOpen();
  if (S.indexById.has(id)) {
    if (S.status?.sync?.running) scheduleListReload(5000);
    else { pendingCards.add(id); flushCards(); }
  } else {
    if (!S.ids.has(id)) invalidateIds(); // an item we have not seen: the id set is out of date
    // During a sync there is one event per item; reloading the whole list for each would never stop.
    // The sync-end status change and the "*" event reload once at the end.
    scheduleListReload(S.status?.sync?.running ? 5000 : 1500);
  }
}

let es = null, esTimer = 0, esDelay = 1000, esWasDown = false, esStopped = false;
export function stopEvents() {
  esStopped = true;
  clearTimeout(esTimer);
  try { es?.close(); } catch { /* ignore */ }
  es = null;
}
export function connectEvents() {
  if (esStopped) return;
  clearTimeout(esTimer);
  try { es?.close(); } catch { /* ignore */ }
  es = new EventSource('/api/events');
  const parse = (fn) => (ev) => { let d; try { d = JSON.parse(ev.data); } catch { return; } fn(d); };
  es.addEventListener('open', () => {
    esDelay = 1000; setConnected(true);
    if (esWasDown) { esWasDown = false; loadStatus(); loadLabels(); loadItems({ silent: true }); if (S.openId !== null) refreshOpen(); if (DP.open) loadDownloads(); }
  });
  es.addEventListener('error', () => {
    if (esStopped) return;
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
  if (e.key === 'Tab') {
    if (ctxMenu) { e.preventDefault(); closeMenu(true); return; }
    const trapRoot = FP.el || (layers.length ? layers[layers.length - 1].root : null);
    if (trapRoot) {
      const list = getFocusables(trapRoot);
      if (list.length) {
        const first = list[0], last = list[list.length - 1];
        if (e.shiftKey) {
          if (document.activeElement === first || !trapRoot.contains(document.activeElement)) { e.preventDefault(); last.focus(); }
        } else if (document.activeElement === last || !trapRoot.contains(document.activeElement)) {
          e.preventDefault(); first.focus();
        }
      } else {
        e.preventDefault();
        trapRoot.focus();
      }
      return;
    }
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

export function syncFromUrl() {
  if (consumeIgnorePop()) return;
  if (OB.open) return;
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
  if (st && !S.status) onStatus(st);
  if (lb) setLabels(lb.labels, lb.palette);
  if (st && st.onboarding_done === false) openOnboarding({ auto: true });
});
renderSkeleton();
loadItems({ beforeRender: () => bootMeta });
connectEvents();
if (URLQ.get('id')) bootMeta.then(() => { if (!OB.open && S.openId === null) openItem(URLQ.get('id'), { fromUrl: true }); });