// Slide-over downloads manager panel.
import { fill, h, icon, throttleTrailing, fmtBytes, fmtSpeed, fmtTime, plural, ipath, bar, setBar, thumbImg } from './dom.js';
import { toast, pushLayer, removeLayer, makeOverlay, showOv, hideOv, backdropClose, confirmDialog, closePop, showMenu, copyText } from './overlays.js';
import { prefs, S, el, enTitle, api, post, statusAt } from './state.js';
import { openItem, progressParts } from './item-modal.js';
import { loadStatus } from './main.js';

/* ============================================================ downloads panel */
export const DP = { open: false, data: null, rows: new Map(), seq: 0, dataAt: 0 };
export function buildPanel() {
  if (DP.ov) return;
  DP.ov = makeOverlay('panel-ov');
  // Runs a download action with its button disabled; the summary refresh decides whether it comes back on.
  const run = async (btn, action) => {
    btn.disabled = true;
    try { await action(); await Promise.all([loadDownloads(), loadStatus()]); } catch { /* toasted */ }
    finally { renderDlSummary(); }
  };
  DP.pause = h('button', { type: 'button', class: 'btn sm', 'aria-label': 'Pause or resume downloads',
    onclick: () => run(DP.pause, () => post(DP.data?.paused ? '/api/downloads/resume' : '/api/downloads/pause')) });
  DP.summary = h('div', { class: 'muted small tnum' });
  DP.body = h('div', { class: 'panel-body' });
  DP.retry = h('button', { type: 'button', class: 'btn sm', onclick: () => run(DP.retry, () => post('/api/downloads/retry-failed')) },
    icon('retry'), h('span', { text: 'Retry failed' }));
  DP.cancelAll = h('button', { type: 'button', class: 'btn sm', onclick: async () => {
    if (await confirmDialog('Cancel all downloads?', 'Every active and queued download will be stopped.', 'Cancel all', true)) {
      run(DP.cancelAll, () => post('/api/downloads/cancel-all'));
    }
  } }, icon('x'), h('span', { text: 'Cancel all' }));
  DP.all = h('button', { type: 'button', class: 'btn sm primary', onclick: async () => {
    if (await confirmDialog('Download everything missing?', 'This queues every file in your library that is not downloaded yet. That can be a lot of data.', 'Download everything')) {
      run(DP.all, async () => { const r = await post('/api/downloads/all'); toast('success', `Queued ${plural(r?.queued ?? 0, 'file', 'files')}.`); });
    }
  } }, icon('download'), h('span', { text: 'Download everything missing' }));
  const tb = h('div', { class: 'toolbar' }, DP.pause, DP.retry, DP.cancelAll, DP.all);
  DP.panel = h('aside', { class: 'panel', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Downloads', tabindex: '-1' },
    h('div', { class: 'panel-head' }, h('div', {}, h('h2', { text: 'Downloads' }), DP.summary),
      h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: closeDownloads }, icon('x'))),
    tb, DP.body);
  DP.ov.append(DP.panel);
  backdropClose(DP.ov, closeDownloads);
  DP.layer = { lock: true, root: DP.panel, close: closeDownloads };
}
export function toggleDownloads() { DP.open ? closeDownloads() : openDownloads(); }
export function openDownloads() {
  buildPanel();
  if (DP.open) return;
  closePop();
  DP.open = true;
  pushLayer(DP.layer); showOv(DP.ov);
  el.dlBtn.classList.add('on');
  setTimeout(() => { if (DP.open) DP.panel.focus({ preventScroll: true }); }, 30);
  loadDownloads();
}
export function closeDownloads() {
  if (!DP.open) return;
  DP.open = false;
  removeLayer(DP.layer); hideOv(DP.ov);
  el.dlBtn.classList.remove('on');
}
export async function loadDownloads() {
  const seq = ++DP.seq;
  let data;
  try { data = await api('/api/downloads', { quiet: true }); } catch { return; }
  if (seq !== DP.seq) return;
  DP.data = data;
  DP.dataAt = performance.now();
  if (DP.open) renderDownloads();
}
export const loadDownloadsThrottled = throttleTrailing(loadDownloads, 1200);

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
  if (kind === 'active') parts.push(...progressParts(r, speed));
  else if (kind === 'queued') parts.push('Waiting' + (r.size ? ' · ' + fmtBytes(r.size) : ''));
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
export function renderDownloads() {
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
export function renderDlSummary() {
  const s = S.status?.downloads;
  if (!DP.summary) return;
  const d = DP.data;
  const useData = !!d && DP.dataAt >= statusAt;
  const nActive = useData ? (d.active || []).length : (s ? s.active : (d?.active || []).length);
  const nQueued = useData ? (d.queued || []).length : (s ? s.queued : (d?.queued || []).length);
  const nFailed = useData ? (d.failed || []).length : (s ? s.failed : (d?.failed || []).length);
  const nBusy = nActive + nQueued;
  const paused = !!(useData ? d.paused : (s ? s.paused : d?.paused));
  DP.pause.disabled = !nBusy && !paused;
  DP.retry.disabled = !nFailed;
  DP.cancelAll.disabled = !nBusy;
  const connected = S.status?.logged_in === true;
  DP.all.disabled = !connected;
  DP.all.title = connected ? '' : 'Connect your Booth account in Settings first.';
  const speed = useData ? (d.active || []).reduce((acc, r) => acc + (r.speed_bps || 0), 0) : (s?.speed_bps || 0);
  DP.summary.textContent = (s || d) ? `${nActive} active · ${nQueued} queued · ${nFailed} failed` + (speed > 0 ? ' · ' + fmtSpeed(speed) : '') : '';
}
export function onPanelDownload(e) {
  if (!DP.open) return;
  const row = DP.rows.get(e.id);
  if (row && row.kind === 'active' && e.state === 'downloading') {
    row.r.bytes_done = e.bytes_done ?? row.r.bytes_done;
    row.r.speed_bps = e.speed_bps || 0;
    if (e.size != null) row.r.size = e.size;
    fillDlSub(row, row.r.speed_bps);
    if (row.bar) setBar(row.bar, row.r.bytes_done, row.r.size);
  } else loadDownloadsThrottled();
}
