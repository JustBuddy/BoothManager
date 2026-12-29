// Settings dialog, translation status, update checker, markdown renderer, and label management.
import { add, fill, h, icon, debounce, fmtBytes, fmtDate, fmtTime, plural, safeUrl, extLink, quoteVal, bar, setBar, shopIcon, chipEditor } from './dom.js';
import { toast, pushLayer, removeLayer, makeOverlay, showOv, hideOv, backdropClose, confirmDialog, closePop, closeFloat, openFloat } from './overlays.js';
import { DEFAULT_PREFS, prefs, savePrefs, S, api, post } from './state.js';
import { L, setLabels, tint, labelColor, showLabel } from './labels.js';
import { applyUiPrefs, applySize, setEnglish, refreshNames, renderUpdate, searchFor, startSync } from './grid.js';
import { M, renderDesc } from './item-modal.js';
import { DP, renderDownloads } from './downloads.js';
import { loadStatus, stopEvents } from './main.js';

/* ============================================================ settings */
export const ST = { cur: 'account' };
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
export async function openSettings(section = 'account') {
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
  const show = () => {
    showSection(section);
    if (!wasOpen) { showOv(ST.ov); setTimeout(focusSet, 30); }
  };
  if (hadSettings) show();
  try { S.settings = await api('/api/settings'); } catch { /* toasted */ }
  if (!ST.open) return;
  if (!hadSettings) show();
  else if (ST.cur === section && JSON.stringify(S.settings) !== prevJson && !ST.pane.contains(document.activeElement)) showSection(section);
}
export function closeSettings() {
  adultRevealed = false;
  if (!ST.open) return;
  ST.open = false; removeLayer(ST.layer); hideOv(ST.ov);
}
export function showSection(k, { keepScroll = false } = {}) {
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
export function flashSaved() {
  ST.saved.textContent = 'Saved';
  clearTimeout(savedTimer);
  savedTimer = setTimeout(() => { ST.saved.textContent = ''; }, 1600);
}
export async function saveSetting(patch) {
  try { S.settings = await post('/api/settings', patch); flashSaved(); return true; }
  catch { try { S.settings = await api('/api/settings', { quiet: true }); } catch { /* ignore */ } if (ST.open) showSection(ST.cur); return false; }
}
export const saveTranslate = (changes) => {
  const t = S.settings?.translate || {};
  return saveSetting({ translate: { enabled: !!t.enabled, provider: t.provider || 'google', target_lang: t.target_lang || 'EN', local_quality: t.local_quality, local_gpu: t.local_gpu !== false, ...changes } });
};
export function field(label, desc, control) {
  // `desc` is text, or a node the caller keeps updating (e.g. a live estimate).
  const d = !desc ? null : desc instanceof Node ? h('div', { class: 'muted small' }, desc) : h('div', { class: 'muted small', text: desc });
  return h('div', { class: 'field' }, h('div', { class: 'f-l' }, h('div', { class: 'f-t', text: label }), d), h('div', { class: 'f-c' }, control));
}
export function switchEl(checked, onChange, label) {
  const b = h('button', { type: 'button', class: 'switch', role: 'switch', 'aria-checked': String(!!checked), 'aria-label': label }, h('span', { class: 'knob' }));
  b.addEventListener('click', () => { checked = !checked; b.setAttribute('aria-checked', String(checked)); onChange(checked); });
  return b;
}
export const secTitle = (t, sub) => [h('h3', { class: sub ? 'set-title' : 'set-title solo', text: t }), sub ? h('p', { class: 'muted set-sub', text: sub }) : null];
// A list of radio options with descriptions: [value, label, description].
export function radioList(name, label, opts, value, onChange) {
  return h('div', { class: 'radios', role: 'radiogroup', 'aria-label': label }, opts.map(([v, l, d]) =>
    h('label', { class: 'radio' }, h('input', { type: 'radio', name, value: v, checked: value === v, onchange: () => onChange(v) }),
      h('span', {}, h('b', { text: l }), h('span', { class: 'muted small', text: d })))));
}

export function loginState() {
  const s = S.settings || {};
  const st = S.status || {};
  return { hasCookie: s.has_cookie ?? st.has_cookie, logged: s.logged_in ?? st.logged_in };
}
// Field, button and message line that log in to Booth with a pasted cookie (settings and setup wizard).
// `busy` keeps the button off; `onOk` runs after Booth accepted the cookie.
export function cookieForm({ placeholder, label, button, checking, rejected, value = '', onInput, busy = () => false, onOk }) {
  const input = h('input', { type: 'password', class: 'in', value, placeholder, autocomplete: 'off', spellcheck: 'false', 'aria-label': label });
  const msg = h('div', { class: 'form-msg', 'aria-live': 'polite' });
  const say = (text, err) => { msg.className = 'form-msg' + (err ? ' err' : ''); msg.textContent = text; };
  const syncBtn = () => { save.disabled = !input.value.trim() || busy(); };
  const submit = async () => {
    const v = input.value.trim();
    if (!v) { say('Paste your session cookie first.', true); return; }
    save.disabled = true; say(checking);
    try {
      const r = await post('/api/login', { cookie: v }, { quiet: true });
      if (r?.ok && r.logged_in) {
        input.value = '';
        onInput?.('');
        try { S.settings = await api('/api/settings', { quiet: true }); } catch { /* ignore */ }
        await onOk();
        return;
      }
      say(r?.error || rejected, true);
    } catch (e) { say(e.message || 'Request failed.', true); }
    finally { syncBtn(); }
  };
  const save = h('button', { type: 'button', class: 'btn primary', text: button, onclick: submit });
  input.addEventListener('input', () => { onInput?.(input.value); syncBtn(); });
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); submit(); } });
  syncBtn();
  return { input, save, msg };
}

function secAccount() {
  const s = S.settings || {};
  const { hasCookie, logged } = loginState();
  let cls = 'bad', label = 'Not connected';
  if (hasCookie && logged === true) { cls = 'ok'; label = 'Connected to Booth'; }
  else if (hasCookie && logged === false) { cls = 'bad'; label = 'Session invalid or expired'; }
  else if (hasCookie) { cls = 'neutral'; label = 'Cookie saved, not verified yet'; }
  const { input, save, msg } = cookieForm({
    placeholder: 'Paste the _plaza_session_nktz7u value', label: 'Session cookie', button: 'Validate & save', checking: 'Validating with Booth...',
    rejected: 'Booth did not accept this cookie. Make sure you are logged in and copied the full value.',
    onOk: async () => { await loadStatus(); if (ST.open && ST.cur === 'account') showSection('account'); },
  });
  return h('div', {},
    secTitle('Account', 'BoothManager reads your library using your own Booth login session.'),
    h('div', { class: 'status-line' }, h('span', { class: 'dotp ' + cls }), h('b', { text: label }),
      hasCookie && s.cookie_hint ? h('span', { class: 'muted small mono', text: 'cookie ' + s.cookie_hint }) : null,
      hasCookie ? h('button', { type: 'button', class: 'btn sm ghost danger-t', onclick: async (e) => {
        const b = e.currentTarget;
        if (!await confirmDialog('Log out?', 'The stored session cookie will be removed from this PC. Your downloaded files stay.', 'Log out', true)) return;
        b.disabled = true;
        try { await post('/api/logout'); S.settings = await api('/api/settings', { quiet: true }); loadStatus(); if (ST.open && ST.cur === 'account') showSection('account'); } catch { if (b.isConnected) b.disabled = false; }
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
  const radios = radioList('auto_dl', 'Automatic downloads', opts, s.auto_download, (v) => saveSetting({ auto_download: v }));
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
  const radios = radioList('imp_mode', 'Import mode', modes, 'move', (v) => { st.mode = v; renderInspect(); });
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

export const KEYED = {
  deepl: { name: 'DeepL', field: 'deepl_key', set: 'deepl_key_set', hint: 'Free keys end in :fx and use the free API automatically.' },
  langbly: { name: 'Langbly', field: 'langbly_key', set: 'langbly_key_set', hint: 'Get a key at langbly.com (500,000 characters a month free).' },
};
// Live translation status card (Settings -> Translation). TR.info holds GET /api/translate.
export const TR = { el: null, info: null };
export async function loadTrInfo() {
  try { TR.info = await api('/api/translate', { quiet: true }); } catch { /* keep the last one */ }
  renderTrStatus();
  renderLocalBox();
}
export function renderTrStatus() {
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
export const gb = (n) => (n / 1e9).toFixed(1) + ' GB';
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
  const q = h('select', { class: 'sel', 'aria-label': 'Translation quality', onchange: async () => {
    await saveTranslate({ local_quality: q.value });
    renderLocalBox();
    TR.localBox?.querySelector('select[aria-label="Translation quality"]')?.focus({ preventScroll: true });
  } },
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
    if (ST.open && ST.cur === 'translation') { showSection('translation', { keepScroll: true }); ST.pane.querySelector('select[aria-label="Translation provider"]')?.focus({ preventScroll: true }); }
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
      if (await saveSetting({ [k.field]: key.value.trim() }) && ST.open && ST.cur === 'translation') showSection('translation', { keepScroll: true });
      else if (keyBtn.isConnected) keyBtn.disabled = !key.value.trim();
    } });
    key.addEventListener('input', () => { keyBtn.disabled = !key.value.trim(); });
    key.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !keyBtn.disabled) keyBtn.click(); });
    const keyClear = isSet ? h('button', { type: 'button', class: 'btn ghost danger-t', text: 'Remove key', onclick: async () => {
      if (!await confirmDialog(`Remove ${k.name} API key?`, `Your stored ${k.name} key will be deleted. Because it is write-only, you will need to paste it again if you want to keep using ${k.name}.`, 'Remove key', true)) return;
      keyClear.disabled = true;
      if (await saveSetting({ [k.field]: '' }) && ST.open && ST.cur === 'translation') showSection('translation', { keepScroll: true });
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
    field('Enable translation', 'Translations run in the background after each sync and import, and when items are added.', switchEl(t.enabled, async (v) => {
      await saveTranslate({ enabled: v });
      if (ST.open && ST.cur === 'translation') renderTrStatus();
    }, 'Enable translation')),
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
      for (const k of ['size', 'gridGap', 'cardTint', 'cardGlow', 'animGifs', 'cardLabels', 'cardStats', 'cardRels', 'reduceMotion']) prefs[k] = DEFAULT_PREFS[k];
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
  const editor = chipEditor({ values: s.adult_keywords || [], placeholder: 'Add keyword, press Enter', ariaLabel: 'Add adult keyword', onChange: (list) => saveSetting({ adult_keywords: list }) });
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
    if (!st || !box.isConnected) return;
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
        rank('Top tags', st.top_tags, (n) => { closeSettings(); searchFor('tag:' + quoteVal(n)); })));
  }).catch(() => { if (box.isConnected) fill(box, h('p', { class: 'muted', text: 'Could not load statistics.' })); });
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
export function mdInline(text) {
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
export function mdBlocks(md) {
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

export const UPD = { el: null };
export function renderUpdateCard() {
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
    checkBtn.disabled = true;
    try {
      const r = await post('/api/update/check');
      if (S.status && r) S.status.update = r;
      if (r?.available && r.tag) {
        try { localStorage.removeItem('bm.updateDismissed'); } catch { /* ignore */ }
      }
      renderUpdate();
    } catch { /* toasted */ }
    finally { if (checkBtn.isConnected) checkBtn.disabled = !!S.status?.update?.checking; }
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
      stopEvents();
      document.body.replaceChildren(h('p', { class: 'muted quit-msg', text: 'BoothManager has quit. You can close this tab.' }));
    } }, h('span', { text: 'Quit BoothManager' }))));
}
export const LS = { el: null, dirty: false };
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
export function renderLabelSettings() {
  if (!LS.el) return;
  // Don't pull a name field away from someone typing in it; it re-renders after they leave it.
  const a = document.activeElement;
  if (LS.el.isConnected && LS.el.contains(a) && a.tagName === 'INPUT') { LS.dirty = true; return; }
  LS.dirty = false;
  if (!L.list.length) { fill(LS.el, h('p', { class: 'muted lset-empty', text: 'No labels yet. Add your first one above.' })); return; }
  fill(LS.el, L.list.map((l, i) => labelSettingsRow(l, i)));
}
function labelSettingsRow(l, i) {
  const name = h('input', { type: 'text', class: 'in lset-name', value: l.name, maxlength: 40, spellcheck: 'false', autocomplete: 'off', 'aria-label': `Label name (${l.name})` });
  name.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); name.blur(); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); name.value = l.name; name.blur(); }
  });
  name.addEventListener('blur', async () => {
    const v = name.value.trim().replace(/\s+/g, ' ');
    if (!v || v === l.name) {
      name.value = l.name;
      if (LS.dirty) queueMicrotask(() => { if (LS.dirty) renderLabelSettings(); });
      return;
    }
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
export function openColorPicker(anchor, l) {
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
