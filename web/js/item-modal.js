// Fullscreen image viewer, carousel, and item detail modal (Files, Details, Description tabs).
import { add, fill, h, icon, debounce, fmtBytes, fmtSpeed, fmtEta, fmtDate, plural, pct, safeUrl, imgSrc, extLink, cssStr, ipath, quoteVal, bar, setBar, shopIcon, thumbImg, chipEditor } from './dom.js';
import { toast, pushLayer, removeLayer, makeOverlay, showOv, hideOv, backdropClose, nextDlgUid, confirmDialog, ctxDismissedAt, showMenu, FP, closeFloat, placeFloat, wasTransientDismissed, copyText, copyImage, downloadImage, openExternal } from './overlays.js';
import { prefs, savePrefs, S, el, enTitle, fullName, itemName, shopName, api, post, setUrl, bumpIgnorePop } from './state.js';
import { itemLabels, labelPill, removeLabelFrom, showLabel, openLabelPicker } from './labels.js';
import { customStoreLabel, openCustomWizard } from './wizard.js';
import { cells, invalidateHero, replaceCell, patchCard, loadItems, collectAllIds, noteSearch, itemMenu, openFolder, editTitleInline, itemDownload, toggleFavorite, toggleHidden, dismissUpdate, refreshingItems, refreshItem } from './grid.js';
import { DP, closeDownloads } from './downloads.js';

/* ============================================================ carousel + fullscreen viewer */
// Context menu entries for picture `i`; `imgEl` is its element when it is already on screen.
export function imageMenu(images, i, go, imgEl) {
  const src = images[i];
  const many = images.length > 1;
  return [
    { label: 'Copy image', icon: 'copy', run: () => copyImage(imgEl, src) },
    safeUrl(src) && { label: 'Download image', icon: 'download', run: () => downloadImage(src) },
    safeUrl(src) && { label: 'Open image', icon: 'external', run: () => openExternal(src) },
    many && '-',
    many && { label: 'Next image', icon: 'chevR', run: () => go(1) },
    many && { label: 'Previous image', icon: 'chevL', run: () => go(-1) },
  ];
}
export function openViewer(images, start, onChange) {
  const ov = makeOverlay('viewer-ov');
  ov.setAttribute('role', 'dialog');
  ov.setAttribute('aria-modal', 'true');
  ov.setAttribute('aria-label', 'Image viewer');
  ov.tabIndex = -1;
  let i = start;
  const img = h('img', { alt: '', draggable: 'false' });
  const counter = h('div', { class: 'v-count', 'aria-live': 'polite' });
  const show = () => { img.src = images[i]; counter.textContent = images.length > 1 ? `${i + 1} / ${images.length}` : ''; };
  const go = (d) => { i = (i + d + images.length) % images.length; show(); onChange?.(i); };
  const layer = {
    lock: true, root: ov, close: finish,
    key(e) { if (images.length < 2) return false; if (e.key === 'ArrowLeft') go(-1); else if (e.key === 'ArrowRight') go(1); else return false; return true; },
  };
  let closed = false;
  function finish() {
    if (closed) return;
    closed = true;
    ov.inert = true;
    removeLayer(layer); hideOv(ov); setTimeout(() => ov.remove(), 260);
  }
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
    showMenu(e, imageMenu(images, i, go, img));
  });
  let lastWheel = 0;
  ov.addEventListener('wheel', (e) => {
    if (images.length < 2) return;
    e.preventDefault();
    const now = performance.now();
    if (now - lastWheel < 320) return;
    const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
    if (Math.abs(d) < 4) return;
    lastWheel = now;
    go(d > 0 ? 1 : -1);
  }, { passive: false });
  show(); pushLayer(layer); showOv(ov);
  setTimeout(() => { if (!closed && closeBtn.isConnected) closeBtn.focus({ preventScroll: true }); }, 30);
}

const CAR_STRIP_MAX = 24;
// Local item images (/media/<id>/<file>) use cached downscaled variants in the carousel strip,
// backdrop, and main slides (for huge >2 MB images), while fullscreen/open-image keep originals.
function carImgUrl(src, kind) {
  const m = /^\/media\/([^/?#]+)\/([^/?#]+)$/.exec(src);
  return m ? `/thumbs/img/${m[1]}/${m[2]}?s=${kind}` : src;
}
export function makeCarousel() {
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
    if (prevSrc && prevSrc === cachedThumb && track.firstChild && (!root.classList.contains('adult') || !prefs.adultBlur)) {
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
        tabindex: i === 0 ? '0' : '-1', 'aria-selected': String(i === 0), 'aria-label': `Image ${i + 1} of ${imgs.length}`,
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
        b.tabIndex = i === idx ? 0 : -1;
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
      if (wasTransientDismissed()) return;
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
    showMenu(e, [{ label: 'View full screen', icon: 'image', run: () => openViewer(imgs, idx, (i) => goto(i, true)) },
      ...imageMenu(imgs, idx, go, null)]);
  });
  return { el: root, set, go, goto, stop: () => clearTimeout(preloadTimer), setAdult: (b) => root.classList.toggle('adult', !!b) };
}

/* ============================================================ item modal */
export const M = {};
const STATE_L = { available: 'Not downloaded', queued: 'Queued', downloading: 'Downloading', done: 'Downloaded', failed: 'Failed', ignored: 'Ignored' };
const TABS = [['files', 'Files'], ['details', 'Details'], ['desc', 'Description']];

export function buildItemModal() {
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
  M.pDetails.addEventListener('focusout', () => {
    queueMicrotask(async () => {
      if (M.savingNote) await M.savingNote;
      if (M.pendingDetails && S.detail && !M.pDetails.contains(document.activeElement) && !M.hasUnsavedNote?.()) {
        M.pendingDetails = false;
        renderModal(false);
      }
    });
  });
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
      if (M.body?.contains(document.activeElement)) return false;
      if (e.key === 'ArrowLeft') M.car.go(-1); else M.car.go(1);
      return true;
    },
  };
  M.rows = new Map();
}
export function setTab(k, resetScroll = true) {
  prefs.tab = k; savePrefs();
  for (const [kk, b] of Object.entries(M.tabBtns)) {
    b.classList.toggle('on', kk === k);
    b.tabIndex = kk === k ? 0 : -1;
    b.setAttribute('aria-selected', String(kk === k));
  }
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
  const idx = S.indexById.get(id);
  const s = idx !== undefined ? S.items[idx] : undefined;
  return {
    ...(s || { id, name: 'Loading...', is_adult: false, favorite: false, delisted: false, has_update: false, labels: [] }),
    _stub: true, description: null, description_en: null, tags: [], images: s?.thumb_url ? [s.thumb_url] : [],
    downloadables: [], local_files: [], avatars: [], assets: [], more_by_shop: [], features: {}, note: '', aliases: [],
  };
}

let openStubTimer = 0;
let openCtl = null;
export async function openItem(id, { fromUrl = false } = {}) {
  id = String(id);
  if (!fromUrl && S.q) noteSearch(S.q);
  buildItemModal();
  clearTimeout(openStubTimer);
  openCtl?.abort();
  const ctl = new AbortController();
  openCtl = ctl;
  const wasOpen = S.openId !== null;
  if (wasOpen && S.openId !== id) {
    M.flushNote?.();
    M.flushNote = null;
    M.hasUnsavedNote = null;
    M.pendingDetails = false;
  }
  S.openId = id;
  touchDetail();
  if (!fromUrl) setUrl({ id }, wasOpen ? 'replace' : 'push');
  if (!wasOpen) pushLayer(M.layer);
  M.imgKey = null; M.filesKey = null; M.detailsKey = null; M.descKey = null;
  // Delay showing the stub briefly so local fetches (<10ms) render the final layout directly without a jump.
  let shown = wasOpen;
  const focusModal = () => { if (!wasOpen && S.openId === id && !M.dialog.contains(document.activeElement)) M.dialog.focus({ preventScroll: true }); };
  const show = (d, loading) => {
    S.detail = d;
    M.dialog.classList.toggle('loading', loading);
    renderModal(true);
    M.body.scrollTop = 0; M.dialog.scrollTop = 0;
    if (!shown) { shown = true; showOv(M.ov); setTimeout(focusModal, 30); }
  };
  openStubTimer = setTimeout(() => { if (S.openId === id && !ctl.signal.aborted) show(stubDetail(id), true); }, 80);
  try {
    const d = await api('/api/items/' + ipath(id), { signal: ctl.signal });
    clearTimeout(openStubTimer);
    if (ctl.signal.aborted || S.openId !== id) return;
    show(d, false);
    patchCard(d);
  } catch (e) {
    clearTimeout(openStubTimer);
    if (e?.name === 'AbortError' || ctl.signal.aborted) return;
    if (S.openId === id) closeItem();
  } finally {
    if (openCtl === ctl) openCtl = null;
  }
}
export function closeItem() {
  if (S.openId === null) return;
  const hadModalState = !!(history.state && history.state.bmModal);
  hideItem();
  if (hadModalState) { bumpIgnorePop(); history.back(); }
  else setUrl({ id: '' }, 'clear');
}
export function hideItem() {
  M.flushNote?.();
  M.flushNote = null;
  M.hasUnsavedNote = null;
  M.pendingDetails = false;
  clearTimeout(openStubTimer);
  openCtl?.abort();
  openCtl = null;
  M.car?.stop?.();
  if (S.openId === null) return;
  S.openId = null; S.detail = null;
  if (FP.key === 'item-labels') closeFloat();
  removeLayer(M.layer); hideOv(M.ov);
}

// Counts local changes to the open item. A refresh GET that started before the latest change would
// bring back the older state, so its response is dropped (and fetched again once).
let detailSeq = 0;
export const touchDetail = () => { detailSeq++; };
export const refreshOpen = debounce(async () => {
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
export function bumpRelCount(id, by, from) {
  invalidateHero(id);
  if (from?.id) invalidateHero(from.id);
  if (from?.hidden) return;
  const i = S.indexById.get(id);
  if (i === undefined) return;
  S.items[i].related_count = Math.max(0, (S.items[i].related_count || 0) + by);
  if (cells[i]) replaceCell(i);
}
export function setDetail(d, rerender = true, opts = null) {
  touchDetail();
  invalidateHero(d.id);
  S.detail = d;
  if (rerender) renderModal(false, opts);
  patchCard(d);
}

export function renderModal(full, { forceDetails = false } = {}) {
  const d = S.detail;
  if (!d || !M.ov) return;
  const scrollTop = M.body.scrollTop;
  const activeTab = prefs.tab in M.tabBtns ? prefs.tab : 'files';
  const renaming = M.head?.contains(document.activeElement) && document.activeElement.tagName === 'INPUT';
  if (full || !renaming) renderHead();
  M.car.setAdult(d.is_adult);
  const key = d.id + '|' + (d.images || []).join('|');
  if (key !== M.imgKey) { M.imgKey = key; M.car.set(d.images, d.thumb_url); }
  const fKey = JSON.stringify([d.id, d._stub, d.source, d.has_update, d.folder, d.downloadables, d.local_files, S.status?.logged_in === true, refreshingItems.has(d.id)]);
  if (full || fKey !== M.filesKey) { M.filesKey = fKey; M.dirtyFiles = true; }
  const editing = !forceDetails && (!!M.savingNote || (M.pDetails.contains(document.activeElement) && /^(INPUT|TEXTAREA)$/.test(document.activeElement.tagName)));
  const dKey = JSON.stringify([d.id, d._stub, d.shop_name, d.shop_name_en, d.avatars, d.assets, d.tags, d.note, d.aliases, d.more_by_shop]);
  if (full || forceDetails || (!editing && dKey !== M.detailsKey)) { M.detailsKey = dKey; M.dirtyDetails = true; M.pendingDetails = false; }
  else if (editing && dKey !== M.detailsKey) { M.pendingDetails = true; }
  const descKey = JSON.stringify([d.id, d._stub, d.description, d.description_en]);
  if (full || descKey !== M.descKey) { M.descKey = descKey; M.dirtyDesc = true; }
  { const n = (d.downloadables?.length || 0) + (d.local_files?.length || 0); M.tabBtns.files.querySelector('.tc').textContent = n ? String(n) : ''; }
  setTab(activeTab, full);
  if (!full) M.body.scrollTop = scrollTop;
}

export function renderHead() {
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
    title: favLabel, 'aria-label': favLabel, disabled: d._stub,
    onclick: async () => { favBtn.disabled = true; await toggleFavorite(d); if (favBtn.isConnected) favBtn.disabled = false; } }, icon('star'));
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

export function searchFromModal(q) {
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
// Size, speed and time left of a running download.
export function progressParts(d, speed) {
  const parts = [d.size ? `${fmtBytes(d.bytes_done)} / ${fmtBytes(d.size)} (${pct(d.bytes_done, d.size)}%)` : fmtBytes(d.bytes_done)];
  if (speed > 0) {
    parts.push(fmtSpeed(speed));
    const eta = d.size ? fmtEta((d.size - d.bytes_done) / speed) : '';
    if (eta) parts.push(eta + ' left');
  }
  return parts;
}
function fillSub(sub, d, speed) {
  const parts = [h('span', { class: 'st-pill ' + d.state, text: STATE_L[d.state] || d.state })];
  if (d.state === 'downloading') parts.push(...progressParts(d, speed));
  else parts.push(d.size != null ? fmtBytes(d.size) : 'size unknown');
  if (d.filename && d.label && d.filename !== d.label) parts.push(d.filename);
  fill(sub, ...parts.flatMap((p, i) => (i ? [h('span', { class: 'sep', text: '·' }), p] : [p])));
}
/** Downloads need a Booth login; disable the button (with a hint) while not connected. */
function needLogin(b) {
  if (S.status?.logged_in !== true) { b.disabled = true; b.title = 'Connect your Booth account in Settings first.'; }
  return b;
}
async function deleteLocalCopy(d, btn) {
  const msg = `"${d.label || d.filename || 'This file'}" will be deleted from your disk. ` + (d.removed
    ? "Booth no longer offers this file, so you won't be able to download it again."
    : 'You can download it again later if it is still on Booth.');
  if (await confirmDialog('Delete local copy?', msg, 'Delete', true)) fileAction(d, 'delete', btn);
}
function fileActions(d) {
  const btn = (label, ic, fn, cls = '') => h('button', { type: 'button', class: 'btn sm ' + cls, onclick: fn }, icon(ic), h('span', { text: label }));
  const act = (a) => (e) => fileAction(d, a, e.currentTarget);
  switch (d.state) {
    case 'available': return d.removed ? [] : [needLogin(btn('Download', 'download', act('download'), 'primary')), btn('Ignore', 'eyeOff', act('ignore'), 'ghost')];
    case 'queued': case 'downloading': return [btn('Cancel', 'x', act('cancel'))];
    case 'failed': return d.removed ? [] : [needLogin(btn('Retry', 'retry', act('download'), 'primary')), btn('Ignore', 'eyeOff', act('ignore'), 'ghost')];
    case 'ignored': return d.removed ? [] : [btn('Unignore', 'eye', act('unignore'))];
    case 'done': return [btn('Show in folder', 'folder', act('reveal')),
      btn('Delete local copy', 'trash', (e) => deleteLocalCopy(d, e.currentTarget), 'ghost danger-t')];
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
    d.state === 'done' && safeUrl(d.url) && { label: 'Open file', icon: 'external', run: () => openExternal(d.url) },
    d.state === 'done' && { label: 'Show in folder', icon: 'folder', run: act('reveal') },
    '-',
    (d.state === 'available' || d.state === 'failed') && !d.removed && { label: 'Ignore', icon: 'eyeOff', run: act('ignore') },
    d.state === 'ignored' && !d.removed && { label: 'Unignore', icon: 'eye', run: act('unignore') },
    name && { label: 'Copy file name', icon: 'copy', run: () => copyText(name, 'File name copied.') },
    d.state === 'done' && '-',
    d.state === 'done' && { label: 'Delete local copy', icon: 'trash', danger: true, run: () => deleteLocalCopy(d) },
  ];
}
export async function fileAction(d, action, btn = null) {
  if (btn) btn.disabled = true;
  const origId = S.detail?.id;
  try {
    const r = await post(`/api/downloadables/${ipath(d.id)}/${action}`);
    const det = S.detail;
    if (det && det.id === origId && det.downloadables) {
      touchDetail();
      const i = det.downloadables.findIndex((x) => x.id === d.id);
      if (i >= 0 && r) {
        if (r.deleted) det.downloadables.splice(i, 1);
        else det.downloadables[i] = { ...det.downloadables[i], ...r };
      }
      if (!M.pFiles.hidden) renderFiles();
      else M.dirtyFiles = true;
    }
    if (action === 'ignore') {
      toast('info', `Ignored "${d.label || d.filename || 'file'}".`, { label: 'Undo', run: () => fileAction(d, 'unignore') });
    }
    if (action !== 'reveal' && S.openId === origId) refreshOpen();
  } catch { /* toasted */ }
  finally { if (btn && btn.isConnected) btn.disabled = false; }
}

export function renderFiles() {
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
    await itemDownload(d.id);
    if (b.isConnected) b.disabled = !canAll || d._stub;
  } }, icon(allDone ? 'check' : 'download'), h('span', { text: allDone ? 'All downloaded' : 'Download all' })));
  const openDirBtn = h('button', { class: 'btn sm' + (allDone && !custom ? ' primary' : ''), type: 'button', disabled: d._stub, onclick: () => openFolder(d.id) }, icon('folder'), h('span', { text: 'Open folder' }));
  const tb = custom ? h('div', { class: 'toolbar' },
    h('button', { class: 'btn primary sm', type: 'button', disabled: d._stub, onclick: () => openCustomWizard(d) }, icon('edit'), h('span', { text: 'Edit item' })),
    openDirBtn)
  : h('div', { class: 'toolbar' },
    allDone ? openDirBtn : dlAllBtn,
    allDone ? dlAllBtn : openDirBtn,
    h('button', { class: 'btn sm', type: 'button', disabled: d._stub || refreshingItems.has(d.id), title: 'Refetch metadata and images from Booth', onclick: (e) => refreshItem(d.id, e.currentTarget) },
      icon('sync'), h('span', { text: refreshingItems.has(d.id) ? 'Refreshing...' : 'Refresh from Booth' })));
  const upd = d.has_update ? h('div', { class: 'upd-box' }, icon('alert'),
    h('span', {}, h('b', { text: 'Update available. ' }), 'New files were added after you first downloaded this item (marked NEW).'),
    h('button', { class: 'btn sm', type: 'button', onclick: () => dismissUpdate(d.id), text: 'Dismiss update' })) : null;

  const list = dls.length
    ? h('div', { class: 'files' }, dls.map(fileRow))
    : h('p', { class: 'muted empty-note', text: d._stub ? 'Loading...' : 'No downloadable files are listed for this item.' });
  const locals = (d.local_files || []);
  const localBox = locals.length ? h('div', {},
    h('div', { class: 'lbl sec', text: custom ? 'Files' : 'Local extra files' }),
    h('div', { class: 'files' }, locals.map((f) => h('div', { class: 'file st-done', oncontextmenu: (e) => showMenu(e, [
      safeUrl(f.url) && { label: 'Open file', icon: 'external', run: () => openExternal(f.url) },
      { label: 'Open folder', icon: 'folder', run: () => openFolder(d.id) },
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
export function onModalDownload(e) {
  const d = S.detail;
  if (!d || S.openId !== String(e.item_id)) return;
  const f = (d.downloadables || []).find((x) => x.id === e.id);
  if (!f) { refreshOpen(); return; }
  touchDetail();
  const changed = f.state !== e.state;
  f.state = e.state; f.bytes_done = e.bytes_done ?? f.bytes_done;
  if (e.size != null) f.size = e.size;
  if (e.filename) f.filename = e.filename;
  f.error = e.error ?? null;
  if (changed) {
    if (!M.pFiles.hidden) renderFiles();
    else M.dirtyFiles = true;
    if (e.state === 'done' || e.state === 'failed') refreshOpen();
    return;
  }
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
  const listId = 'lp-list-' + (nextDlgUid());
  const input = h('input', { type: 'text', class: 'in', placeholder: 'Link an item: search by name, or paste an id or Booth link',
    'aria-label': 'Link an item', autocomplete: 'off', spellcheck: 'false', role: 'combobox', 'aria-expanded': 'false', 'aria-autocomplete': 'list', 'aria-controls': listId });
  const list = h('div', { id: listId, class: 'picker-list', role: 'listbox', hidden: true });
  let results = [], active = -1, ctl = null, done = false, picking = false;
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
    if (!m || picking || linked.has(m.id)) return;
    picking = true;
    try {
      const r = await post(`/api/items/${ipath(d.id)}/relations`, { action: 'add', target: m.id });
      if (S.openId === d.id) setDetail(r, true, { forceDetails: true });
      else patchCard(r);
      bumpRelCount(m.id, 1, r); toast('success', `Linked "${itemName(m)}".`);
    } catch { /* toasted */ }
    finally { picking = false; }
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
    if (!input.isConnected || input.value.trim() !== v) return;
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
    ctl?.abort();
    done = false;
    results = []; active = -1;
    if (!input.value.trim()) { open(false); return; }
    draw();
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
export function renderDetails() {
  const d = S.detail;
  const pane = M.pDetails;
  if (!d) return;

  // Linked items (relations), with the picker to add more.
  const unlinkItem = (m) => ['-', { label: 'Unlink from this item', icon: 'unlink', danger: true, run: async () => {
    if (!await confirmDialog('Unlink item?', `Remove the link between "${itemName(d)}" and "${itemName(m)}"?`, 'Unlink', true)) return;
    try {
      const r = await post(`/api/items/${ipath(d.id)}/relations`, { action: 'remove', target: m.id });
      if (S.openId === d.id) setDetail(r, true, { forceDetails: true });
      else patchCard(r);
      bumpRelCount(m.id, -1, r); toast('success', 'Unlinked.');
    } catch { /* toasted */ }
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
  let savedNote = d.note || '';
  let noteSavedTimer = 0;
  const note = h('textarea', { class: 'note', rows: 3, maxlength: 20000, placeholder: 'Private notes about this item...', 'aria-label': 'Note', value: savedNote });
  const saveNote = async () => {
    const val = note.value;
    if (val === savedNote) return;
    const prev = savedNote;
    savedNote = val;
    if (S.detail && S.detail.id === d.id) touchDetail();
    const p = (async () => {
      try {
        const r = await post('/api/items/' + ipath(d.id), { note: val });
        savedNote = r?.note ?? val;
        if (S.detail && S.detail.id === d.id) { touchDetail(); S.detail.note = savedNote; }
        if (noteSaved.isConnected) {
          noteSaved.textContent = 'Saved';
          clearTimeout(noteSavedTimer);
          noteSavedTimer = setTimeout(() => { noteSaved.textContent = ''; }, 1500);
        }
      } catch {
        savedNote = S.detail?.id === d.id ? (S.detail.note || prev) : prev;
      } finally {
        if (M.savingNote === p) M.savingNote = null;
      }
    })();
    M.savingNote = p;
    await p;
  };
  M.flushNote = saveNote;
  M.hasUnsavedNote = () => note.isConnected && note.value !== savedNote;
  note.addEventListener('blur', saveNote);
  const aliases = chipEditor({
    values: d.aliases || [], placeholder: 'Add an alias, press Enter', ariaLabel: 'Add an alias', onChange: async (list) => {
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
export const BOOTH_ITEM_RE = /^https?:\/\/(?:[\w-]+\.)?booth\.pm\/(?:[a-z]{2}(?:-[a-z]+)?\/)?items\/(\d+)/i;
function linkify(text) {
  const frag = document.createDocumentFragment();
  let last = 0;
  let unknownBooth = false;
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
      if (bm) unknownBooth = true;
      frag.append(h('a', { href: safeUrl(url), target: '_blank', rel: 'noopener noreferrer', text: url }));
    } else frag.append(url);
    last = m.index + url.length;
  }
  if (last < text.length) frag.append(text.slice(last));
  frag._unknownBooth = unknownBooth;
  return frag;
}
export function renderDesc() {
  const d = S.detail;
  if (!d) return;
  const hasEn = !!d.description_en;
  const useEn = hasEn && (prefs.descEn || (!d.description && hasEn));
  const text = (useEn ? d.description_en : d.description) || '';
  const body = h('div', { class: 'desc' });
  let unknownBooth = false;
  if (text) {
    const frag = linkify(text);
    unknownBooth = !!frag._unknownBooth;
    body.append(frag);
  } else body.append(h('span', { class: 'muted', text: d._stub ? 'Loading...' : 'No description.' }));
  fill(M.pDesc, 
    hasEn && d.description ? h('div', { class: 'toolbar' }, h('button', { class: 'btn sm', type: 'button', onclick: () => { prefs.descEn = !useEn; savePrefs(); renderDesc(); } },
      useEn ? 'Show original' : 'Show translation'), h('span', { class: 'muted small', text: useEn ? 'Showing the translated description' : 'Showing the original description' })) : null,
    body);
  if (unknownBooth && !S.idsFull) {
    const openId = d.id;
    collectAllIds().then(() => { if (S.openId === openId && S.detail?.id === openId && !M.pDesc.hidden) renderDesc(); });
  }
}
