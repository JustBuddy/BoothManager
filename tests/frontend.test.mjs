// Zero-dependency Node test suite for BoothManager's vanilla ES module frontend.
// Run with: node --test tests/frontend.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const WEB_JS_FILES = [
  'web/app.js',
  'web/mock.js',
  ...fs.readdirSync(path.join(ROOT, 'web/js')).filter((f) => f.endsWith('.js')).sort().map((f) => `web/js/${f}`),
];

// ---------- 1. Static syntax + ES module graph checks ----------

test('all web JS files pass node --check', () => {
  for (const rel of WEB_JS_FILES) {
    execFileSync(process.execPath, ['--check', path.join(ROOT, rel)], { stdio: 'pipe' });
  }
});

test('all static ES module imports resolve to exported bindings', () => {
  const exportsByFile = new Map();
  for (const rel of WEB_JS_FILES) {
    const abs = path.resolve(ROOT, rel);
    const src = fs.readFileSync(abs, 'utf8');
    const exps = new Set();
    for (const m of src.matchAll(/^export\s+(?:async\s+)?(?:function|const|let|var|class)\s+([A-Za-z_$][\w$]*)/gm)) {
      exps.add(m[1]);
    }
    for (const m of src.matchAll(/^export\s*\{([^}]+)\}/gm)) {
      for (const part of m[1].split(',')) {
        const name = part.trim().split(/\s+as\s+/).pop().trim();
        if (name) exps.add(name);
      }
    }
    exportsByFile.set(abs, exps);
  }

  for (const rel of WEB_JS_FILES) {
    const abs = path.resolve(ROOT, rel);
    const src = fs.readFileSync(abs, 'utf8');
    for (const m of src.matchAll(/^import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"];?/gm)) {
      const target = path.resolve(path.dirname(abs), m[2]);
      const targetExps = exportsByFile.get(target);
      assert.ok(targetExps, `${rel} imports unknown module ${m[2]}`);
      for (const part of m[1].split(',')) {
        const imported = part.trim().split(/\s+as\s+/)[0].trim();
        if (!imported) continue;
        assert.ok(targetExps.has(imported), `${rel} imports '${imported}' which is not exported by ${m[2]}`);
      }
    }
  }
});

test('no web/js module references another module top-level symbol without importing it', () => {
  const jsFiles = WEB_JS_FILES.filter((f) => f.startsWith('web/js/'));
  const strip = (s) => s
    .replace(/\/\*[\s\S]*?\*\//g, ' ')
    .replace(/(^|[^:\\])\/\/.*$/gm, '$1 ')
    .replace(/'(?:\\.|[^'\\])*'/g, "''")
    .replace(/"(?:\\.|[^"\\])*"/g, '""');

  // Collect ALL top-level identifiers across web/js/*.js (exported or internal)
  const topDecls = new Map(); // name -> Set<rel>
  const fileDecls = new Map();
  const fileImports = new Map();
  for (const rel of jsFiles) {
    const src = fs.readFileSync(path.join(ROOT, rel), 'utf8');
    const localDecls = new Set();
    const imps = new Set();
    for (const m of src.matchAll(/^import\s*\{([^}]+)\}\s*from\s*['"][^'"]+['"];?/gm)) {
      for (const part of m[1].split(',')) {
        const local = part.trim().split(/\s+as\s+/).pop().trim();
        if (local) imps.add(local);
      }
    }
    for (const m of src.matchAll(/^(?:export\s+)?(?:async\s+)?(?:function|const|let|var|class)\s+([A-Za-z_$][\w$]*)/gm)) {
      const name = m[1];
      localDecls.add(name);
      if (!topDecls.has(name)) topDecls.set(name, new Set());
      topDecls.get(name).add(rel);
    }
    // Also record inner declarations (functions, vars, simple destructuring, params)
    for (const m of src.matchAll(/\b(?:function|const|let|var|class)\s+([A-Za-z_$][\w$]*)/g)) localDecls.add(m[1]);
    for (const m of src.matchAll(/\b(?:const|let|var)\s*\{([^}]+)\}/g)) {
      for (const p of m[1].split(',')) {
        const id = p.trim().split(':')[0].split('=')[0].trim();
        if (/^[A-Za-z_$][\w$]*$/.test(id)) localDecls.add(id);
      }
    }
    fileDecls.set(rel, localDecls);
    fileImports.set(rel, imps);
  }

  // Known generic parameter names that may match short top-level names
  const IGNORE_PARAMS = new Set(['el', 'bar', 'icon', 'tint', 'add', 'fill', 'field', 'row', 'key', 'list', 'name', 'run', 'show', 'open', 'close', 'draw', 'save', 'set', 'get', 'act']);

  for (const rel of jsFiles) {
    const src = fs.readFileSync(path.join(ROOT, rel), 'utf8');
    const body = strip(src.replace(/^import[\s\S]*?from\s*['"][^'"]+['"];?\r?\n/gm, ''));
    const known = new Set([...fileDecls.get(rel), ...fileImports.get(rel)]);
    for (const [sym, owners] of topDecls) {
      if (known.has(sym) || IGNORE_PARAMS.has(sym)) continue;
      const esc = sym.replace(/\$/g, '\\$');
      // Detect bare function calls `sym(`, member access `sym.` / `sym?.`, or bracket lookup `sym[`
      const usage = sym.length <= 2
        ? new RegExp(`(?<![.\\w$])${esc}(?:\\?\\.|\\.|\\[|\\s*\\()`)
        : new RegExp(`(?<![.\\w$])${esc}(?:\\?\\.|\\.|\\[|\\s*\\()`);
      if (usage.test(body)) {
        // Make sure it's not a local arrow/function parameter in this file
        const paramRe = new RegExp(`\\((?:[^()]*,\\s*)?${esc}\\s*(?:[,=)]|\\?\\.)|\\b${esc}\\s*=>`);
        if (!paramRe.test(body)) {
          assert.fail(`${rel} uses '${sym}' (defined in ${[...owners].join(', ')}) without importing it`);
        }
      }
    }
  }
});

// ---------- 2. Minimal DOM shim + live boot against web/mock.js ----------

class FakeClassList {
  constructor() { this.set = new Set(); }
  add(...xs) { for (const x of xs) this.set.add(x); }
  remove(...xs) { for (const x of xs) this.set.delete(x); }
  toggle(x, force) {
    if (force === undefined) {
      if (this.set.has(x)) { this.set.delete(x); return false; }
      this.set.add(x); return true;
    }
    if (force) this.set.add(x); else this.set.delete(x);
    return !!force;
  }
  contains(x) { return this.set.has(x); }
}

const byId = new Map();
let activeEl = null;

class FakeEl {
  constructor(tag = 'div') {
    this.nodeType = 1;
    this.tagName = tag.toUpperCase();
    this.children = [];
    this.dataset = {};
    this.attrs = {};
    this.style = { _props: new Map(), setProperty(k, v) { this._props.set(k, v); }, getPropertyValue(k) { return this._props.get(k) || ''; } };
    this.classList = new FakeClassList();
    this.listeners = new Map();
    this.parentNode = null;
    this.hidden = false;
    this.inert = false;
    this.disabled = false;
    this.value = '';
    this.textContent = '';
    this.offsetLeft = 0;
    this.offsetWidth = 100;
    this.offsetHeight = 40;
    this.clientWidth = 1000;
    this.clientHeight = 800;
    this.scrollTop = 0;
    this.scrollLeft = 0;
    this.scrollWidth = 100;
    this.focusCount = 0;
  }
  scrollTo(opts) {
    if (opts && typeof opts === 'object') {
      if (opts.left != null) this.scrollLeft = opts.left;
      if (opts.top != null) this.scrollTop = opts.top;
    }
  }
  get isConnected() {
    let cur = this;
    while (cur) {
      if (cur === docBody || cur === docEl) return true;
      cur = cur.parentNode;
    }
    return false;
  }
  get className() { return [...this.classList.set].join(' '); }
  set className(v) { this.classList.set = new Set(String(v || '').split(/\s+/).filter(Boolean)); }
  get firstChild() { return this.children[0] || null; }
  get firstElementChild() { return this.children[0] || null; }
  get lastChild() { return this.children[this.children.length - 1] || null; }
  get nextElementSibling() {
    if (!this.parentNode) return null;
    const i = this.parentNode.children.indexOf(this);
    return i >= 0 ? this.parentNode.children[i + 1] || null : null;
  }
  append(...kids) {
    for (const k of kids) {
      if (k == null) continue;
      if (typeof k === 'object') {
        if (k.parentNode) k.remove();
        k.parentNode = this;
        this.children.push(k);
      }
    }
  }
  prepend(...kids) {
    for (const k of kids.reverse()) {
      if (k == null) continue;
      if (typeof k === 'object') {
        if (k.parentNode) k.remove();
        k.parentNode = this;
        this.children.unshift(k);
      }
    }
  }
  insertBefore(n, ref) {
    if (n.parentNode) n.remove();
    n.parentNode = this;
    const i = ref ? this.children.indexOf(ref) : -1;
    if (i >= 0) this.children.splice(i, 0, n); else this.children.push(n);
  }
  before(n) {
    if (!this.parentNode) return;
    this.parentNode.insertBefore(n, this);
  }
  replaceChildren(...kids) {
    for (const c of this.children) c.parentNode = null;
    this.children = [];
    this.append(...kids);
  }
  replaceWith(n) {
    if (!this.parentNode) return;
    const p = this.parentNode;
    const i = p.children.indexOf(this);
    if (n.parentNode) n.remove();
    n.parentNode = p;
    if (i >= 0) p.children[i] = n;
    this.parentNode = null;
  }
  remove() {
    if (!this.parentNode) return;
    const i = this.parentNode.children.indexOf(this);
    if (i >= 0) this.parentNode.children.splice(i, 1);
    this.parentNode = null;
  }
  setAttribute(k, v) {
    this.attrs[k] = String(v);
    if (k === 'id') { this.id = String(v); byId.set(String(v), this); }
    if (k === 'class') this.className = v;
  }
  getAttribute(k) { return this.attrs[k] ?? null; }
  removeAttribute(k) { delete this.attrs[k]; }
  addEventListener(t, fn) { (this.listeners.get(t) || this.listeners.set(t, []).get(t)).push(fn); }
  removeEventListener(t, fn) {
    const l = this.listeners.get(t);
    if (l) this.listeners.set(t, l.filter((x) => x !== fn));
  }
  dispatch(type, ev = {}) {
    const event = { type, target: this, currentTarget: this, preventDefault() {}, stopPropagation() {}, ...ev };
    for (const fn of this.listeners.get(type) || []) fn(event);
    if (type === 'click' && typeof this.onclick === 'function') this.onclick(event);
  }
  _matchesSimple(sel) {
    for (const part of sel.trim().split(',')) {
      const s = part.trim();
      if (!s) continue;
      if (s.startsWith('#') && this.attrs.id === s.slice(1)) return true;
      if (s.startsWith('.') && this.classList.contains(s.slice(1))) return true;
      if (s === '[hidden]' && this.hidden) return true;
      if (s === '[inert]' && this.inert) return true;
      if (/^[a-z0-9]+$/i.test(s) && this.tagName === s.toUpperCase()) return true;
      const m = /^([a-z0-9]*)\.([a-z0-9_-]+)$/i.exec(s);
      if (m && (!m[1] || this.tagName === m[1].toUpperCase()) && this.classList.contains(m[2])) return true;
    }
    return false;
  }
  querySelector(sel) {
    for (const c of this.children) {
      if (c._matchesSimple(sel)) return c;
      const hit = c.querySelector(sel);
      if (hit) return hit;
    }
    return null;
  }
  querySelectorAll(sel) {
    const out = [];
    for (const c of this.children) {
      if (c._matchesSimple(sel)) out.push(c);
      out.push(...c.querySelectorAll(sel));
    }
    return out;
  }
  closest(sel) {
    let cur = this;
    while (cur) {
      if (cur._matchesSimple(sel)) return cur;
      cur = cur.parentNode;
    }
    return null;
  }
  contains(n) { return n === this || this.children.some((c) => c.contains(n)); }
  matches(sel) { return this._matchesSimple(sel); }
  focus() { this.focusCount++; activeEl = this; }
  blur() { if (activeEl === this) activeEl = docBody; this.dispatch('blur'); }
  select() {}
  getContext() { return { save() {}, restore() {}, drawImage() {}, fillRect() {}, filter: '' }; }
  getBoundingClientRect() { return { top: 0, bottom: 40, left: 0, right: 100, width: 100, height: 40 }; }
  scrollIntoView() {}
}

const docEl = new FakeEl('html');
const docBody = new FakeEl('body');
docEl.append(docBody);
activeEl = docBody;

for (const id of [
  'top', 'q', 'qClear', 'qHelpBtn', 'qHelp', 'searchIc', 'qRecent', 'conn',
  'syncBtn', 'syncMenuBtn', 'syncMenu', 'syncStrip', 'dlBtn', 'setBtn', 'addBtn',
  'filtSlot', 'filtBtn', 'filtPop', 'bannerWrap', 'banner', 'updateBannerWrap', 'updateBanner',
  'onboarding', 'main', 'filters', 'grid', 'empty', 'qCount', 'qTail',
]) {
  const el = new FakeEl(id === 'q' ? 'input' : id === 'grid' ? 'ul' : 'div');
  el.setAttribute('id', id);
  docBody.append(el);
}
const ssInner = new FakeEl('div');
ssInner.className = 'ss-inner';
byId.get('syncStrip').append(ssInner);

globalThis.window = globalThis;
globalThis.location = new URL('http://127.0.0.1:4170/?mock=1');
globalThis.history = { state: null, pushState(s) { this.state = s; }, replaceState(s) { this.state = s; }, back() {} };
globalThis.localStorage = {
  _m: new Map(),
  getItem(k) { return this._m.get(k) ?? null; },
  setItem(k, v) { this._m.set(k, String(v)); },
  removeItem(k) { this._m.delete(k); },
};
globalThis.innerWidth = 1280;
globalThis.innerHeight = 800;
globalThis.HTMLElement = FakeEl;
globalThis.Node = FakeEl;
globalThis.Image = class extends FakeEl { constructor() { super('img'); } };
globalThis.requestAnimationFrame = (fn) => setTimeout(() => fn(performance.now()), 0);
globalThis.getComputedStyle = () => ({ columnGap: '28px', getPropertyValue: () => '220', gridTemplateColumns: '220px 220px 220px 220px' });
globalThis.ResizeObserver = class { observe() {} disconnect() {} };
globalThis.IntersectionObserver = class { observe() {} unobserve() {} disconnect() {} };
globalThis.MutationObserver = class { observe() {} disconnect() {} };
globalThis.addEventListener = () => {};
globalThis.scrollTo = () => {};
globalThis.URL.createObjectURL = () => 'blob:mock';
globalThis.URL.revokeObjectURL = () => {};
globalThis.document = {
  body: docBody,
  documentElement: docEl,
  get activeElement() { return activeEl; },
  createElement: (t) => new FakeEl(t),
  createElementNS: (_, t) => new FakeEl(t),
  createTextNode: () => new FakeEl('#text'),
  createDocumentFragment: () => new FakeEl('#frag'),
  querySelector: (sel) => {
    if (sel.startsWith('#') && !sel.includes(' ')) return byId.get(sel.slice(1)) || null;
    if (sel === '#syncStrip .ss-inner') return ssInner;
    return docBody.querySelector(sel);
  },
  querySelectorAll: (sel) => docBody.querySelectorAll(sel),
  addEventListener() {},
};

// Boot the app once under ?mock=1
await import(pathToFileURL(path.join(ROOT, 'web/app.js')).href);
await new Promise((r) => setTimeout(r, 350));

const dom = await import(pathToFileURL(path.join(ROOT, 'web/js/dom.js')).href);
const overlays = await import(pathToFileURL(path.join(ROOT, 'web/js/overlays.js')).href);
const state = await import(pathToFileURL(path.join(ROOT, 'web/js/state.js')).href);
const labels = await import(pathToFileURL(path.join(ROOT, 'web/js/labels.js')).href);
const grid = await import(pathToFileURL(path.join(ROOT, 'web/js/grid.js')).href);
const modal = await import(pathToFileURL(path.join(ROOT, 'web/js/item-modal.js')).href);
const downloads = await import(pathToFileURL(path.join(ROOT, 'web/js/downloads.js')).href);
const settings = await import(pathToFileURL(path.join(ROOT, 'web/js/settings.js')).href);
const wizard = await import(pathToFileURL(path.join(ROOT, 'web/js/wizard.js')).href);
const onboarding = await import(pathToFileURL(path.join(ROOT, 'web/js/onboarding.js')).href);

// ---------- 3. Pure helper & security hygiene tests ----------

test('URL, image, CSS, and accent hygiene reject unsafe or malformed inputs', () => {
  assert.equal(dom.safeUrl('https://booth.pm/en/items/123'), 'https://booth.pm/en/items/123');
  assert.equal(dom.safeUrl('javascript:alert(1)'), null);
  assert.equal(dom.safeUrl('data:text/html,<script>alert(1)</script>'), null);

  assert.equal(dom.imgSrc('//evil.example/a.png'), null);
  assert.equal(dom.imgSrc('javascript:alert(1)'), null);
  assert.ok(dom.imgSrc('data:image/png;base64,AAAA'));
  assert.ok(dom.imgSrc('/thumbs/123.jpg?v=1'));

  assert.equal(dom.validAccent('#abc'), '#abc');
  assert.equal(dom.validAccent('#112233'), '#112233');
  assert.equal(dom.validAccent('#11223344'), '#11223344');
  assert.equal(dom.validAccent('#12345'), null);
  assert.equal(dom.validAccent('#1234567'), null);
  assert.equal(dom.validAccent('red; background:url(x)'), null);

  assert.equal(dom.cssStr('a"b\\c\nd'), 'a\\22 b\\5c c\\a d');
  assert.equal(dom.quoteVal('Atelier Mochi'), '"Atelier Mochi"');
  assert.equal(dom.quoteVal('VRChat'), 'VRChat');
});

test('loadPrefs migrates legacy values and sanitizes corrupt enums', () => {
  localStorage.setItem(state.PREF_KEY, JSON.stringify({
    type: 'bogus',
    status: 'invalid',
    adult: 'blur',
    sort: 'nope',
    order: 'sideways',
    tab: 'unknown',
    labelMode: 'xor',
    gridGap: 'huge',
    size: 999,
    labels: [1, 'none', 'bad', 2.5],
  }));
  const p = state.loadPrefs();
  assert.equal(p.type, 'all');
  assert.equal(p.status, 'all');
  assert.equal(p.adult, 'show');
  assert.equal(p.adultBlur, true);
  assert.equal(p.sort, 'library');
  assert.equal(p.order, 'desc');
  assert.equal(p.tab, 'files');
  assert.equal(p.labelMode, 'any');
  assert.equal(p.gridGap, 'normal');
  assert.equal(p.size, 400);
  assert.deepEqual(p.labels, [1, 'none']);
});

test('cleanTitle and keepNames strip storefront noise and restore Latin names', () => {
  assert.equal(state.keepNames('「Folklore」水着', 'Swimsuit'), 'Folklore Swimsuit');
  assert.equal(state.cleanTitle('【SALE】 Cute Hoodie [PhysBones compatible]'), 'Cute Hoodie');
});

// ---------- 4. Regression tests for review findings ----------

test('mock boot populates visible library items and labels without 404s', () => {
  assert.ok(state.S.items.length > 0, 'expected items from mock backend');
  assert.ok(labels.L.list.length > 0, 'expected labels from /api/labels');
  assert.ok(state.S.items.every((it) => !it.hidden), 'hidden items must be excluded by default');
});

test('saveName and toggleFavorite update grid cells without pre-mutation masking patchCard', async () => {
  const it = state.S.items[0];
  const cellBefore = grid.cells[0];
  const origName = it.display_name;
  assert.equal(await grid.saveName(it, 'Custom Alias Test'), true);
  assert.equal(state.S.items[0].display_name, 'Custom Alias Test');
  assert.notEqual(grid.cells[0], cellBefore, 'rename must trigger replaceCell on the grid card');

  const cellAfterRename = grid.cells[0];
  const prevFav = !!state.S.items[0].favorite;
  await grid.toggleFavorite(state.S.items[0]);
  assert.equal(!!state.S.items[0].favorite, !prevFav);
  assert.notEqual(grid.cells[0], cellAfterRename, 'favorite toggle must trigger replaceCell on the grid card');

  await grid.saveName(state.S.items[0], origName || '');
});

test('patchCard clears omitted optional fields (folder_missing, shop_icon) while preserving pinned', () => {
  const it = state.S.items[0];
  it.folder_missing = true;
  it.shop_icon = '/shops/icon/test?v=1';
  it.pinned = true;
  const before = grid.cells[0];
  grid.patchCard({ id: it.id, name: it.name });
  assert.equal(it.folder_missing, undefined);
  assert.equal(it.shop_icon, undefined);
  assert.equal(it.pinned, true, 'pinned must not be cleared by detail payloads that omit it');
  assert.notEqual(grid.cells[0], before, 'clearing folder_missing must re-render the card');
});

test('setDetail with forceDetails updates Details tab even while picker input has focus', async () => {
  const it = state.S.items[0];
  await modal.openItem(it.id);
  assert.ok(state.S.detail, `openItem failed to load detail (openId=${state.S.openId})`);
  modal.setTab('details');
  const pickerInput = modal.M.pDetails.querySelector('input');
  assert.ok(pickerInput, 'expected linkPicker input in Details tab');
  pickerInput.focus();
  assert.equal(document.activeElement, pickerInput);

  const updated = { ...state.S.detail, tags: [...(state.S.detail.tags || []), 'NewlyLinkedCheck'] };
  modal.setDetail(updated, true, { forceDetails: true });
  assert.equal(modal.M.dirtyDetails, false, 'Details tab should have re-rendered immediately');
  const renderedTags = modal.M.pDetails.querySelectorAll('.tagpill').map((b) => b.textContent);
  assert.ok(renderedTags.includes('NewlyLinkedCheck'));
  modal.closeItem();
});

test('unsaved item note flushes on closeItem before S.detail is cleared', async () => {
  const it = state.S.items[0];
  await modal.openItem(it.id);
  assert.ok(state.S.detail, `openItem failed to load detail (openId=${state.S.openId})`);
  modal.setTab('details');
  const noteEl = modal.M.pDetails.querySelector('textarea');
  assert.ok(noteEl, 'expected note textarea');
  noteEl.value = 'Saved on Escape regression test';
  modal.closeItem();
  await new Promise((r) => setTimeout(r, 150));

  const persisted = await state.api('/api/items/' + it.id, { quiet: true });
  assert.equal(persisted.note, 'Saved on Escape regression test');
});

test('closeMenu and closeFloat ignore truthy Event arguments for restoreFocus', () => {
  const anchor = dom.h('button', { type: 'button', text: 'Trigger' });
  docBody.append(anchor);
  const startCount = anchor.focusCount;

  overlays.showMenu({ preventDefault() {}, stopPropagation() {}, clientX: 50, clientY: 50, target: anchor },
    [{ label: 'Item', run() {} }], { target: anchor });
  overlays.closeMenu({ type: 'scroll' });
  assert.equal(anchor.focusCount, startCount, 'Event argument must not restore focus in closeMenu');

  const panel = dom.h('div', {}, dom.h('button', { type: 'button', text: 'Inside' }));
  overlays.openFloat(anchor, panel, { key: 'test-float' });
  overlays.closeFloat({ type: 'resize' });
  assert.equal(anchor.focusCount, startCount, 'Event argument must not restore focus in closeFloat');
  anchor.remove();
});

test('toast duplicate suppression cancels fade-out and keeps toast alive', async () => {
  const toastBox = docBody.querySelector('#toasts');
  overlays.toast('info', 'Duplicate check');
  const el = toastBox.children.find((c) => c.dataset.msg === 'Duplicate check');
  assert.ok(el);
  el.dispatch('click');
  assert.ok(el.classList.contains('out'));
  overlays.toast('info', 'Duplicate check');
  assert.ok(!el.classList.contains('out'));
  await new Promise((r) => setTimeout(r, 260));
  assert.ok(el.isConnected, 'refreshed duplicate toast must not be removed by stale fade-out timer');
  el.remove();
});

test('confirmDialog focuses Cancel when danger is true', async () => {
  const p = overlays.confirmDialog('Delete?', 'Irreversible', 'Delete', true);
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(document.activeElement.textContent, 'Cancel');
  document.activeElement.dispatch('click');
  assert.equal(await p, false);
});

test('openCustomWizard aborts on failed edit fetch instead of opening blank create dialog', async () => {
  const beforeLayers = overlays.layers.length;
  await wizard.openCustomWizard('does-not-exist-999999');
  assert.equal(overlays.layers.length, beforeLayers);
});

test('renderDlSummary prefers fresher DP.data over stale S.status.downloads', async () => {
  downloads.openDownloads();
  await new Promise((r) => setTimeout(r, 150));
  state.S.status.downloads = { active: 5, queued: 4, failed: 3, speed_bps: 0, paused: false };
  downloads.DP.data = { active: [], queued: [], failed: [], recent: [], paused: true };
  downloads.DP.dataAt = performance.now() + 1000;
  downloads.renderDlSummary();
  assert.equal(downloads.DP.summary.textContent, '0 active · 0 queued · 0 failed');
  assert.equal(downloads.DP.retry.disabled, true);
  assert.equal(downloads.DP.cancelAll.disabled, true);
  assert.equal(downloads.DP.pause.disabled, false, 'paused queue must keep Resume enabled');
  downloads.closeDownloads();
});

test('all major panels, settings sections, pickers, and onboarding render cleanly', async () => {
  await settings.openSettings('account');
  for (const sec of ['interface', 'downloads', 'sync', 'import', 'translation', 'labels', 'adult', 'library', 'paths', 'about']) {
    settings.showSection(sec);
  }
  await new Promise((r) => setTimeout(r, 120));
  settings.closeSettings();

  wizard.openAddItem();
  await wizard.openCustomWizard();
  while (overlays.layers.length) overlays.layers[overlays.layers.length - 1].close();

  labels.openLabelFilter(labels.btnLabels);
  labels.openLabelPicker(labels.btnLabels, [state.S.items[0]], 'smoke');
  grid.openRelPop(labels.btnLabels, state.S.items[0]);
  await new Promise((r) => setTimeout(r, 120));
  overlays.closeFloat();

  // Single-row filter bar popovers (Status, Adult, Size) + reset
  grid.btnStatus.dispatch('click');
  assert.ok(overlays.FP.el, 'status filter menu should open');
  overlays.FP.el.querySelectorAll('.lp-row').find((b) => b.dataset.val === 'favorites')?.dispatch('click');
  assert.equal(state.prefs.status, 'favorites');
  assert.ok(grid.btnStatus.classList.contains('on'));

  grid.btnAdult.dispatch('click');
  assert.ok(overlays.FP.el, 'adult filter menu should open');
  overlays.FP.el.querySelectorAll('.lp-row').find((b) => b.dataset.val === 'hide')?.dispatch('click');
  assert.equal(state.prefs.adult, 'hide');
  assert.ok(grid.btnAdult.classList.contains('on'));

  grid.btnSize.dispatch('click');
  assert.ok(overlays.FP.el, 'size popover should open');
  overlays.closeFloat();

  grid.resetFilters(false);
  assert.equal(state.prefs.status, 'all');
  assert.equal(state.prefs.adult, 'show');
  assert.ok(!grid.btnStatus.classList.contains('on'));
  assert.ok(!grid.btnAdult.classList.contains('on'));
  await new Promise((r) => setTimeout(r, 120));

  await onboarding.openOnboarding({ auto: false });
  assert.equal(onboarding.OB.open, true);
  // Step 2: switch across Local LLM, Langbly, DeepL (exercises gb and KEYED)
  onboarding.OB.step = 1;
  for (const mode of ['local', 'langbly', 'deepl', 'google', 'off']) {
    onboarding.OB.draft.translate_mode = mode;
    onboarding.renderOnboarding();
  }
  onboarding.closeOnboarding();
  assert.equal(onboarding.OB.open, false);
});

test('renderSync (running), replaceCell with ctxMenu, searchFor from modal, and Settings->Labels actions work', async () => {
  // 1. renderSync while running (exercises setBar)
  const prevSync = state.S.status.sync;
  state.S.status.sync = { running: true, phase: 'metadata', message: 'Fetching details', done: 5, total: 10, last_error: null };
  grid.renderSync();
  state.S.status.sync = prevSync;
  grid.renderSync();

  // 2. replaceCell while ctxMenu targets the cell (exercises ctxMenu)
  const c0 = grid.cells[0];
  overlays.showMenu({ preventDefault() {}, stopPropagation() {}, clientX: 20, clientY: 20, target: c0 },
    [{ label: 'Test', run() {} }], { target: c0 });
  grid.replaceCell(0);
  assert.equal(overlays.ctxMenu.target, grid.cells[0]);
  overlays.closeMenu();

  // 3. searchFor while item modal is open (exercises searchFromModal)
  await modal.openItem(state.S.items[0].id);
  grid.searchFor('shop:"Atelier Mochi"');
  assert.equal(state.S.openId, null);
  grid.setQuery('');
  await new Promise((r) => setTimeout(r, 120));

  // 4. Settings -> Labels: clicking color swatch & count button (exercises labelColor and showLabel)
  await settings.openSettings('labels');
  const swatch = settings.LS.el.querySelector('.lset-sw');
  assert.ok(swatch, 'expected label swatch in Settings -> Labels');
  swatch.dispatch('click');
  assert.ok(overlays.FP.el, 'color picker should open');
  overlays.closeFloat();
  const countBtn = settings.LS.el.querySelector('.lset-cnt');
  if (countBtn) countBtn.dispatch('click');
  settings.closeSettings();
});

test('creating a label in openLabelPicker keeps the new label ID on target items', async () => {
  const it = state.S.items[0];
  labels.openLabelPicker(labels.btnLabels, [it], 'create-test');
  const search = overlays.FP.el.querySelector('input');
  search.value = 'BrandNewAuditLabel';
  search.dispatch('input');
  const createBtn = overlays.FP.el.querySelector('.create');
  assert.ok(createBtn, 'expected Create button in label picker');
  createBtn.dispatch('click');
  await new Promise((r) => setTimeout(r, 150));
  const created = labels.L.list.find((l) => l.name === 'BrandNewAuditLabel');
  assert.ok(created, 'new label should be registered in L.list');
  assert.ok((it.labels || []).includes(created.id), 'target item must keep the newly created label ID');
  overlays.closeFloat();

  // Also verify modal-opened label creation updates the grid item behind the modal even when SSE arrives first
  await modal.openItem(it.id);
  labels.openLabelPicker(labels.btnLabels, [state.S.detail], 'modal-create-test');
  const mSearch = overlays.FP.el.querySelector('input');
  mSearch.value = 'ModalCreatedLabel';
  mSearch.dispatch('input');
  overlays.FP.el.querySelector('.create').dispatch('click');
  await new Promise((r) => setTimeout(r, 150));
  const mCreated = labels.L.list.find((l) => l.name === 'ModalCreatedLabel');
  assert.ok(mCreated);
  assert.ok((state.S.detail.labels || []).includes(mCreated.id));
  assert.ok((state.S.items[0].labels || []).includes(mCreated.id), 'grid card must receive label created from modal');
  overlays.closeFloat();
  modal.closeItem();
});

test('direct item switch flushes unsaved note and onPanelDownload updates speed_bps', async () => {
  const [itA, itB] = state.S.items;
  await modal.openItem(itA.id);
  modal.setTab('details');
  const noteEl = modal.M.pDetails.querySelector('textarea');
  noteEl.value = 'Flushed on direct item switch';
  await modal.openItem(itB.id);
  await new Promise((r) => setTimeout(r, 150));
  const persistedA = await state.api('/api/items/' + itA.id, { quiet: true });
  assert.equal(persistedA.note, 'Flushed on direct item switch');
  modal.closeItem();

  downloads.openDownloads();
  await new Promise((r) => setTimeout(r, 150));
  const fakeRow = { id: 999999, item_id: itA.id, bytes_done: 100, size: 1000, speed_bps: 0, state: 'downloading' };
  downloads.DP.data = { active: [fakeRow], queued: [], failed: [], recent: [], paused: false };
  downloads.DP.dataAt = performance.now() + 1000;
  downloads.renderDownloads();
  downloads.onPanelDownload({ id: 999999, item_id: itA.id, state: 'downloading', bytes_done: 500, size: 1000, speed_bps: 2 * 1024 * 1024 });
  assert.equal(fakeRow.speed_bps, 2 * 1024 * 1024);
  downloads.renderDlSummary();
  assert.ok(downloads.DP.summary.textContent.includes('MB/s'), 'summary should show live updated speed_bps');
  downloads.closeDownloads();
});

// Close mock intervals/EventSource so the Node test runner exits naturally with its real exit code.
test.after(async () => {
  const main = await import(pathToFileURL(path.join(ROOT, 'web/js/main.js')).href);
  main.stopEvents();
  window.__mock?.stop?.();
});
