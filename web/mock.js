// Dev-only fake backend. app.js imports this ONLY when the page is opened with ?mock=1.
// It replaces window.fetch for /api/* and window.EventSource with in-memory fakes.
// Extra URL switches: &empty=1 (empty library), &nologin=1 (no cookie).
// Console helpers: __mock.dropSSE() simulates a lost connection, __mock.items is the data.

const P = new URLSearchParams(location.search);
let seed = 1337;
const rnd = () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
const pick = (a) => a[Math.floor(rnd() * a.length)];
const range = (a, b) => Math.floor(a + rnd() * (b - a + 1));
const now = () => Math.floor(Date.now() / 1000);
const delay = (ms) => new Promise((r) => setTimeout(r, ms));

function hslHex(h, s, l) {
  s /= 100; l /= 100;
  const k = (n) => (n + h / 30) % 12, a = s * Math.min(l, 1 - l);
  const f = (n) => Math.round(255 * (l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)))));
  return '#' + [f(0), f(8), f(4)].map((x) => x.toString(16).padStart(2, '0')).join('');
}
const escXml = (s) => String(s ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/'/g, '&#39;').replace(/"/g, '&quot;');
function svgArt(seedN, label, kind) {
  const h1 = (seedN * 47) % 360, h2 = (h1 + 60) % 360;
  const shapes = kind === 'wide'
    ? `<rect x='40' y='260' width='320' height='100' rx='18' fill='hsl(${h2} 80% 70% / .35)'/>`
    : `<circle cx='${120 + (seedN % 5) * 40}' cy='170' r='90' fill='hsl(${h2} 80% 70% / .35)'/><rect x='${60 + (seedN % 3) * 70}' y='230' width='170' height='120' rx='24' fill='hsl(${h1} 90% 80% / .25)'/>`;
  const s = `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 400 400'><defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='hsl(${h1} 65% 46%)'/><stop offset='1' stop-color='hsl(${h2} 70% 18%)'/></linearGradient></defs><rect width='400' height='400' fill='url(#g)'/>${shapes}<text x='200' y='372' font-family='sans-serif' font-size='26' font-weight='700' text-anchor='middle' fill='white' fill-opacity='.85'>${escXml(label)}</text></svg>`;
  return 'data:image/svg+xml,' + encodeURIComponent(s);
}

/* ---------------- data ---------------- */
const SHOPS = ['Atelier Mochi', 'Nekoya Studio', 'Sakura Works', 'ポケット工房', 'Lunar Threads', 'KitsuneLab', 'Studio Aoi', 'Pixel Bakery'];
const SHOPS_EN = { 'ポケット工房': 'Pocket Workshop' };
const AV_NAMES = [['みるく', 'Milk'], ['ことね', 'Kotone'], ['ルーナ', 'Luna'], ['ひなた', 'Hinata'], ['あずき', 'Azuki'], ['シアン', 'Cyan'], ['もちこ', 'Mochiko'], ['ネリ', 'Neri'], ['ミント', 'Mint'], ['リコ', 'Riko'], ['ユズ', 'Yuzu'], ['ソラ', 'Sora']];
const AS_NAMES = [['セーラー服', 'Sailor Uniform'], ['パーカー', 'Hoodie'], ['ネコ耳セット', 'Cat Ear Set'], ['ニーソックス', 'Knee Socks'], ['浴衣', 'Yukata'], ['ツインテール', 'Twin Tails'], ['メガネ', 'Glasses'], ['しっぽ', 'Tail'], ['ブーツ', 'Boots'], ['ワンピース', 'Dress'], ['髪飾り', 'Hair Ornament'], ['ジャケット', 'Jacket']];
const NOISE_PRE = ['【SALE】 ', '✦ On Sale ✦ ', '[Free distribution] ', '', '', ''];
const NOISE_POST = [' Original 3D Model', ' [PhysBones compatible]', '', ' (PB compatible)', '', ''];
const TAGS = ['VRChat', 'Quest', 'PhysBones', 'Modular Avatar', 'Female', 'Male', 'Cute', 'Cool', 'Fantasy', 'Winter', 'Summer', 'Lilium', 'Rurune', 'Manuka', 'Kikyo', 'Shinano'];
const CATS = ['3D Characters', '3D Clothing', '3D Accessories', '3D Hair', '3D Textures'];

const items = [];
const dls = new Map(); // item id -> Downloadable[]
let dlId = 90000;
const LABEL_PALETTE = ['#fdda0d', '#fb923c', '#f43f5e', '#c084fc', '#60a5fa', '#2dd4bf', '#4ade80', '#a3e635', '#f472b6', '#94a3b8'];
let nextLabelId = 4;
const labels = [
  { id: 1, name: 'Main avatars', color: '#fdda0d', position: 0 },
  { id: 2, name: 'Outfits', color: '#60a5fa', position: 1 },
  { id: 3, name: 'To try', color: '#4ade80', position: 2 },
];
const labelsOut = () => labels.map((l, idx) => ({
  ...l, position: idx,
  count: items.filter((it) => !it.hidden && it.labels.includes(l.id)).length,
}));
const labelPos = (id) => {
  const i = labels.findIndex((l) => l.id === id);
  return i >= 0 ? i : 9999;
};
const sortItemLabels = (ids) => [...new Set(ids)].filter((id) => labels.some((l) => l.id === id)).sort((a, b) => labelPos(a) - labelPos(b));

function makeDl(itemId, i, state) {
  const size = range(4, 600) * 1024 * 1024;
  const f = {
    id: dlId++, label: pick(['Avatar_Package', 'Unitypackage_Main', 'Texture_Pack', 'PSD_Files', 'Readme_Manual', 'Quest_Version', 'Extra_Colors']) + '_v' + range(1, 4) + '.' + pick(['zip', 'unitypackage', 'zip']),
    filename: null, size, bytes_done: 0, state, error: null, removed: false, is_new: false,
    first_seen: now() - range(1, 400) * 86400, downloaded_at: null, url: null, item_id: itemId,
  };
  f.filename = f.label;
  if (state === 'done') { f.bytes_done = size; f.downloaded_at = now() - range(1, 300) * 3600; f.url = `/media/${itemId}/Binary/${encodeURIComponent(f.filename)}`; }
  if (state === 'downloading') f.bytes_done = Math.floor(size * rnd() * 0.8);
  if (state === 'failed') { f.bytes_done = Math.floor(size * rnd() * 0.5); f.error = pick(['Connection reset by peer', 'HTTP 403: download link expired', 'Not enough disk space']); }
  return f;
}

function build() {
  if (P.get('empty') === '1') return;
  const n = 60;
  for (let i = 0; i < n; i++) {
    const isAv = i % 5 < 2;
    const [jp, en] = isAv ? AV_NAMES[i % AV_NAMES.length] : AS_NAMES[i % AS_NAMES.length];
    const id = String(5000000 + i * 137);
    const shop = SHOPS[i % SHOPS.length];
    const jpName = isAv ? `オリジナル3Dモデル『${jp}』` : `${jp} for 各種アバター`;
    const enName = rnd() < 0.8 ? pick(NOISE_PRE) + (isAv ? en : `${en} for various avatars`) + pick(NOISE_POST) : null;
    const hue = (i * 47) % 360;
    const it = {
      id, booth_id: 5000000 + i * 137, source: i % 11 === 0 ? 'gift' : 'library', name: jpName, name_en: enName,
      shop_name: shop, shop_name_en: SHOPS_EN[shop] || (/^[\x00-\x7f]*$/.test(shop) ? null : shop),
      thumb_url: i % 17 === 5 ? null : svgArt(i, (isAv ? en : en.split(' ')[0]).slice(0, 14)),
      accent: i % 17 === 5 ? null : hslHex(hue, 80, 60),
      is_avatar: isAv, is_adult: i % 8 === 3, price: i % 9 === 4 ? 'FREE' : `${range(5, 90) * 100} JPY`,
      wish_count: rnd() < 0.1 ? null : range(3, 4000),
      published_at: new Date(Date.now() - range(10, 1200) * 86400000).toISOString().slice(0, 10),
      added_at: now() - (n - i) * 86400, library_order: i, favorite: i % 13 === 2, hidden: i % 29 === 28, delisted: i % 21 === 7,
      display_name: null, folder_missing: false,
      labels: isAv && i % 4 === 0 ? [1] : !isAv && i % 6 === 1 ? [2] : i % 9 === 2 ? [3] : [],
      description: `${jpName}\n\nご購入ありがとうございます。\nPurchase terms and manual: https://example.com/terms/${id}\nSee also: https://booth.pm/en/items/${5000000 + ((i + 3) % n) * 137} and https://booth.pm/ja/items/1234 (not in library).\n\nTwitter: https://x.com/example_${id}, thanks!`,
      description_en: rnd() < 0.7 ? `${en} (translated description)\n\nThank you for your purchase.\nManual: https://example.com/terms/${id}\nRelated item: https://booth.pm/en/items/${5000000 + ((i + 5) % n) * 137}\n\nA <b>tag-like</b> text & ampersand to check escaping.` : null,
      url: `https://booth.pm/en/items/${5000000 + i * 137}`, shop_url: `https://example-shop-${i % SHOPS.length}.booth.pm/`,
      category: CATS[i % CATS.length], tags: [...new Set([pick(TAGS), pick(TAGS), pick(TAGS), pick(TAGS)])],
      images: Array.from({ length: range(2, 6) }, (_, k) => svgArt(i * 7 + k + 1, `${en.slice(0, 10)} ${k + 1}`, k % 3 === 2 ? 'wide' : 'tall')),
      vrc_avatar: isAv && i % 3 === 0 ? 'https://vrchat.com/home/avatar/avtr_00000000-0000-0000-0000-000000000000' : null,
      vrc_world: null, features: { face_tracking: isAv && i % 4 === 0, quest: isAv && i % 3 === 1, mochi: !isAv && i % 5 === 1 },
      note: i % 6 === 0 ? 'Bought during the winter sale.' : '', aliases: i % 7 === 0 ? ['alt name'] : [],
      folder: `Assets/${id}`, rels: new Set(),
    };
    items.push(it);
    let list = [];
    const k = i % 10;
    if (k === 0) list = [];
    else if (k === 1) list = [makeDl(id, 0, 'available'), makeDl(id, 1, 'available')];
    else if (k === 2) list = [makeDl(id, 0, 'downloading'), makeDl(id, 1, 'queued')];
    else if (k === 3) list = [makeDl(id, 0, 'failed')];
    else if (k === 4) { list = [makeDl(id, 0, 'done'), makeDl(id, 1, 'available')]; }
    else if (k === 5) { list = [makeDl(id, 0, 'done'), makeDl(id, 1, 'done'), makeDl(id, 2, 'ignored')]; }
    else list = Array.from({ length: range(1, 3) }, (_, j) => makeDl(id, j, 'done'));
    if (i % 9 === 6 && list.length) { const nf = makeDl(id, 9, 'available'); nf.is_new = true; list.push(nf); it._hasUpdate = true; }
    if (i % 12 === 8 && list.length) list[0].removed = true;
    dls.set(id, list);
  }
  // relations: each asset designed for 1-2 avatars
  const avs = items.filter((x) => x.is_avatar);
  items.filter((x) => !x.is_avatar).forEach((a, i) => {
    for (const av of [avs[i % avs.length], avs[(i * 3 + 1) % avs.length]].slice(0, 1 + (i % 2))) { a.rels.add(av.id); av.rels.add(a.id); }
  });
}
build();

/* ---------------- computed views ---------------- */
function dlState(it) {
  const l = (dls.get(it.id) || []).filter((d) => d.state !== 'ignored');
  if (!l.length) return 'no_files';
  if (l.some((d) => d.state === 'downloading')) return 'downloading';
  const done = l.filter((d) => d.state === 'done').length;
  return done === l.length ? 'complete' : done ? 'partial' : 'none';
}
const itemById = (id) => items.find((x) => x.id === String(id));
function summary(it) {
  const l = dls.get(it.id) || [];
  const visibleRels = [...it.rels].filter((rid) => !itemById(rid)?.hidden).length;
  return {
    id: it.id, booth_id: it.booth_id, source: it.source, name: it.name, name_en: it.name_en, display_name: it.display_name || null,
    shop_name: it.shop_name, shop_name_en: it.shop_name_en, shop_icon: null, thumb_url: it.thumb_url, accent: it.accent,
    is_avatar: it.is_avatar, is_adult: it.is_adult, price: it.price, wish_count: it.wish_count, published_at: it.published_at,
    added_at: it.added_at, library_order: it.library_order,
    size_bytes: l.filter((d) => d.state === 'done').reduce((s, d) => s + (d.size || 0), 0), file_count: l.length,
    dl_state: dlState(it), has_update: !!it._hasUpdate, favorite: it.favorite, hidden: !!it.hidden,
    delisted: it.delisted, folder_missing: !!it.folder_missing, related_count: visibleRels, labels: sortItemLabels(it.labels || []),
  };
}
const mini = (x) => ({ id: x.id, name: x.name, name_en: x.name_en, display_name: x.display_name || null, thumb_url: x.thumb_url, is_adult: x.is_adult, is_avatar: x.is_avatar, shop_name: x.shop_name, shop_name_en: x.shop_name_en, library_order: x.library_order });
function detail(it) {
  const rel = [...it.rels].map(itemById).filter(Boolean);
  return {
    ...summary(it), description: it.description, description_en: it.description_en, url: it.url, shop_url: it.shop_url, category: it.category,
    tags: it.tags, images: it.images, downloadables: (dls.get(it.id) || []).map(dlOut), local_files: it.id.endsWith('7') ? [{ name: 'my_edit.blend', path: 'Binary/my_edit.blend', size: 3145728, url: `/media/${it.id}/Binary/my_edit.blend` }] : [],
    avatars: it.is_avatar ? [] : rel.filter((x) => x.is_avatar).map(mini), assets: it.is_avatar ? rel.filter((x) => !x.is_avatar).map(mini) : [],
    more_by_shop: items.filter((x) => x.shop_name === it.shop_name && x.id !== it.id).slice(0, 24).map(mini),
    vrc_avatar: it.vrc_avatar, vrc_world: it.vrc_world, features: it.features, note: it.note, aliases: it.aliases, folder: it.folder,
  };
}
const dlOut = (d) => { const { item_id, ...rest } = d; return { ...rest }; };

/* ---------------- search ---------------- */
function parseQ(q) {
  const out = [];
  for (const m of (q || '').matchAll(/(-?)(?:(\w+):)?(?:"([^"]*)"|(\S+))/g)) out.push({ neg: !!m[1], key: m[2] ? m[2].toLowerCase() : null, val: (m[3] ?? m[4] ?? '').toLowerCase() });
  return out;
}
function matches(it, t) {
  const sm = summary(it);
  const hay = [it.display_name, it.name, it.name_en, it.shop_name, it.shop_name_en, it.description, ...it.tags, ...it.aliases].join(' ').toLowerCase();
  let ok;
  switch (t.key) {
    case 'shop': case 'author': ok = (it.shop_name + ' ' + (it.shop_name_en || '')).toLowerCase().includes(t.val); break;
    case 'tag': ok = it.tags.some((x) => x.toLowerCase().includes(t.val)); break;
    case 'label': ok = (it.labels || []).some((lid) => labels.find((l) => l.id === lid)?.name.toLowerCase().includes(t.val)); break;
    case 'id': ok = it.id === t.val; break;
    case 'rel': ok = it.id === t.val || it.rels.has(t.val); break;
    case 'is':
      ok = { avatar: it.is_avatar, asset: !it.is_avatar, adult: it.is_adult, fav: it.favorite, hidden: !!it.hidden, unlabeled: !(it.labels || []).length, update: sm.has_update, delisted: it.delisted, missing: sm.dl_state === 'none' || sm.dl_state === 'partial', custom: it.source === 'custom' }[t.val] ?? false;
      break;
    default: ok = hay.includes(t.val);
  }
  return t.neg ? !ok : ok;
}
function listItems(p) {
  const terms = parseQ(p.get('q'));
  const type = p.get('type') || 'all', status = p.get('status') || 'all', adult = p.get('adult') || 'show';
  const rawLabels = (p.get('labels') || '').split(',').map((s) => s.trim()).filter(Boolean);
  const wantNone = rawLabels.includes('none');
  const wantIds = rawLabels.filter((x) => /^\d+$/.test(x)).map(Number);
  const labelMode = p.get('label_mode') === 'all' ? 'all' : 'any';
  const wantsHidden = status === 'hidden' || terms.some((t) => !t.neg && t.key === 'is' && t.val === 'hidden');
  let rows = items.filter((it) => {
    if (!wantsHidden && it.hidden) return false;
    if (status === 'hidden' && !it.hidden) return false;
    if (type === 'avatar' && !it.is_avatar) return false;
    if (type === 'asset' && it.is_avatar) return false;
    if (adult === 'hide' && it.is_adult) return false;
    if (adult === 'only' && !it.is_adult) return false;
    if (rawLabels.length) {
      const ls = it.labels || [];
      if (labelMode === 'all' && !wantNone) {
        if (!wantIds.every((id) => ls.includes(id))) return false;
      } else {
        const hit = (wantNone && !ls.length) || wantIds.some((id) => ls.includes(id));
        if (!hit) return false;
      }
    }
    const s = summary(it);
    if (status === 'downloaded' && s.dl_state !== 'complete') return false;
    if (status === 'not_downloaded' && !(s.dl_state === 'none' || s.dl_state === 'partial')) return false;
    if (status === 'updates' && !s.has_update) return false;
    if (status === 'favorites' && !it.favorite) return false;
    if (status === 'delisted' && !it.delisted) return false;
    if (status === 'custom' && it.source !== 'custom') return false;
    return terms.every((t) => matches(it, t));
  }).map(summary);
  const sort = p.get('sort') || 'library', dir = p.get('order') === 'asc' ? 1 : -1;
  const key = {
    library: (x) => -x.library_order, added: (x) => x.added_at, name: (x) => (x.display_name || x.name_en || x.name).toLowerCase(),
    published: (x) => x.published_at || '', size: (x) => x.size_bytes, price: (x) => parseInt((x.price || '0').replace(/\D/g, ''), 10) || 0,
    wishes: (x) => x.wish_count || 0, id: (x) => (/^[0-9]+$/.test(x.id) ? Number(x.id) : Infinity),
    shop: (x) => (x.shop_name || '').toLowerCase(),
    label: (x) => (x.labels?.length ? labelPos(x.labels[0]) : 9999),
  }[sort] || ((x) => -x.library_order);
  rows.sort((a, b) => (key(a) > key(b) ? 1 : key(a) < key(b) ? -1 : 0) * dir);
  // Like the backend: an avatar whose name contains every search word goes first and is flagged.
  const words = terms.filter((t) => !t.key && !t.neg).map((t) => t.val);
  if (words.join(' ').length >= 2) {
    const hit = (x) => x.is_avatar && words.every((w) => [x.name, x.name_en, x.short_name, x.display_name].some((n) => (n || '').toLowerCase().includes(w)));
    rows = [...rows.filter(hit).map((x) => ({ ...x, pinned: true })), ...rows.filter((x) => !hit(x))];
  }
  return { total: rows.length, items: rows };
}

/* ---------------- state ---------------- */
const IS_ONBOARDING = P.get('onboarding') === '1';
const settings = {
  has_cookie: !IS_ONBOARDING && P.get('nologin') !== '1',
  cookie_hint: (!IS_ONBOARDING && P.get('nologin') !== '1') ? '\u2026a1b2' : null,
  logged_in: (!IS_ONBOARDING && P.get('nologin') !== '1') ? true : null,
  auto_download: IS_ONBOARDING ? 'all' : 'new_items', max_downloads: 3,
  sync_on_start: !IS_ONBOARDING, sync_interval_hours: IS_ONBOARDING ? 0 : 6,
  translate: { enabled: !IS_ONBOARDING, provider: 'google', target_lang: 'EN', deepl_key_set: false, langbly_key_set: false, local_quality: 'balanced', local_gpu: true },
  adult_keywords: ['R18', 'NSFW', 'adult'], check_updates: true, onboarding_done: !IS_ONBOARDING,
  data_dir: 'C:\\BoothManager\\database', assets_dir: 'C:\\BoothManager\\Assets', port: 4170,
};
const sync = { running: false, phase: 'idle', message: '', done: 0, total: 0, last_finished: now() - 7200, last_error: null };
// Translation: a fake run that works off `trMissing` over a few seconds.
const tr = { running: false, phase: '', done: 0, total: 0, failed: 0, waiting: null, last_finished: now() - 3600, last_count: 42, last_error: null };
const trMissing = { names: 3, names_redo: 0, descriptions: 5, descriptions_redo: 0, redo_descriptions_texts: 0, redo_descriptions_chars: 0 };
// What a re-translate of descriptions would send: the translated ones (none until a run finished).
// The local provider's tiers (GET /api/translate -> local); nothing is downloaded in the mock until a delete resets it.
let localDownloaded = { runtime: true, fast: true };
const localInfo = () => {
  const tiers = [
    { id: 'fast', label: 'Fast', note: 'Small and quick.', size: 1350000000 },
    { id: 'balanced', label: 'Balanced', note: 'Better descriptions.', size: 1910000000 },
    { id: 'best', label: 'Best', note: 'The most natural translations.', size: 5150000000 },
  ].map((t) => ({ ...t, downloaded: !!localDownloaded[t.id] }));
  const disk = tiers.filter((t) => t.downloaded).reduce((a, t) => a + t.size, localDownloaded.runtime ? 72000000 : 0);
  return { tiers, runtime_size: 30733061, runtime_downloaded: !!localDownloaded.runtime, disk_bytes: disk };
};
const redoDescEstimate = () => trMissing.descriptions_redo ? { redo_descriptions_texts: 0, redo_descriptions_chars: 0 } : { redo_descriptions_texts: 12, redo_descriptions_chars: 18450 };
function startTranslate() {
  if (tr.running) return;
  const total = trMissing.names + trMissing.names_redo + trMissing.descriptions + trMissing.descriptions_redo;
  if (!total) return;
  Object.assign(tr, { running: true, phase: 'names', done: 0, total, failed: 0, last_error: null });
  pushStatus();
  const tick = setInterval(() => {
    tr.done = Math.min(tr.total, tr.done + Math.max(1, Math.ceil(tr.total / 12)));
    tr.phase = tr.done > trMissing.names + trMissing.names_redo ? 'descriptions' : 'names';
    if (tr.done >= tr.total) {
      clearInterval(tick);
      Object.assign(tr, { running: false, phase: '', last_finished: now(), last_count: tr.total });
      Object.assign(trMissing, { names: 0, names_redo: 0, descriptions: 0, descriptions_redo: 0 });
      emit('item', { id: '*' });
    }
    pushStatus();
  }, 400);
}
let paused = false;
const updateState = { checking: false, available: false, tag: null, prerelease: false, published_at: null, url: null, notes: null, checked_at: now() - 600, last_error: null };
const allDls = () => [...dls.entries()].flatMap(([id, l]) => l.map((d) => ({ d, it: itemById(id) }))).filter((x) => x.it);
function status() {
  const a = allDls();
  const visible = items.filter((x) => !x.hidden);
  return {
    version: '0.1.0-mock', instance_id: 'mock-instance', logged_in: settings.logged_in, has_cookie: settings.has_cookie, onboarding_done: settings.onboarding_done,
    sync: { ...sync }, translate: { ...tr }, update: { ...updateState },
    downloads: { active: a.filter((x) => x.d.state === 'downloading').length, queued: a.filter((x) => x.d.state === 'queued').length, failed: a.filter((x) => x.d.state === 'failed').length, speed_bps: speedTotal(), paused },
    counts: {
      items: visible.length,
      updates: visible.filter((x) => x._hasUpdate).length,
      not_downloaded: visible.filter((x) => ['none', 'partial'].includes(dlState(x))).length,
      hidden: items.filter((x) => x.hidden).length,
    },
  };
}
const speeds = new Map();
const speedTotal = () => [...speeds.values()].reduce((s, v) => s + v, 0);
const dlRow = ({ d, it }) => ({ ...dlOut(d), item_id: it.id, item_name: it.name, item_name_en: it.name_en, item_display_name: it.display_name || null, thumb_url: it.thumb_url, speed_bps: speeds.get(d.id) || 0 });

/* ---------------- SSE ---------------- */
const bus = new Set();
function emit(type, data) {
  const ev = { type, data: JSON.stringify(data) };
  for (const es of bus) es._fire(type, ev);
}
class FakeEventSource {
  constructor(url) {
    this.url = url; this.readyState = 0; this._l = {};
    bus.add(this);
    setTimeout(() => { if (this.readyState === 0) { this.readyState = 1; this._fire('open', { type: 'open' }); } }, 80);
  }
  addEventListener(t, f) { (this._l[t] ||= []).push(f); }
  removeEventListener(t, f) { this._l[t] = (this._l[t] || []).filter((x) => x !== f); }
  _fire(t, ev) { for (const f of this._l[t] || []) f(ev); const h = this['on' + t]; if (typeof h === 'function') h(ev); }
  close() { this.readyState = 2; bus.delete(this); }
}
FakeEventSource.CONNECTING = 0; FakeEventSource.OPEN = 1; FakeEventSource.CLOSED = 2;
window.EventSource = FakeEventSource;

const pushStatus = () => emit('status', status());
function startNext() {
  if (paused) return;
  const a = allDls();
  let active = a.filter((x) => x.d.state === 'downloading').length;
  for (const x of a) {
    if (active >= settings.max_downloads) break;
    if (x.d.state === 'queued') { x.d.state = 'downloading'; active++; emit('item', { id: x.it.id }); }
  }
}
const dlTimer = setInterval(() => {
  let any = false;
  for (const { d, it } of allDls()) {
    if (d.state !== 'downloading' || paused) { speeds.delete(d.id); continue; }
    any = true;
    const sp = range(3, 14) * 1024 * 1024;
    speeds.set(d.id, sp);
    d.bytes_done = Math.min(d.size, d.bytes_done + sp / 2);
    if (d.bytes_done >= d.size) {
      d.state = 'done'; d.downloaded_at = now(); d.url = `/media/${it.id}/Binary/${encodeURIComponent(d.filename)}`; d.is_new = false;
      speeds.delete(d.id);
      emit('download', { id: d.id, item_id: it.id, state: 'done', bytes_done: d.size, size: d.size, filename: d.filename, error: null, speed_bps: 0 });
      emit('item', { id: it.id });
      emit('toast', { level: 'success', message: `Downloaded ${d.filename}` });
      startNext();
    } else emit('download', { id: d.id, item_id: it.id, state: 'downloading', bytes_done: d.bytes_done, size: d.size, filename: d.filename, error: null, speed_bps: sp });
  }
  startNext();
  if (any) pushStatus();
}, 500);

// fake sync
let syncTimer = null;
function startSync() {
  if (sync.running) return false;
  Object.assign(sync, { running: true, phase: 'library', message: 'Reading library pages', done: 0, total: 0, last_error: null });
  const phases = [['library', 'Reading library pages', 15], ['metadata', 'Fetching item details', 60], ['images', 'Downloading images', 60], ['scan', 'Scanning files', 20], ['relations', 'Linking items', 0]];
  let pi = 0, step = 0;
  pushStatus();
  syncTimer = setInterval(() => {
    const [ph, msg, total] = phases[pi];
    sync.phase = ph; sync.message = msg; sync.total = total; sync.done = Math.min(total, step * Math.max(1, Math.ceil(total / 8)));
    step++;
    if (step > 9) { pi++; step = 0; }
    if (pi >= phases.length) { stopSync(false); return; }
    pushStatus();
  }, 450);
  return true;
}
function stopSync(cancelled) {
  clearInterval(syncTimer);
  Object.assign(sync, { running: false, phase: 'idle', message: '', done: 0, total: 0, last_finished: now() });
  pushStatus();
  emit('toast', { level: cancelled ? 'warn' : 'success', message: cancelled ? 'Sync cancelled.' : 'Sync finished.' });
  emit('item', { id: '*' });
}

/* ---------------- routes ---------------- */
const json = (data, status = 200) => new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
const err = (msg, status = 400) => json({ error: msg }, status);
const findDl = (id) => { for (const [iid, l] of dls) { const d = l.find((x) => String(x.id) === String(id)); if (d) return { d, it: itemById(iid) }; } return null; };

async function route(method, path, p, body) {
  let m;
  if (method === 'GET' && path === '/api/status') return json(status());
  if (method === 'GET' && path === '/api/labels') return json({ labels: labelsOut(), palette: LABEL_PALETTE });
  if (method === 'POST' && path === '/api/labels') {
    const name = String(body.name || '').trim().replace(/\s+/g, ' ');
    if (!name) return err('Label name cannot be empty.');
    if (labels.some((l) => l.name.toLowerCase() === name.toLowerCase())) return err('A label with that name already exists.');
    const lbl = { id: nextLabelId++, name, color: body.color || LABEL_PALETTE[labels.length % LABEL_PALETTE.length], position: labels.length };
    labels.push(lbl);
    if (Array.isArray(body.items)) {
      for (const iid of body.items) { const it = itemById(iid); if (it) it.labels = sortItemLabels([...it.labels, lbl.id]); }
    }
    const out = labelsOut();
    emit('labels', { labels: out });
    return json({ label: out.find((x) => x.id === lbl.id), labels: out });
  }
  if (method === 'POST' && path === '/api/labels/assign') {
    const ids = Array.isArray(body.items) ? body.items : [];
    const toAdd = Array.isArray(body.add) ? body.add.map(Number) : [];
    const toRem = new Set(Array.isArray(body.remove) ? body.remove.map(Number) : []);
    for (const iid of ids) {
      const it = itemById(iid);
      if (!it) continue;
      it.labels = sortItemLabels([...(it.labels || []).filter((x) => !toRem.has(x)), ...toAdd]);
    }
    const out = labelsOut();
    emit('labels', { labels: out });
    return json({ ok: true, labels: out });
  }
  if (method === 'POST' && path === '/api/labels/reorder') {
    const order = Array.isArray(body.ids) ? body.ids.map(Number) : [];
    const byId = new Map(labels.map((l) => [l.id, l]));
    const next = order.map((id) => byId.get(id)).filter(Boolean);
    for (const l of labels) if (!next.includes(l)) next.push(l);
    labels.splice(0, labels.length, ...next);
    const out = labelsOut();
    emit('labels', { labels: out });
    return json({ labels: out });
  }
  if ((m = path.match(/^\/api\/labels\/(\d+)$/)) && method === 'POST') {
    const lbl = labels.find((l) => l.id === Number(m[1]));
    if (!lbl) return err('Label not found', 404);
    if (body.name !== undefined) {
      const name = String(body.name).trim().replace(/\s+/g, ' ');
      if (!name) return err('Label name cannot be empty.');
      if (labels.some((l) => l.id !== lbl.id && l.name.toLowerCase() === name.toLowerCase())) return err('A label with that name already exists.');
      lbl.name = name;
    }
    if (body.color) lbl.color = String(body.color);
    const out = labelsOut();
    emit('labels', { labels: out });
    return json({ label: out.find((x) => x.id === lbl.id), labels: out });
  }
  if ((m = path.match(/^\/api\/labels\/(\d+)\/delete$/)) && method === 'POST') {
    const lid = Number(m[1]);
    const idx = labels.findIndex((l) => l.id === lid);
    if (idx < 0) return err('Label not found', 404);
    labels.splice(idx, 1);
    for (const it of items) it.labels = (it.labels || []).filter((x) => x !== lid);
    const out = labelsOut();
    emit('labels', { labels: out });
    return json({ labels: out });
  }
  if (method === 'GET' && path === '/api/items') return json(listItems(p));
  if (method === 'POST' && path === '/api/items/add') {
    const mId = String(body.url || '').match(/(\d{4,})/);
    const id = mId ? mId[1] : String(6000000 + items.length);
    const existing = itemById(id);
    if (existing) return json({ ...detail(existing), existing: true, queued: 0 });
    const it = {
      id, booth_id: Number(id), source: 'library', name: `Booth Item #${id}`, name_en: `Booth Item #${id}`,
      display_name: null, shop_name: 'Atelier Mochi', shop_name_en: null, thumb_url: svgArt(items.length + 1, `#${id}`),
      accent: hslHex((items.length * 47) % 360, 80, 60), is_avatar: false, is_adult: false, price: '1,200 JPY',
      wish_count: 42, published_at: new Date().toISOString().slice(0, 10), added_at: now(), library_order: 0,
      favorite: false, hidden: false, delisted: false, folder_missing: false, labels: [],
      description: 'Added in mock mode.', description_en: null, url: `https://booth.pm/en/items/${id}`, shop_url: null,
      category: '3D Clothing', tags: ['VRChat'], images: [svgArt(items.length + 1, `#${id}`)],
      vrc_avatar: null, vrc_world: null, features: {}, note: '', aliases: [], folder: `Assets/${id}`, rels: new Set(),
    };
    items.unshift(it);
    dls.set(id, [makeDl(id, 0, 'available')]);
    emit('item', { id: '*' }); pushStatus();
    return json({ ...detail(it), existing: false, queued: 0 });
  }
  if ((m = path.match(/^\/api\/items\/([^/]+)$/))) {
    const it = itemById(decodeURIComponent(m[1]));
    if (!it) return err('Item not found', 404);
    if (method === 'POST') {
      if ('favorite' in body) it.favorite = !!body.favorite;
      if ('hidden' in body) { it.hidden = !!body.hidden; pushStatus(); }
      if ('display_name' in body) it.display_name = body.display_name ? String(body.display_name).trim() || null : null;
      if ('note' in body) it.note = String(body.note);
      if (Array.isArray(body.aliases)) it.aliases = body.aliases.map(String);
      if (body.dismiss_update) { it._hasUpdate = false; (dls.get(it.id) || []).forEach((d) => { d.is_new = false; }); }
    }
    return json(detail(it));
  }
  if ((m = path.match(/^\/api\/items\/([^/]+)\/(download|refresh|open|relations|remove|scan|upload)$/)) && method === 'POST') {
    const it = itemById(decodeURIComponent(m[1]));
    if (!it) return err('Item not found', 404);
    if (m[2] === 'remove') {
      const idx = items.indexOf(it);
      if (idx >= 0) items.splice(idx, 1);
      dls.delete(it.id);
      for (const other of items) other.rels.delete(it.id);
      emit('item', { id: '*' }); pushStatus();
      return json({ ok: true });
    }
    if (m[2] === 'scan') { emit('item', { id: it.id }); return json({ ok: true }); }
    if (m[2] === 'upload') return json({ ok: true, name: p.get('name') || 'file.bin' });
    if (m[2] === 'download') {
      const ids = Array.isArray(body.ids) ? body.ids : null;
      let n = 0;
      for (const d of dls.get(it.id) || []) if ((d.state === 'available' || d.state === 'failed') && (!ids || ids.includes(d.id))) { d.state = 'queued'; d.error = null; d.bytes_done = 0; n++; }
      startNext(); emit('item', { id: it.id }); pushStatus();
      return json({ queued: n });
    }
    if (m[2] === 'relations') {
      const t = itemById(body.target);
      if (!t || t.id === it.id) return err('No such item to link: ' + body.target, 404);
      if (body.action === 'add') { it.rels.add(t.id); t.rels.add(it.id); } else { it.rels.delete(t.id); t.rels.delete(it.id); }
      return json(detail(it));
    }
    if (m[2] === 'refresh') setTimeout(() => emit('item', { id: it.id }), 800);
    return json({ ok: true });
  }
  if ((m = path.match(/^\/api\/downloadables\/(\d+)\/(download|cancel|ignore|unignore|reveal|delete)$/)) && method === 'POST') {
    const f = findDl(m[1]);
    if (!f) return err('Download not found', 404);
    const { d, it } = f;
    switch (m[2]) {
      case 'download': d.state = 'queued'; d.error = null; d.bytes_done = 0; break;
      case 'cancel': d.state = 'available'; d.bytes_done = 0; speeds.delete(d.id); break;
      case 'ignore': d.state = 'ignored'; break;
      case 'unignore': d.state = 'available'; break;
      case 'delete': d.state = 'available'; d.bytes_done = 0; d.url = null; d.downloaded_at = null; break;
      default: break;
    }
    startNext(); emit('item', { id: it.id }); pushStatus();
    return json(dlOut(d));
  }
  if (method === 'GET' && path === '/api/shops/lookup') {
    // Exact shop name (or translation) first, else the only shop containing the text. No icons in the mock.
    const q = (p.get('name') || '').trim().toLowerCase();
    const names = [...new Set(items.map((x) => x.shop_name))];
    const en = (n) => items.find((x) => x.shop_name === n)?.shop_name_en;
    let hit = q && names.find((n) => n.toLowerCase() === q || en(n)?.toLowerCase() === q);
    if (!hit && q) { const some = names.filter((n) => (n + ' ' + (en(n) || '')).toLowerCase().includes(q)); if (some.length === 1) hit = some[0]; }
    return json(hit ? { name: hit, name_en: en(hit) || null, icon: null, items: items.filter((x) => x.shop_name === hit).length } : null);
  }
  if (method === 'GET' && path === '/api/facets') {
    const c = (list) => Object.entries(list.reduce((o, k) => ((o[k] = (o[k] || 0) + 1), o), {})).map(([name, count]) => ({ name, count })).sort((a, b) => b.count - a.count);
    return json({ shops: c(items.map((x) => x.shop_name)), tags: c(items.flatMap((x) => x.tags)) });
  }
  if (method === 'GET' && path === '/api/stats') {
    const c = (list) => Object.entries(list.reduce((o, k) => ((o[k] = (o[k] || 0) + 1), o), {})).map(([name, count]) => ({ name, count })).sort((a, b) => b.count - a.count).slice(0, 10);
    const all = allDls();
    const enShop = (n) => items.find((x) => x.shop_name === n)?.shop_name_en || null;
    return json({
      items: items.length, avatars: items.filter((x) => x.is_avatar).length, assets: items.filter((x) => !x.is_avatar).length, custom: items.filter((x) => x.source === 'custom').length,
      total_bytes: all.filter((x) => x.d.state === 'done').reduce((s, x) => s + x.d.size, 0), image_bytes: 48 * 1024 * 1024 + items.length * 90000,
      file_count: all.length, downloaded_files: all.filter((x) => x.d.state === 'done').length,
      spent: { JPY: items.reduce((s, x) => s + (parseInt((x.price || '0').replace(/\D/g, ''), 10) || 0), 0) }, shops: new Set(items.map((x) => x.shop_name)).size,
      top_shops: c(items.map((x) => x.shop_name)).map((x) => ({ ...x, name_en: enShop(x.name), icon: null })), top_tags: c(items.flatMap((x) => x.tags)), oldest_purchase_order: items.length ? items.length - 1 : null,
    });
  }
  if (method === 'GET' && path === '/api/downloads') {
    const a = allDls();
    const by = (s) => a.filter((x) => x.d.state === s).map(dlRow);
    return json({ paused, active: by('downloading'), queued: by('queued'), failed: by('failed'), recent: a.filter((x) => x.d.state === 'done' && x.d.downloaded_at).sort((p1, p2) => p2.d.downloaded_at - p1.d.downloaded_at).slice(0, 50).map(dlRow) });
  }
  if (method === 'POST' && path.startsWith('/api/downloads/')) {
    const act = path.slice('/api/downloads/'.length);
    const a = allDls();
    if (act === 'pause') paused = true;
    else if (act === 'resume') { paused = false; startNext(); }
    else if (act === 'retry-failed') a.filter((x) => x.d.state === 'failed').forEach((x) => { x.d.state = 'queued'; x.d.error = null; x.d.bytes_done = 0; });
    else if (act === 'cancel-all') a.filter((x) => ['queued', 'downloading'].includes(x.d.state)).forEach((x) => { x.d.state = 'available'; x.d.bytes_done = 0; speeds.delete(x.d.id); });
    else if (act === 'all') {
      const av = a.filter((x) => x.d.state === 'available');
      av.forEach((x) => { x.d.state = 'queued'; });
      startNext(); pushStatus(); emit('item', { id: '*' });
      return json({ queued: av.length });
    } else return err('Unknown action', 404);
    startNext(); pushStatus(); emit('item', { id: '*' });
    return json({ ok: true });
  }
  if (method === 'POST' && path === '/api/sync') return json({ started: startSync() });
  if (method === 'POST' && path === '/api/sync/cancel') { if (sync.running) stopSync(true); return json({ ok: true }); }
  if (method === 'GET' && path === '/api/translate') {
    return json({ enabled: settings.translate.enabled, provider: settings.translate.provider, status: { ...tr }, missing: { ...trMissing, ...redoDescEstimate() }, local: localInfo() });
  }
  if (method === 'POST' && path === '/api/translate/local/delete') {
    if (tr.running) return err('Wait until the translation run is finished.');
    localDownloaded = {};
    return json({ ok: true });
  }
  if (method === 'POST' && path === '/api/translate/redo-descriptions') {
    if (!settings.translate.enabled) return err('Turn translation on first.');
    trMissing.descriptions_redo = redoDescEstimate().redo_descriptions_texts;
    const descriptions = trMissing.descriptions + trMissing.descriptions_redo;
    startTranslate();
    return json({ ok: true, descriptions });
  }
  if (method === 'POST' && (path === '/api/translate/start' || path === '/api/translate/redo-names')) {
    if (!settings.translate.enabled) return err('Turn translation on first.');
    if (path.endsWith('redo-names')) trMissing.names_redo = items.filter((x) => x.name_en).length;
    const names = trMissing.names + trMissing.names_redo;
    startTranslate();
    return json(path.endsWith('redo-names') ? { ok: true, names } : { ok: true });
  }
  if (method === 'GET' && path === '/api/settings') return json(settings);
  if (method === 'POST' && path === '/api/settings') {
    const { deepl_key, langbly_key, translate, ...rest } = body;
    for (const k of ['auto_download', 'max_downloads', 'sync_on_start', 'sync_interval_hours', 'adult_keywords', 'check_updates', 'onboarding_done']) if (k in rest) settings[k] = rest[k];
    if (translate) Object.assign(settings.translate, translate);
    if (deepl_key !== undefined) settings.translate.deepl_key_set = !!deepl_key;
    if (langbly_key !== undefined) settings.translate.langbly_key_set = !!langbly_key;
    pushStatus();
    return json(settings);
  }
  if (method === 'POST' && path === '/api/login') {
    await delay(700);
    const c = String(body.cookie || '').trim();
    if (c.length < 12) return json({ ok: false, logged_in: false, error: 'Booth rejected this cookie (mock: use 12+ characters).' });
    Object.assign(settings, { has_cookie: true, cookie_hint: '\u2026' + c.slice(-4), logged_in: true });
    pushStatus();
    emit('toast', { level: 'success', message: 'Connected to BOOTH' });
    return json({ ok: true, logged_in: true });
  }
  if (method === 'POST' && path === '/api/logout') {
    Object.assign(settings, { has_cookie: false, cookie_hint: null, logged_in: null });
    pushStatus();
    return json({ ok: true });
  }
  if (method === 'POST' && path === '/api/custom') {
    const id = 'custom_' + Date.now();
    const it = {
      id, booth_id: null, source: 'custom', name: String(body.name || 'Custom item'), name_en: null, display_name: null,
      shop_name: String(body.author || ''), shop_name_en: null, thumb_url: svgArt(items.length + 1, String(body.name || 'Custom').slice(0, 12)),
      accent: hslHex((items.length * 47) % 360, 80, 60), is_avatar: !!body.is_avatar, is_adult: !!body.is_adult,
      price: String(body.price || ''), wish_count: null, published_at: new Date().toISOString().slice(0, 10),
      added_at: now(), library_order: 0, favorite: false, hidden: false, delisted: false, folder_missing: false, labels: [],
      description: String(body.description || ''), description_en: null, url: String(body.url || ''), shop_url: String(body.shop_url || ''),
      category: body.is_avatar ? '3D Characters' : '3D Clothing', tags: Array.isArray(body.tags) ? body.tags.map(String) : [],
      images: [svgArt(items.length + 1, String(body.name || 'Custom').slice(0, 12))],
      vrc_avatar: null, vrc_world: null, features: {}, note: '', aliases: [], folder: `Assets/${id}`, rels: new Set(),
    };
    items.unshift(it);
    dls.set(id, []);
    emit('item', { id: '*' }); pushStatus();
    return json(detail(it));
  }
  if (method === 'POST' && path === '/api/custom/fetch') {
    return json({ existing: false, store_name: 'Gumroad', name: 'Mock External Item', author: 'Mock Creator', description: 'Fetched from mock store.', tags: ['VRChat'], images: [svgArt(99, 'External')], url: String(body.url || '') });
  }
  if ((m = path.match(/^\/api\/custom\/([^/]+)$/)) && method === 'POST') {
    const it = itemById(decodeURIComponent(m[1]));
    if (!it) return err('Item not found', 404);
    Object.assign(it, {
      name: String(body.name || it.name), shop_name: String(body.author ?? it.shop_name),
      description: String(body.description ?? it.description), tags: Array.isArray(body.tags) ? body.tags.map(String) : it.tags,
      is_avatar: 'is_avatar' in body ? !!body.is_avatar : it.is_avatar, is_adult: 'is_adult' in body ? !!body.is_adult : it.is_adult,
      url: String(body.url ?? it.url), price: String(body.price ?? it.price),
    });
    emit('item', { id: it.id });
    return json(detail(it));
  }
  if ((m = path.match(/^\/api\/custom\/([^/]+)\/(remove-file|fetch-image)$/)) && method === 'POST') {
    return json({ ok: true, name: `image${body.index || 1}.png` });
  }
  if (method === 'POST' && path === '/api/pick-folder') return json({ path: 'C:\\BoothManager\\MockImport' });
  if (method === 'POST' && path === '/api/import/inspect') return json({ ok: true, folder: String(body.path || 'C:\\BoothManager\\MockImport'), folders: 3, zips: 1, existing: 0 });
  if (method === 'POST' && path === '/api/import') return json({ ok: true, started: true });
  if (method === 'POST' && path === '/api/update/check') {
    updateState.checked_at = now();
    pushStatus();
    return json({ ...updateState });
  }
  if (method === 'POST' && path === '/api/quit') return json({ ok: true });
  if (method === 'POST' && path === '/api/window/focus') return json({ ok: true });
  return err('Not found: ' + method + ' ' + path, 404);
}

const realFetch = window.fetch.bind(window);
window.fetch = async (input, init = {}) => {
  const url = new URL(typeof input === 'string' ? input : input.url, location.href);
  if (!url.pathname.startsWith('/api/')) return realFetch(input, init);
  const method = (init.method || (input instanceof Request ? input.method : 'GET') || 'GET').toUpperCase();
  const abort = () => new DOMException('Aborted', 'AbortError');
  if (init.signal?.aborted) throw abort();
  await delay(30 + rnd() * 90);
  if (init.signal?.aborted) throw abort();
  const hdrs = new Headers(init.headers || (input instanceof Request ? input.headers : undefined));
  if (method !== 'GET' && hdrs.get('x-bm') !== '1') return err('Missing X-BM header', 403);
  let body = {};
  if (init.body) { try { body = JSON.parse(init.body); } catch { return err('Bad JSON'); } }
  try { return await route(method, url.pathname, url.searchParams, body); }
  catch (e) { return err('Mock backend error: ' + e.message, 500); }
};

window.__mock = { items, dls, dropSSE() { for (const es of [...bus]) { es.readyState = 2; bus.delete(es); es._fire('error', { type: 'error' }); } }, stop() { clearInterval(dlTimer); clearInterval(syncTimer); }, emit };
console.info('[BoothManager] mock backend active (?mock=1). Try __mock.dropSSE() to simulate a disconnect.');
