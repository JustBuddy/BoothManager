// Add-by-link dialog and custom item create/edit wizard.
import { add, fill, h, icon, fmtBytes, plural, imgSrc, ipath, bar, setBar, chipEditor } from './dom.js';
import { toast, openDialog } from './overlays.js';
import { S, el, itemName, api, post } from './state.js';
import { openItem, setDetail } from './item-modal.js';
import { field, switchEl } from './settings.js';

/* ---------- add an item by link ---------- */
export const BOOTH_ADD_RE = /^(?:https?:\/\/)?(?:[\w-]+\.)?booth\.pm\/(?:[a-z]{2}(?:-[a-z]+)?\/)?items\/(\d+)/i;
const EXTERNAL_STORE_RE = {
  Gumroad: /^(?:https?:\/\/)?(?:(?:[\w-]+\.)?gumroad\.com\/l\/[^/?#\s]+|(?:www\.)?gum\.co\/[^/?#\s]+)/i,
  Jinxxy: /^(?:https?:\/\/)?(?:[\w-]+\.)?jinxxy\.com\/(?!market(?:place)?\/|explore\/|search\/|login\/|logout\/|signup\/|register\/|settings\/|account\/|cart\/|checkout\/|library\/|inventory\/|messages\/|notifications\/|about\/|help\/|support\/|terms\/|privacy\/|legal\/|api\/|blog\/|docs\/|creators\/|categories\/|tags\/|wishlist(?:s)?\/|orders\/|dashboard\/|sell\/|pricing\/)[^/?#\s]+\/[^/?#\s]+/i,
  Payhip: /^(?:https?:\/\/)?(?:[\w-]+\.)?payhip\.com\/(?:[^/?#\s]+\/)?b\/[^/?#\s]+/i,
};
export function detectExternalStore(raw) {
  const v = String(raw || '').trim();
  for (const [name, re] of Object.entries(EXTERNAL_STORE_RE)) if (re.test(v)) return name;
  return null;
}
export function customStoreLabel(url) {
  try {
    const host = new URL(url).hostname.toLowerCase();
    if (host === 'gumroad.com' || host.endsWith('.gumroad.com') || host === 'gum.co' || host === 'www.gum.co') return 'Gumroad';
    if (host === 'jinxxy.com' || host.endsWith('.jinxxy.com')) return 'Jinxxy';
    if (host === 'payhip.com' || host.endsWith('.payhip.com')) return 'Payhip';
  } catch { /* ignore */ }
  return 'Website';
}

export function openAddItem() {
  let busy = false;
  const finish = () => { if (!busy) hide(); };
  const input = h('input', { type: 'text', class: 'in', placeholder: 'Booth, Gumroad, Jinxxy, or Payhip link', 'aria-label': 'Item link', autocomplete: 'off', spellcheck: 'false' });
  const msg = h('div', { class: 'form-msg', 'aria-live': 'polite' });
  const go = h('button', { class: 'btn primary', type: 'button', onclick: () => submit() }, icon('plus'), h('span', { text: 'Add' }));
  const cancel = h('button', { class: 'btn', type: 'button', onclick: () => finish(), text: 'Cancel' });
  const closeBtn = h('button', { class: 'icon-btn', type: 'button', 'aria-label': 'Close', onclick: () => finish() }, icon('x'));
  const say = (text, err) => { msg.className = 'form-msg' + (err ? ' err' : ''); msg.textContent = text; };
  const setBusy = (v) => { busy = go.disabled = input.disabled = cancel.disabled = closeBtn.disabled = v; };
  async function submit() {
    const v = input.value.trim();
    if (!v) { input.focus(); return; }
    const isBooth = /^\d+$/.test(v) || BOOTH_ADD_RE.test(v);
    const extStore = isBooth ? null : detectExternalStore(v);
    if (!isBooth && !extStore) { say('Paste a Booth, Gumroad, Jinxxy, or Payhip item link.', true); input.focus(); return; }
    setBusy(true);
    say(isBooth ? 'Fetching the item from Booth...'
      : extStore === 'Payhip' ? 'Fetching from Payhip (a verification window may open)...' : `Fetching details from ${extStore}...`);
    try {
      const r = await post(isBooth ? '/api/items/add' : '/api/custom/fetch', { url: v }, { quiet: true });
      busy = false; hide({ restoreFocus: false });
      if (!isBooth && !r.existing) { openCustomWizard(null, r, { restoreFocus: el.addBtn }); return; }
      if (r.existing) toast('info', 'That item is already in your library.');
      else toast('success', `Added "${itemName(r)}"` + (r.queued ? `, downloading ${plural(r.queued, 'file', 'files')}.` : '.'));
      openItem(r.id);
    } catch (e) {
      setBusy(false);
      say(e.message, true); input.focus();
    }
  }
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') submit(); });
  const custom = () => { if (busy) return; hide({ restoreFocus: false }); openCustomWizard(null, null, { restoreFocus: el.addBtn }); };
  const dlg = h('div', { class: 'dialog confirm add-dlg', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Add an item', tabindex: '-1' },
    h('div', { class: 'dlg-head' }, h('h3', { text: 'Add an item' }), closeBtn),
    h('div', { class: 'seg add-mode', role: 'group', 'aria-label': 'Add mode' },
      h('button', { type: 'button', class: 'seg-b on', 'aria-pressed': 'true' }, icon('link'), h('span', { text: 'From link' })),
      h('button', { type: 'button', class: 'seg-b', 'aria-pressed': 'false', onclick: custom }, icon('edit'), h('span', { text: 'Custom item' }))),
    h('p', { text: 'Paste a link from Booth, Gumroad, Jinxxy, or Payhip. Booth items are added to your library (and downloaded automatically if auto-download is enabled); items from other stores open in the custom item wizard so you can attach your files.' }),
    input, msg,
    h('p', { class: 'muted small', text: 'Have something from elsewhere? Choose Custom item to enter your own name, images and files.' }),
    h('div', { class: 'row end' }, cancel, go));
  const hide = openDialog(dlg, finish);
  setTimeout(() => input.focus(), 30);
}

/* ---------- custom items: create / edit wizard ---------- */
const IMG_EXT = /\.(jpe?g|png|webp|gif)$/i;
const cancelError = () => Object.assign(new Error('Cancelled.'), { cancelled: true });
// Sends one file to a custom item with upload progress (fetch has none). Resolves with the server's answer.
export function uploadToItem(id, kind, file, index, onProgress) {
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
    xhr.onabort = () => reject(cancelError());
    xhr.send(file);
  });
  p.abort = () => xhr.abort();
  return p;
}
// Drop zone + hidden file input. onFiles gets an array of File.
export function dropZone({ accept, label, hint, onFiles }) {
  const input = h('input', { type: 'file', multiple: true, accept: accept || '', hidden: true });
  input.addEventListener('change', () => { onFiles([...input.files]); input.value = ''; });
  const zone = h('div', { class: 'drop', tabindex: '0', role: 'button', 'aria-label': label },
    icon('plus'), h('b', { text: label }), h('span', { class: 'muted small', text: hint }), input);
  zone.addEventListener('click', () => input.click());
  zone.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); } });
  zone.addEventListener('dragover', (e) => { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; zone.classList.add('over'); });
  zone.addEventListener('dragleave', (e) => { if (!zone.contains(e.relatedTarget)) zone.classList.remove('over'); });
  zone.addEventListener('drop', (e) => { e.preventDefault(); zone.classList.remove('over'); onFiles([...(e.dataTransfer?.files || [])]); });
  return zone;
}
const mediaName = (url) => { try { return decodeURIComponent(String(url).split('?')[0].split('/').pop()); } catch { return ''; } };

// Create (no argument), create pre-filled from a store fetch, or edit (an item detail or id) a custom item.
export async function openCustomWizard(edit = null, prefetched = null, { restoreFocus } = {}) {
  const hadEdit = !!edit;
  if (edit && typeof edit !== 'object') edit = await api('/api/items/' + ipath(edit)).catch(() => null);
  if (hadEdit && !edit) return;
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

  let busy = false;
  let current = null; // running upload (abortable)
  let cancelled = false;
  let hide = null;
  function close(force) {
    if (busy && !force) return;
    hide();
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
    fill(next, step < steps.length - 1 ? h('span', { text: 'Next' })
      : createdId ? [icon('retry'), h('span', { text: 'Continue' })]
        : [icon(isEdit ? 'check' : 'plus'), h('span', { text: isEdit ? 'Save changes' : 'Create item' })]);
    if (step === 0) setTimeout(() => { if (nameIn.isConnected) nameIn.focus(); }, 30);
  }

  const syncBusyBtns = (v) => {
    back.disabled = next.disabled = closeBtn.disabled = v;
    for (const b of stepper.querySelectorAll('button')) b.disabled = v;
  };

  async function submit() {
    if (!validDetails()) return;
    busy = true; cancelled = false;
    syncBusyBtns(true); cancel.textContent = 'Stop';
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
      const checkStop = () => { if (cancelled) throw cancelError(); };
      const copyFile = async (entry, kind, index) => {
        const base = sent;
        const file = entry.file;
        status(`Copying ${file.name} (${fmtBytes(file.size)})...`);
        current = uploadToItem(id, kind, file, index, (n) => { sent = base + n; setBar(progBar, sent, total); });
        const up = await current;
        // Arrived: from now on it counts as an existing file (a retry won't send it again).
        delete entry.file;
        entry.name = up?.name || entry.name;
        sent = base + file.size;
      };
      for (const [kind, names] of [['image', removed.images], ['file', removed.files]]) {
        while (names.length) {
          checkStop();
          await post(`/api/custom/${ipath(id)}/remove-file`, { kind, name: names[0] }, { quiet: true });
          names.shift();
        }
      }
      let remoteDone = 0;
      for (const entry of pendingImgs) {
        checkStop();
        const index = ++idx;
        if (entry.file) { await copyFile(entry, 'image', index); continue; }
        remoteDone++;
        status(`Downloading image ${remoteDone} of ${remoteTotal}...`, remoteDone - 1, remoteTotal);
        const ac = new AbortController();
        current = { abort: () => ac.abort() };
        try {
          const dl = await post(`/api/custom/${ipath(id)}/fetch-image`, { url: entry.remoteUrl, index }, { quiet: true, signal: ac.signal });
          delete entry.remoteUrl;
          entry.name = dl?.name || entry.name;
        } catch (err) {
          if (cancelled || err?.name === 'AbortError') throw cancelError();
          skippedImgs++;
        } finally {
          current = null;
        }
        setBar(progBar, remoteDone, remoteTotal);
      }
      for (const entry of newFiles) { checkStop(); await copyFile(entry, 'file', null); }
      current = null;
      status('Finishing...');
      await post(`/api/items/${ipath(id)}/scan`, {}, { quiet: true });
      busy = false; close(true);
      if (skippedImgs) toast('warn', `Created "${payload.name}", but ${plural(skippedImgs, 'image', 'images')} could not be downloaded.`);
      else toast('success', isEdit ? 'Changes saved.' : `Created "${payload.name}".`);
      if (S.openId === id) { const d = await api('/api/items/' + ipath(id)).catch(() => null); if (d) setDetail(d); }
      else openItem(id);
    } catch (e) {
      current = null; busy = false;
      syncBusyBtns(false); cancel.textContent = 'Cancel';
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
  hide = openDialog(wizDlg, () => close(), { restoreFocus });
  go(0, true);
}
