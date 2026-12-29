// User-defined labels, card label pills, label picker, and label filter popover.
import { add, fill, h, icon, plural } from './dom.js';
import { FP, closePop, closeFloat, openFloat } from './overlays.js';
import { prefs, savePrefs, S, api, post, setUrl } from './state.js';
import { cells, loadItems } from './grid.js';
import { M, hideItem, touchDetail, renderHead } from './item-modal.js';
import { DP, closeDownloads } from './downloads.js';
import { ST, closeSettings, renderLabelSettings, openSettings } from './settings.js';

/* ============================================================ labels */
// The user's own groups. The list comes from /api/labels and live `labels` events; items carry label ids.
export const L = { list: [], byId: new Map(), palette: [], _key: '' };
export function setLabels(list, palette) {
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
export async function loadLabels() {
  try { const r = await api('/api/labels', { quiet: true }); setLabels(r?.labels, r?.palette); } catch { /* ignore */ }
}
export const labelColor = (l) => (l && /^#[0-9a-f]{6}$/i.test(l.color) ? l.color : '#78716c');
// Black or white text, whichever reads better on the label color (WCAG relative luminance).
export function labelFg(hex) {
  const n = parseInt(hex.slice(1), 16);
  const lin = (c) => { c /= 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; };
  const lum = 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
  return lum > 0.179 ? '#111' : '#fff';
}
export function tint(node, l) {
  const c = labelColor(l);
  node.style.setProperty('--lc', c);
  node.style.setProperty('--lf', labelFg(c));
  return node;
}
export const labelDot = (l) => tint(h('span', { class: 'ldot' }), l);
export const itemLabels = (it) => (it?.labels || []).map((id) => L.byId.get(id)).filter(Boolean);
// A label pill. With onClick the name is a button; with remove it gets an x.
export function labelPill(l, { onClick, remove } = {}) {
  return tint(h('span', { class: 'lpill' + (remove ? ' rm' : ''), title: l.name },
    onClick ? h('button', { type: 'button', class: 'lp-t', text: l.name, title: `Show items labeled "${l.name}"`, onclick: onClick })
      : h('span', { class: 'lp-t', text: l.name }),
    remove ? h('button', { type: 'button', class: 'lp-x', title: 'Remove label', 'aria-label': `Remove label ${l.name}`, onclick: remove }, icon('x')) : null), l);
}
export function cardLabelsKey(it) {
  const ls = itemLabels(it);
  if (!ls.length) return '';
  return ls.map((l) => `${l.id}:${l.name}:${l.color}`).join('|');
}
export function cardLabels(it) {
  const ls = itemLabels(it);
  if (!ls.length) return null;
  const MAX = 3;
  return h('div', { class: 'bdgs bl' }, ls.slice(0, MAX).map((l) => labelPill(l)),
    ls.length > MAX ? h('span', { class: 'lpill more', text: '+' + (ls.length - MAX) }) : null);
}
export function updateCardLabels(i) {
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
export function refreshCardLabels() {
  for (let i = 0; i < cells.length; i++) updateCardLabels(i);
}
export const sortLabelIds = (ids) => [...new Set(ids)].filter((id) => L.byId.has(id))
  .sort((a, b) => L.byId.get(a).position - L.byId.get(b).position || a - b);
// Applies an item's new labels everywhere it is shown, without waiting for the live event.
export function setItemLabels(it, ids) {
  const sorted = sortLabelIds(ids);
  it.labels = sorted;
  const i = S.indexById.get(it.id);
  if (i !== undefined) { S.items[i].labels = sorted; updateCardLabels(i); }
  if (S.detail?.id === it.id) { touchDetail(); S.detail.labels = sorted; renderHead(); }
}
export async function removeLabelFrom(it, l) {
  try {
    await post('/api/labels/assign', { items: [it.id], remove: [l.id] });
    setItemLabels(it, (it.labels || []).filter((x) => x !== l.id));
  } catch { /* toasted */ }
}
export function showLabel(l) {
  if (ST.open) closeSettings();
  if (DP.open) closeDownloads();
  if (S.openId !== null) { hideItem(); setUrl({ id: '' }, 'clear'); }
  prefs.labels = [l.id]; savePrefs();
  renderLabelFilter(); loadItems();
  window.scrollTo({ top: 0 });
}


/* ---------- label picker ---------- */
// Checkbox list of labels for one or more items. Every click applies at once.
export function openLabelPicker(anchor, items, keyOrOpts = null) {
  const { key = null, restore } = typeof keyOrOpts === 'string' ? { key: keyOrOpts } : (keyOrOpts || {});
  items = items.filter(Boolean);
  if (!items.length) return;
  const search = h('input', { type: 'text', class: 'in sm', maxlength: 40, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Find or create a label',
    placeholder: L.list.length ? 'Find or create a label' : 'Name your first label' });
  const list = h('div', { class: 'lp-list', role: 'menu' });
  const head = items.length > 1 ? h('div', { class: 'ctx-title', text: `Labels for ${plural(items.length, 'item', 'items')}` }) : null;
  const panel = h('div', { class: 'lpick', role: 'dialog', 'aria-label': items.length > 1 ? `Labels for ${plural(items.length, 'item', 'items')}` : 'Labels' }, head, search, list,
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
        setLabels([...L.list.filter((x) => x.id !== r.label.id), r.label]);
        for (const it of items) setItemLabels(it, [...(it.labels || []), r.label.id]);
      }
      if (FP.el === panel) draw();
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
  if (openFloat(anchor, panel, { refresh: draw, key, restore })) setTimeout(() => search.focus(), 0);
}


/* ---------- label filter (filter bar) ---------- */
export const btnLabels = h('button', { type: 'button', class: 'fdrop lf-btn', 'aria-haspopup': 'true', 'aria-expanded': 'false', 'aria-label': 'Filter by label',
  onclick: (e) => openLabelFilter(e.currentTarget) });
export function renderLabelFilter() {
  const picked = prefs.labels || [];
  const one = picked.length === 1 ? picked[0] : null;
  let kids;
  if (!picked.length) kids = [h('span', { class: 'fd-k', text: 'Labels' }), h('span', { class: 'fd-v', text: 'Any' })];
  else if (one === 'none') kids = [h('span', { class: 'ldot none' }), h('span', { class: 'fd-v', text: 'No label' })];
  else if (one != null) { const l = L.byId.get(one); kids = [l ? labelDot(l) : null, h('span', { class: 'fd-v', text: l ? l.name : '1 label' })]; }
  else kids = [h('span', { class: 'fd-v', text: `${picked.length} labels · ${prefs.labelMode === 'all' ? 'all' : 'any'}` })];
  fill(btnLabels, kids, icon('chevD'));
  btnLabels.classList.toggle('on', picked.length > 0);
}
export function setLabelFilter(list, mode) {
  prefs.labels = list;
  if (mode) prefs.labelMode = mode;
  savePrefs(); renderLabelFilter(); loadItems();
}
export function openLabelFilter(anchor) {
  const panel = h('div', { class: 'lpick lfilt', role: 'dialog', 'aria-label': 'Filter by label' });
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
