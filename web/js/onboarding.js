// Full-page first-run setup wizard.
import { fill, h, icon, plural, extLink } from './dom.js';
import { toast, confirmDialog, closeAllTransient } from './overlays.js';
import { prefs, savePrefs, S, el, api, post } from './state.js';
import { applyUiPrefs, startSync, renderBanner, renderUpdate, renderEmpty, loadItems } from './grid.js';
import { hideItem } from './item-modal.js';
import { closeDownloads } from './downloads.js';
import { closeSettings, field, switchEl, loginState, cookieForm, KEYED, gb } from './settings.js';
import { loadStatus } from './main.js';

/* ============================================================ first-run onboarding */
const OB_FALLBACK_TIERS = [
  { id: 'fast', label: 'Fast', note: 'Hy-MT3 1.8B, compressed. Good names and readable descriptions.', size: 1348432160, downloaded: false },
  { id: 'balanced', label: 'Balanced', note: 'Hy-MT3 1.8B at full precision. A little more accurate than Fast, a little slower.', size: 1908528448, downloaded: false },
  { id: 'best', label: 'Best', note: 'Hy-MT3 7B. Most natural translations, about three times slower. Best with a graphics card.', size: 5145531232, downloaded: false },
];
const OB_LANGS = [['EN', 'English'], ['DE', 'Deutsch'], ['FR', 'Français'], ['ES', 'Español'], ['KO', '한국어'], ['ZH', '中文']];
const OB_STEP_LABELS = ['Account', 'Translation', 'Downloads & Sync', 'Finish'];
export const OB = {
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
  const { hasCookie, logged } = loginState();
  return !!(hasCookie && logged === true);
}

export async function openOnboarding({ auto = false } = {}) {
  closeAllTransient(); closeSettings(); closeDownloads(); hideItem();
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
  const ae = document.activeElement;
  const editing = el.onboarding.contains(ae) && /^(INPUT|TEXTAREA|SELECT)$/.test(ae.tagName);
  if (changed && !editing) renderOnboarding();
}

export function closeOnboarding() {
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
  const connected = obConnected();
  const { input, save, msg } = cookieForm({
    placeholder: 'Paste your _plaza_session_nktz7u cookie value', label: 'BOOTH session cookie', button: 'Connect', checking: 'Checking with BOOTH...',
    rejected: 'BOOTH rejected this cookie. Make sure you are signed in and copied the full value.',
    value: OB.cookieDraft, onInput: (v) => { OB.cookieDraft = v; }, busy: () => OB.busy,
    onOk: async () => { await loadStatus(); if (OB.open) renderOnboarding(); },
  });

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

// Radio cards for one draft setting. `opts`: [value, card content, extra class].
function obCards(cls, label, key, opts, onPick) {
  const d = OB.draft;
  const sync = () => {
    for (const [v, b] of btns) {
      b.classList.toggle('on', d[key] === v);
      b.setAttribute('aria-checked', String(d[key] === v));
    }
  };
  const btns = new Map(opts.map(([v, content, extra]) => [v, h('button', {
    type: 'button', role: 'radio', class: 'ob-prov' + (extra ? ' ' + extra : ''),
    onclick: () => {
      if (d[key] === v) return;
      d[key] = v; OB.dirty = true;
      sync(); onPick?.();
    },
  }, content)]));
  sync();
  return h('div', { class: cls, role: 'radiogroup', 'aria-label': label }, [...btns.values()]);
}
const obDot = () => h('span', { class: 'ob-prov-dot', 'aria-hidden': 'true' });
const obCardBody = (name, desc, badge = null) => [
  h('span', { class: 'ob-prov-top' }, h('b', { text: name }), badge, obDot()),
  h('span', { class: 'ob-prov-desc', text: desc }),
];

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

  const cards = obCards('ob-provs', 'Translation provider', 'translate_mode', providers.map((p) => (p.wide
    ? [p.id, [h('b', { text: p.name }), h('span', { class: 'ob-prov-desc', text: p.desc }), obDot()], 'wide']
    : [p.id, obCardBody(p.name, p.desc, p.badge && h('span', { class: 'ob-badge' + (p.acc ? ' acc' : ''), text: p.badge }))])), buildSubpanel);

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
  const dlCards = obCards('ob-dl-grid', 'Automatic downloads', 'auto_download', dlOpts.map(([v, l, desc]) => [v, obCardBody(l, desc)]));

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

export function renderOnboarding(animate = false) {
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

  const footBtn = (text, onclick, primary = true) => h('button', { type: 'button', class: primary ? 'btn primary' : 'btn', disabled: OB.busy, onclick, text });
  let footRight;
  if (OB.step < OB_STEP_LABELS.length - 1) {
    const skipStep1 = OB.step === 0 && !connected;
    footRight = footBtn(skipStep1 ? 'Skip for now' : 'Continue', () => obGo(OB.step + 1), !skipStep1);
  } else if (impReady) {
    footRight = footBtn(OB.busy ? 'Starting...' : 'Finish & start import', () => finishOnboarding('import'));
  } else if (connected) {
    footRight = [footBtn('Open without syncing', () => finishOnboarding('open'), false),
      footBtn(OB.busy ? 'Saving...' : 'Finish & sync library', () => finishOnboarding('sync'))];
  } else {
    footRight = footBtn(OB.busy ? 'Saving...' : 'Finish & open library', () => finishOnboarding('open'));
  }

  const foot = h('div', { class: 'ob-foot' },
    OB.err ? h('div', { class: 'ob-foot-err', role: 'alert', text: OB.err }) : null,
    OB.step > 0 ? h('button', { type: 'button', class: 'btn', disabled: OB.busy, onclick: () => obGo(OB.step - 1), text: 'Back' }) : h('span', { class: 'muted small', text: `Step ${OB.step + 1} of ${OB_STEP_LABELS.length}` }),
    h('div', { class: 'ob-foot-r' }, footRight));

  fill(el.onboarding, h('div', { class: 'ob-shell' }, top, steps, h('div', { class: 'ob-card' }, body, foot)));
  if (animate) {
    const heading = el.onboarding.querySelector('.ob-head h1');
    if (heading) { heading.tabIndex = -1; heading.focus({ preventScroll: true }); }
  }
}
