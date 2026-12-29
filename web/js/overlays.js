// Toasts, modal layer stack, popovers, context menus, floating panels, and clipboard/image actions.
import { h, icon, safeUrl, imgSrc } from './dom.js';

const toastBox = h('div', { id: 'toasts', 'aria-live': 'polite' });
document.body.append(toastBox);
export function toast(level, message, action = null) {
  level = ['info', 'success', 'warn', 'error'].includes(level) ? level : 'info';
  message = String(message ?? '');
  if (!action) {
    for (const t of toastBox.children) {
      if (t.dataset.msg === message && t._refresh) { t._refresh(); return; }
    }
  }
  const ttl = action ? 7000 : level === 'error' ? 8000 : 4500;
  let timer = 0, rmTimer = 0;
  const kill = () => {
    clearTimeout(timer); clearTimeout(rmTimer);
    el.classList.add('out');
    rmTimer = setTimeout(() => el.remove(), 220);
  };
  const actBtn = action ? h('button', { type: 'button', class: 'toast-act', text: action.label, onclick: (e) => {
    e.stopPropagation(); kill(); action.run();
  } }) : null;
  const el = h('div', { class: 'toast ' + level, role: level === 'error' ? 'alert' : 'status', dataset: { msg: message } },
    h('span', { class: 't-msg', text: message }), actBtn);
  el._refresh = () => {
    clearTimeout(timer); clearTimeout(rmTimer);
    el.classList.remove('out');
    timer = setTimeout(kill, ttl);
  };
  el.addEventListener('click', kill);
  toastBox.append(el);
  while (toastBox.children.length > 5) toastBox.firstChild.remove();
  timer = setTimeout(kill, ttl);
}

/* ============================================================ overlays / layers */
export const layers = [];
const FOCUSABLE_SEL = 'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), summary, [tabindex]:not([tabindex="-1"])';
export function getFocusables(root) {
  if (!root) return [];
  return [...root.querySelectorAll(FOCUSABLE_SEL)].filter((el) => {
    if (el.hidden || el.closest('[hidden], [inert]')) return false;
    return el.checkVisibility ? el.checkVisibility() : el.offsetParent !== null || getComputedStyle(el).position === 'fixed';
  });
}
export function pushLayer(l) {
  if (l.prevFocus === undefined) {
    const a = document.activeElement;
    // Only restore focus on close if the opener had keyboard focus (or text-input focus),
    // so dismissing a mouse-opened modal with Esc doesn't leave a stuck :focus-visible highlight.
    const restore = a instanceof HTMLElement && (a.matches?.(':focus-visible') || a.classList.contains('sel') || /^(INPUT|TEXTAREA|SELECT)$/.test(a.tagName));
    l.prevFocus = restore ? a : (layers.length > 0 ? layers[layers.length - 1].root : null);
  }
  layers.push(l);
  lockUpdate();
}
export function removeLayer(l, { restoreFocus = true } = {}) {
  const i = layers.indexOf(l);
  if (i >= 0) layers.splice(i, 1);
  lockUpdate();
  const prev = l.prevFocus;
  l.prevFocus = null;
  if (!restoreFocus || !prev) return;
  requestAnimationFrame(() => {
    const top = layers[layers.length - 1];
    if (prev.isConnected && !prev.closest('[hidden], [inert]') && (!top || top.root?.contains(prev))) {
      prev.focus({ preventScroll: true });
    }
  });
}
// Locking hides the page scrollbar. Its width is put back as padding so the page behind a dialog doesn't shift.
let lockTimer = 0;
export function lockUpdate() {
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
export function makeOverlay(cls) {
  const o = h('div', { class: 'overlay ' + cls, hidden: true });
  document.body.append(o);
  return o;
}
export function showOv(o) {
  o.hidden = false;
  requestAnimationFrame(() => requestAnimationFrame(() => o.classList.add('open')));
}
export function hideOv(o) {
  o.classList.remove('open');
  setTimeout(() => { if (!o.classList.contains('open')) o.hidden = true; }, 200);
}
// Closes an overlay only when the press started AND ended on the backdrop.
export function backdropClose(o, fn) {
  let down = false;
  o.addEventListener('pointerdown', (e) => { down = e.target === o; });
  o.addEventListener('click', (e) => { if (down && e.target === o) fn(); down = false; });
}

let dlgUid = 0;
export const nextDlgUid = () => ++dlgUid;
// Shows `dlg` in its own overlay; `close` handles Esc and presses on the backdrop. Returns the function that removes it.
export function openDialog(dlg, close, { restoreFocus } = {}) {
  const ov = makeOverlay('confirm-ov');
  const layer = { lock: true, root: dlg, close, ...(restoreFocus !== undefined ? { prevFocus: restoreFocus } : {}) };
  ov.append(dlg);
  backdropClose(ov, close);
  pushLayer(layer); showOv(ov);
  let closed = false;
  return (opts) => {
    if (closed) return;
    closed = true;
    ov.inert = true;
    removeLayer(layer, opts); hideOv(ov); setTimeout(() => ov.remove(), 260);
  };
}
export function confirmDialog(title, message, okText = 'Confirm', danger = false) {
  return new Promise((resolve) => {
    const uid = ++dlgUid;
    const tid = 'dlg-t-' + uid, mid = 'dlg-m-' + uid;
    const finish = (v) => { hide(); resolve(v); };
    const cancel = h('button', { class: 'btn', type: 'button', onclick: () => finish(false), text: 'Cancel' });
    const ok = h('button', { class: 'btn ' + (danger ? 'danger' : 'primary'), type: 'button', onclick: () => finish(true), text: okText });
    const hide = openDialog(h('div', { class: 'dialog confirm', role: 'alertdialog', 'aria-modal': 'true', 'aria-labelledby': tid, 'aria-describedby': mid, tabindex: '-1' },
      h('h3', { id: tid, text: title }), h('p', { id: mid, text: message }),
      h('div', { class: 'row end' }, cancel, ok)), () => finish(false));
    const initial = danger ? cancel : ok;
    setTimeout(() => { if (initial.isConnected) initial.focus(); }, 30);
  });
}

// Simple popover anchored below a trigger inside a position:relative wrapper.
export let openPop = null;
export let popDismissedAt = 0;
const resetPop = (pop) => Object.assign(pop.style, { right: '', left: '', maxHeight: '' });
export function clampPop(pop, trigger = openPop?.trigger) {
  resetPop(pop);
  if (pop.id === 'filtPop' && trigger && pop.offsetParent) {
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
export function togglePop(pop, trigger, onClose) {
  if (openPop && openPop.pop === pop) { closePop(); return; }
  closePop();
  clearTimeout(pop._closeT);
  pop.classList.remove('closing');
  pop.hidden = false;
  clampPop(pop, trigger);
  openPop = { pop, trigger, onClose };
  trigger?.setAttribute('aria-expanded', 'true');
}
export function closePop(restoreFocus = false) {
  if (!openPop) return;
  const o = openPop;
  openPop = null;
  o.trigger?.setAttribute('aria-expanded', 'false');
  clearTimeout(o.pop._closeT);
  const done = () => {
    o.pop.classList.remove('closing');
    o.pop.hidden = true;
    resetPop(o.pop);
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
export let ctxMenu = null;
export let ctxDismissedAt = 0;
export function closeMenu(restoreFocus = false) {
  if (!ctxMenu) return;
  const m = ctxMenu;
  ctxMenu = null;
  m.target?.classList.remove('ctx-on');
  m.el.classList.add('closing');
  setTimeout(() => m.el.remove(), 130);
  if (restoreFocus === true && m.target?.isConnected && !m.target.closest('[inert]')) m.target.focus({ preventScroll: true });
}
export function showMenu(e, items, { title, target, keyboard } = {}) {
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
  menu.style.left = Math.round(Math.max(6, Math.min(x, innerWidth - mw - 6))) + 'px';
  menu.style.top = Math.round(Math.max(6, Math.min(y + mh > innerHeight - 6 ? y - mh : y, innerHeight - mh - 6))) + 'px';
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
  const isKb = keyboard !== undefined ? !!keyboard : (!e.clientX && !e.clientY);
  if (isKb) menu.querySelector('.ctx-i:not(:disabled)')?.focus();
}
document.addEventListener('pointerdown', (e) => { if (ctxMenu && !ctxMenu.el.contains(e.target)) { ctxDismissedAt = performance.now(); closeMenu(); } }, true);
window.addEventListener('blur', () => closeMenu());
window.addEventListener('resize', () => closeMenu());
document.addEventListener('scroll', () => closeMenu(), true);
// The browser's own menu only where it is useful: text fields, links and selected text.
document.addEventListener('contextmenu', (e) => {
  if (e.defaultPrevented) return;
  if (e.target.closest?.('input, textarea, select, [contenteditable], .desc a')) return;
  if (String(getSelection() || '').trim()) return;
  e.preventDefault();
});

export async function copyText(text, msg = 'Copied.') {
  try { await navigator.clipboard.writeText(text); toast('success', msg); }
  catch { toast('error', 'Could not copy to the clipboard.'); }
}
export function imageFilename(url) {
  try {
    const seg = decodeURIComponent(new URL(url, location.href).pathname.split('/').pop() || '');
    if (seg && /\.[a-z0-9]{2,5}$/i.test(seg)) return seg;
  } catch { /* ignore */ }
  return 'image.png';
}
export async function copyImage(imgEl, url) {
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
export function downloadImage(url) {
  const safe = safeUrl(url);
  if (!safe) return;
  const sameOrigin = (() => { try { return new URL(safe, location.href).origin === location.origin; } catch { return false; } })();
  if (!sameOrigin) { openExternal(safe); return; }
  const a = h('a', { href: safe, download: imageFilename(safe), hidden: true });
  document.body.append(a);
  a.click();
  a.remove();
}
export function openExternal(url) { if (safeUrl(url)) window.open(url, '_blank', 'noopener,noreferrer'); }


/* ---------- floating panel ---------- */
// Anchored to an element or a point. Unlike .pop it can open from inside the filter popover or a dialog.
// `key` names the opener, so a button that was re-rendered while its panel was open still closes it.
export const FP = { el: null, anchor: null, refresh: null, key: null, restore: undefined };
export let floatDismissedAt = 0;
export let ctxPoint = { x: 0, y: 0 };
export function closeFloat(restoreFocus = false) {
  if (!FP.el) return;
  const { el: p, anchor } = FP;
  const back = FP.restore === undefined ? anchor : FP.restore;
  FP.el = null; FP.anchor = null; FP.refresh = null; FP.key = null; FP.restore = undefined;
  anchor?.setAttribute?.('aria-expanded', 'false');
  p.classList.add('closing');
  setTimeout(() => p.remove(), 130);
  if (restoreFocus === true && back?.isConnected && !back.closest?.('[inert]')) back.focus?.({ preventScroll: true });
}
// Returns false when the click on the anchor closed its own panel instead.
export function openFloat(anchor, panel, { refresh, key = null, restore } = {}) {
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
export function placeFloat(first) {
  const { el: panel, anchor } = FP;
  const r = anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : { left: anchor.x, right: anchor.x, top: anchor.y, bottom: anchor.y };
  const below = innerHeight - r.bottom - 12, above = r.top - 12;
  if (first) panel.dataset.down = String(below >= 260 || below >= above);
  const avail = panel.dataset.down === 'true' ? below : above;
  panel.style.maxHeight = Math.max(140, Math.floor(avail)) + 'px';
  if (panel.dataset.down === 'true') { panel.style.top = Math.round(r.bottom + 6) + 'px'; panel.style.bottom = ''; }
  else { panel.style.bottom = Math.round(innerHeight - r.top + 6) + 'px'; panel.style.top = ''; }
  panel.style.left = Math.round(Math.max(8, Math.min(r.left, innerWidth - panel.offsetWidth - 8))) + 'px';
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
window.addEventListener('resize', () => closeFloat());


export function wasTransientDismissed(ms = 350) {
  const now = performance.now();
  return now - popDismissedAt < ms || now - ctxDismissedAt < ms || now - floatDismissedAt < ms;
}

export function closeAllTransient() {
  closeMenu();
  closeFloat();
  closePop();
}