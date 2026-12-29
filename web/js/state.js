// Shared application state, persisted preferences, DOM anchors, title cleanup, and API client.
import { $, URLQ } from './dom.js';
import { toast } from './overlays.js';

/* ============================================================ state */
export const PREF_KEY = 'bm.prefs.v1';
export const GRID_GAPS = { compact: '16px', normal: '28px', spacious: '38px' };
export const DEFAULT_PREFS = {
  type: 'all', status: 'all', adult: 'show', adultBlur: true, sort: 'library', order: 'desc',
  size: 220, gridGap: 'normal', english: true, cleanTitles: true, tab: 'files', descEn: false,
  labels: [], labelMode: 'any',
  cardTint: true, cardGlow: true, animGifs: true, cardLabels: true, cardStats: true, cardRels: true, reduceMotion: false,
};
export function loadPrefs() {
  try {
    const p = JSON.parse(localStorage.getItem(PREF_KEY) || 'null');
    if (p && typeof p === 'object') {
      const merged = { ...DEFAULT_PREFS, ...p };
      // Migrate legacy adult='blur' filter value into the independent adultBlur toggle.
      if (merged.adult === 'blur') { merged.adult = 'show'; merged.adultBlur = true; }
      if (!['all', 'avatar', 'asset'].includes(merged.type)) merged.type = DEFAULT_PREFS.type;
      if (!['all', 'downloaded', 'not_downloaded', 'updates', 'favorites', 'delisted', 'custom', 'hidden'].includes(merged.status)) merged.status = DEFAULT_PREFS.status;
      if (!['show', 'hide', 'only'].includes(merged.adult)) merged.adult = DEFAULT_PREFS.adult;
      if (!['library', 'added', 'name', 'published', 'size', 'price', 'wishes', 'id', 'shop', 'label'].includes(merged.sort)) merged.sort = DEFAULT_PREFS.sort;
      if (!['asc', 'desc'].includes(merged.order)) merged.order = DEFAULT_PREFS.order;
      if (!['files', 'details', 'desc'].includes(merged.tab)) merged.tab = DEFAULT_PREFS.tab;
      if (!['any', 'all'].includes(merged.labelMode)) merged.labelMode = DEFAULT_PREFS.labelMode;
      if (!(merged.gridGap in GRID_GAPS)) merged.gridGap = DEFAULT_PREFS.gridGap;
      const sz = Number(merged.size);
      merged.size = Number.isFinite(sz) ? Math.max(160, Math.min(400, Math.round(sz / 10) * 10)) : DEFAULT_PREFS.size;
      merged.labels = Array.isArray(merged.labels) ? merged.labels.filter((x) => x === 'none' || Number.isInteger(x)) : [];
      for (const k of ['adultBlur', 'english', 'cleanTitles', 'descEn', 'cardTint', 'cardGlow', 'animGifs', 'cardLabels', 'cardStats', 'cardRels', 'reduceMotion']) {
        merged[k] = !!merged[k];
      }
      return merged;
    }
  } catch { /* ignore */ }
  return { ...DEFAULT_PREFS };
}
export const prefs = loadPrefs();
export function savePrefs() { try { localStorage.setItem(PREF_KEY, JSON.stringify(prefs)); } catch { /* ignore */ } }

export const S = {
  q: URLQ.get('q') || '',
  items: [], indexById: new Map(), total: 0, loaded: false, loadError: null,
  ids: new Set(),
  status: null, settings: null,
  openId: null, detail: null,
  connected: false,
};
export function rebuildItemIndex() {
  S.indexById.clear();
  for (let i = 0; i < S.items.length; i++) S.indexById.set(S.items[i].id, i);
}

// The full Booth title in the chosen language.
export const fullName = (it) => (prefs.english && it.name_en ? enTitle(it.name, it.name_en) : it.name) || it.id || '';
// The automatic name: avatars by just their name ("Lucifer"), everything else by its title.
export const autoName = (it) => (it.is_avatar && (prefs.english ? it.short_name : it.short_name_ja)) || fullName(it);
// What items are called in the UI: the name the user gave it (Rename), else the automatic one.
export const itemName = (it) => it.display_name || autoName(it);
export const shopName = (it) => (prefs.english && it.shop_name_en ? it.shop_name_en : it.shop_name) || '';

/* ============================================================ api + toasts */
export async function api(path, opts = {}) {
  const { method = 'GET', body, signal, quiet } = opts;
  const init = { method, headers: {}, signal };
  if (method !== 'GET') {
    init.headers['X-BM'] = '1';
    if (body !== undefined) { init.headers['Content-Type'] = 'application/json'; init.body = JSON.stringify(body); }
  }
  let res;
  try { res = await fetch(path, init); }
  catch (e) {
    if (e.name !== 'AbortError' && !quiet) toast('error', 'Cannot reach the BoothManager backend.');
    throw e;
  }
  let data = null;
  try { const t = await res.text(); data = t ? JSON.parse(t) : null; } catch { /* non-JSON */ }
  if (!res.ok) {
    const msg = (data && data.error) || `Request failed (HTTP ${res.status})`;
    if (!quiet) toast('error', msg);
    const err = new Error(msg);
    err.status = res.status;
    throw err;
  }
  return data;
}
export const post = (path, body, opts) => api(path, { method: 'POST', body: body ?? {}, ...opts });
// Escapes a value for use inside a double-quoted CSS string (e.g. url("...")): backslash, quote and line breaks.

/* ---------- English title cleanup (cosmetic) ---------- */
const NOISE = [
  'Original 3D Model', 'Original 3D Avatar', 'Original 3D Costume', 'Original 3D :', 'Original 3D', 'Original Model',
  'Release commemorative sale', 'VRC Assumed Model',
  '✦ On Sale ✦', '✦On sale✦', '✨ Launch Sale ✨', '✨ On sale ✨',
  '🎁 OPEN SALE 🎁', '⭐Sale⭐', '💝~On sale💝', '💙 Coming soon to release 🖤',
];
const NOISE_PATTERNS = [
  ...NOISE.map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')),
  // Bracketed, parenthesized, or symbol-wrapped avatar-count / multi-avatar tags
  '(?:(?:✨|👑|❖|🖤)\\s*)?(?:[【\\[(\'"「『]|✨|👑|❖|🖤)\\s*(?:[^\\s\\w【\\[\\]()]{1,3}\\s*)?(?:(?:compatible\\s+with|supports?)\\s+(?:\\d+\\s*(?:avatars?|models?)?|multiple\\s+avatars?)|multi-?avatar\\s+compatible|\\d+\\s*avatars?(?:\\s*,?\\s*\\+?head)?\\s*(?:compatible|outfit|clothing|set|hair(?:style)?)?|all\\s+avatars?)(?:\\s+(?:outfit|clothing|set|hair(?:style)?))?\\s*!?\\s*(?:[】\\])\'"」』]|✨|👑|❖|🖤)(?:\\s*(?:✨|👑|❖|🖤))?',
  // Inline avatar-count / multi-avatar compatibility phrases
  '(?:[/|]\\s*)?(?:(?:compatible\\s+with|supports?)\\s+(?:\\d+\\s*(?:avatars?|models?)|multiple\\s+avatars?)|multi-?avatar\\s+compatible|\\d+\\s*avatars?\\s+compatible)\\b!?',
  // Bracketed or parenthesized sale, discount, free, sold-out, and limited-time tags
  '(?:(?:✨|👑|❖|🖤)\\s*)?[【\\[(]\\s*(?:[^\\s\\w【\\[\\]()]{0,4}\\s*)?(?:(?:\\w+\\s+){0,3}sale[!！]*|\\d{1,2}\\s*%\\s*off|free(?:\\s*(?:distribution|set|gift|sales?\\s+event|for\\s+\\d+\\s+\\w+(?:\\s+only)?|[,/\\s]\\s*free|/\\s*cc0))?|sold\\s+out|limited\\s+\\d+\\s+\\w+)\\s*(?:[^\\s\\w【\\[\\]()]{0,4}\\s*)?[】\\])](?:\\s*(?:✨|👑|❖|🖤))?',
  // Bracketed or parenthesized VRChat / VRC / MA / PB / Quest / 3D boilerplate tags
  '(?:(?:✨|👑|❖|🖤)\\s*)?[【\\[(]\\s*(?:(?:for\\s+|assumed\\s+for\\s+|designed\\s+for\\s+)?(?:vrchat|vrc)(?:\\s*[/・&]\\s*(?:ma|vrm|quest|pb|physbones?|unity|warudo|resonite))?(?:\\s+(?:assumed|assumption|compatible|designed|outfit|clothing|hair|gimmick|world|model)(?:\\s+model)?)?|(?:ma|modular\\s+avatar|pb|physbones?|pc\\s*[/&・]\\s*quest|quest\\s*[/&・]\\s*face\\s*tracking)\\s*(?:compatible|supported)?|pb|3d\\s+(?:model|outfit|costume|hairstyle|world|environment/world)(?:\\s+(?:for\\s+vrchat|model))?|clothing\\s+model\\s+for\\s+vrchat|vrchat\\s+compatible\\s+world|unity\\s*/\\s*vrchat|avatar\\s+gimmick|default)\\s*[】\\])](?:\\s*(?:✨|👑|❖|🖤))?',
  // Inline "For VRChat" / "For VRC" and "*Updated YYYY/MM/DD*" stamps
  '(?:^|\\s[-/|·]?\\s*)for\\s+(?:vrchat|vrc)(?:\\s*,?\\s*(?:mobile|resonite)\\s+compatible)?\\b',
  '\\*Updated\\s+[\\d/.-]+\\*',
  // Promotional hashtags (requires at least one letter so #1 / #12 stay intact)
  '#(?:[A-Za-z_\\u3040-\\u30ff\\u4e00-\\u9fff][A-Za-z0-9_\\-\\u3040-\\u30ff\\u4e00-\\u9fff]+|\\d+[A-Za-z][A-Za-z0-9_\\-]*)',
];
const NOISE_RE = new RegExp(NOISE_PATTERNS.join('|'), 'giu');
const cleanCache = new Map();
// Machine translation sometimes drops a name the shop put in 「」 or 『』 ("「Folklore」Swimsuit" -> "Swimsuit").
// Latin-script names that went missing are put back in front.
const NAME_BRACKET_RE = /[「『]([^」』]{2,40})[」』]/gu;
const LATIN_NAME_RE = /^[\p{Script=Latin}\d][\p{Script=Latin}\d\s'’.&+!:-]*$/u;
export function keepNames(orig, en) {
  if (!orig || !en) return en;
  const low = en.toLowerCase();
  const lost = [];
  for (const m of orig.matchAll(NAME_BRACKET_RE)) {
    const n = m[1].trim();
    if (LATIN_NAME_RE.test(n) && /\p{Script=Latin}{2}/u.test(n) && !low.includes(n.toLowerCase()) && !lost.includes(n)) lost.push(n);
  }
  return lost.length ? `${lost.join(' ')} ${en}` : en;
}
export const enTitle = (orig, en) => cleanTitle(keepNames(orig, en));
export function cleanTitle(s) {
  if (!s || !prefs?.cleanTitles) return s;
  let c = cleanCache.get(s);
  if (c !== undefined) return c;
  c = s.replace(NOISE_RE, ' ')
    .replace(/\[\s*\]|\(\s*\)|【\s*】|「\s*」|『\s*』|❖\s*❖|👑\s*👑|🖤\s*🖤/gu, ' ')
    .replace(/\[\s*\]|\(\s*\)|【\s*】/g, ' ')
    .replace(/\[\s+/g, '[').replace(/\s+\]/g, ']')
    .replace(/\s+/g, ' ')
    .replace(/^(?:[\s/:|・~❖]|-(?=\s))+|(?:(?<=\s)-|[\s/:|・~❖])+$/gu, '').trim();
  if (c.length < 2) c = s;
  if (cleanCache.size > 5000) cleanCache.clear();
  cleanCache.set(s, c);
  return c;
}


/* ============================================================ top bar */
export const el = {
  top: $('#top'), q: $('#q'), qClear: $('#qClear'), qHelpBtn: $('#qHelpBtn'), qHelp: $('#qHelp'),
  searchIc: $('#searchIc'), qRecent: $('#qRecent'), conn: $('#conn'),
  syncBtn: $('#syncBtn'), syncMenuBtn: $('#syncMenuBtn'), syncMenu: $('#syncMenu'),
  syncStrip: $('#syncStrip'), syncStripInner: $('#syncStrip .ss-inner'),
  dlBtn: $('#dlBtn'), setBtn: $('#setBtn'),
  bannerWrap: $('#bannerWrap'), banner: $('#banner'),
  updateBannerWrap: $('#updateBannerWrap'), updateBanner: $('#updateBanner'),
  addBtn: $('#addBtn'),
  filtSlot: $('#filtSlot'), filtBtn: $('#filtBtn'), filtPop: $('#filtPop'),
  filters: $('#filters'), empty: $('#empty'), grid: $('#grid'), onboarding: $('#onboarding'),
};

export function setUrl(changes, mode) {
  const p = new URLSearchParams(location.search);
  if ('q' in changes) { changes.q ? p.set('q', changes.q) : p.delete('q'); }
  if ('id' in changes) { changes.id ? p.set('id', changes.id) : p.delete('id'); }
  const s = p.toString();
  const url = location.pathname + (s ? '?' + s : '') + location.hash;
  if (mode === 'push') history.pushState({ bmModal: 1 }, '', url);
  else history.replaceState(mode === 'clear' ? null : history.state, '', url);
}


export let statusAt = 0;
export function touchStatusAt() { statusAt = performance.now(); }

let ignorePopCount = 0;
export function bumpIgnorePop() { ignorePopCount++; }
export function consumeIgnorePop() {
  if (ignorePopCount > 0) { ignorePopCount--; return true; }
  return false;
}