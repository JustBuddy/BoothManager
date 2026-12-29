// Pure DOM builders, icons, formatters, URL hygiene, and reusable micro-widgets.
export const URLQ = new URLSearchParams(location.search);
export const IS_MOCK = URLQ.get('mock') === '1';

/* ============================================================ utils */
export const $ = (s, r = document) => r.querySelector(s);
export const NS = 'http://www.w3.org/2000/svg';

export function add(el, kids) {
  for (const c of kids.flat(Infinity)) {
    if (c == null || c === false) continue;
    el.append(c.nodeType ? c : String(c));
  }
}
/** replaceChildren that skips null/false children (plain replaceChildren renders them as "null"). */
export function fill(el, ...kids) {
  el.replaceChildren();
  add(el, kids);
  return el;
}
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  let value;
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v == null || v === false) continue;
      if (k === 'class') el.className = v;
      else if (k === 'text') el.textContent = v;
      else if (k === 'value') value = v;
      else if (k === 'checked' || k === 'disabled' || k === 'selected') el[k] = !!v;
      else if (k === 'dataset') Object.assign(el.dataset, v);
      else if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
      else if (v === true) el.setAttribute(k, '');
      else el.setAttribute(k, v);
    }
  }
  add(el, kids);
  if (value !== undefined) el.value = value;
  return el;
}

export const ICONS = {
  search: 'M11 4a7 7 0 1 0 0 14a7 7 0 0 0 0-14z M20 20l-4-4',
  history: 'M3 12a9 9 0 1 0 2.6-6.4L3 8 M3 3v5h5 M12 7v5l3 2',
  sync: 'M21 12a9 9 0 0 1-15.5 6.2L3 16 M3 12a9 9 0 0 1 15.5-6.2L21 8 M21 3v5h-5 M3 21v-5h5',
  download: 'M12 3v12 M7 10l5 5 5-5 M5 21h14',
  settings: 'M4 7h9 M17 7h3 M4 17h3 M11 17h9 M15 4v6 M9 14v6',
  star: 'M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2L12 17.2l-5.6 3 1.1-6.2L3 9.6l6.2-.9z',
  heart: 'M12 20.4l-1.4-1.3C5.4 14.4 2 11.3 2 7.6 2 4.6 4.4 2.4 7.3 2.4c1.7 0 3.4.8 4.7 2.2 1.3-1.4 3-2.2 4.7-2.2 2.9 0 5.3 2.2 5.3 5.2 0 3.7-3.4 6.8-8.6 11.5z',
  x: 'M6 6l12 12 M18 6L6 18',
  chevL: 'M15 5l-7 7 7 7',
  chevR: 'M9 5l7 7-7 7',
  chevD: 'M6 9l6 6 6-6',
  folder: 'M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  trash: 'M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v6 M14 11v6',
  help: 'M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18z M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1 1-1 1.7 M12 17h.01',
  pause: 'M8 5v14 M16 5v14',
  play: 'M7 4l13 8-13 8z',
  external: 'M14 4h6v6 M20 4l-9 9 M18 14v5H5V6h5',
  check: 'M5 12l5 5 9-10',
  image: 'M4 5h16v14H4z M4 16l5-5 4 4 3-3 4 4 M9 9h.01',
  retry: 'M4 4v6h6 M4.5 15a8 8 0 1 0 2-8L4 10',
  arrow: 'M12 5v14 M6 13l6 6 6-6',
  eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z M12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6z',
  eyeOff: 'M3 3l18 18 M10.6 10.6a2 2 0 0 0 2.8 2.8 M9.9 5.1A10.4 10.4 0 0 1 12 5c6 0 10 7 10 7a17 17 0 0 1-3.3 4.3 M6.6 6.6A17 17 0 0 0 2 12s4 7 10 7a10.4 10.4 0 0 0 5.4-1.6',
  alert: 'M12 3l10 18H2z M12 10v5 M12 18h.01',
  plus: 'M12 5v14 M5 12h14',
  link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1 M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
  unlink: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7 M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7 M4 4l16 16',
  copy: 'M9 9h11v11H9z M5 15H4V4h11v1',
  filter: 'M3 5h18 M6 12h12 M10 19h4',
  shop: 'M4 9l1.5-5h13L20 9 M4 9v11h16V9 M4 9h16 M9 20v-6h6v6',
  tag: 'M3 12V3h9l9 9-9 9z M7.5 7.5h.01',
  open: 'M4 4h16v16H4z M4 9h16',
  edit: 'M4 20h4L19 9l-4-4L4 16z M14 6l4 4',
  minus: 'M5 12h14',
  grid: 'M4 4h7v7H4z M13 4h7v7h-7z M4 13h7v7H4z M13 13h7v7h-7z',
};
export function icon(name, cls) {
  const s = document.createElementNS(NS, 'svg');
  s.setAttribute('viewBox', '0 0 24 24');
  s.setAttribute('class', 'ic' + (cls ? ' ' + cls : ''));
  s.setAttribute('aria-hidden', 'true');
  const p = document.createElementNS(NS, 'path');
  p.setAttribute('d', ICONS[name] || '');
  s.append(p);
  return s;
}

export const debounce = (fn, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };
export function throttleTrailing(fn, ms) {
  let t = null;
  return (...a) => { if (t) return; t = setTimeout(() => { t = null; fn(...a); }, ms); };
}

export function fmtBytes(n) {
  if (n == null || isNaN(n)) return '-';
  if (n < 1024) return n + ' B';
  const u = ['KB', 'MB', 'GB', 'TB'];
  let i = -1;
  do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
  return (n >= 100 ? n.toFixed(0) : n >= 10 ? n.toFixed(1) : n.toFixed(2)) + ' ' + u[i];
}
export function fmtSpeed(bps) { return bps > 0 ? fmtBytes(bps) + '/s' : ''; }
export function fmtEta(sec) {
  if (!isFinite(sec) || sec <= 0) return '';
  sec = Math.round(sec);
  if (sec < 60) return sec + 's';
  if (sec < 3600) return Math.floor(sec / 60) + 'm ' + (sec % 60) + 's';
  return Math.floor(sec / 3600) + 'h ' + Math.floor((sec % 3600) / 60) + 'm';
}
export function fmtDate(iso) {
  if (!iso) return null;
  const d = new Date(iso);
  return isNaN(d) ? String(iso) : d.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}
export function fmtTime(ts) {
  if (!ts) return '';
  return new Date(ts * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}
export const plural = (n, a, b) => `${n.toLocaleString()} ${n === 1 ? a : b}`;
export const pct = (a, b) => (b > 0 ? Math.max(0, Math.min(100, Math.round((a / b) * 100))) : 0);

// URL hygiene: only http(s) for links; only same-origin paths / http(s) / data:image for images.
export function safeUrl(u) {
  if (!u || typeof u !== 'string') return null;
  try {
    const x = new URL(u, location.href);
    return x.protocol === 'http:' || x.protocol === 'https:' ? x.href : null;
  } catch { return null; }
}
export function imgSrc(u) {
  if (!u || typeof u !== 'string') return null;
  if (/^data:image\/(?:png|jpe?g|webp|gif);/i.test(u)) return u;
  if (IS_MOCK && u.startsWith('data:image/svg+xml,')) return u;
  if (u.startsWith('//')) return null;
  return safeUrl(u) ? u : null;
}
export function extLink(href, children, cls, extra = null) {
  const u = safeUrl(href);
  if (!u) return h('span', { class: cls, ...(extra || {}) }, children);
  return h('a', { href: u, target: '_blank', rel: 'noopener noreferrer', class: cls, ...(extra || {}) }, children);
}
export const validAccent = (c) => (typeof c === 'string' && /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(c) ? c : null);


export const cssStr = (s) => String(s).replace(/[\\"\r\n]/g, (c) => '\\' + c.charCodeAt(0).toString(16) + ' ');
export const ipath = (id) => encodeURIComponent(String(id));
export const quoteVal = (v) => (/[\s"]/.test(v) ? '"' + v.replace(/"/g, '') + '"' : v);

export function bar(done, total, cls) {
  const i = h('i');
  const b = h('div', { class: 'bar' + (cls ? ' ' + cls : '') }, i);
  setBar(b, done, total);
  return b;
}
export function setBar(b, done, total) {
  if (!total) { b.classList.add('indet'); b.firstChild.style.width = ''; }
  else { b.classList.remove('indet'); b.firstChild.style.width = pct(done, total) + '%'; }
}
export function placeholder() { return h('div', { class: 'ph' }, icon('image')); }
// A shop's round icon, or the shop glyph when there is none (or it fails to load).
export function shopIcon(url, cls) {
  const src = imgSrc(url);
  if (!src) return icon('shop', cls + ' ph');
  const img = h('img', { class: cls, src, alt: '', decoding: 'async', draggable: 'false' });
  img.addEventListener('error', () => img.replaceWith(icon('shop', cls + ' ph')), { once: true });
  return img;
}
export function thumbImg(url, cls = 'mini-th') {
  const src = imgSrc(url);
  if (!src) return h('div', { class: cls + ' ph' }, icon('image'));
  const img = h('img', { class: cls, src, alt: '', loading: 'lazy', decoding: 'async', draggable: 'false' });
  img.addEventListener('error', () => img.replaceWith(h('div', { class: cls + ' ph' }, icon('image'))), { once: true });
  return img;
}
export function chipEditor({ values, onChange, placeholder, ariaLabel }) {
  let list = [...values];
  const wrap = h('div', { class: 'chips' });
  const input = h('input', { type: 'text', class: 'chip-in', placeholder, 'aria-label': ariaLabel || placeholder || 'Add value', autocomplete: 'off', spellcheck: 'false' });
  function commit() {
    const v = input.value.trim().replace(/,$/, '').trim();
    input.value = '';
    if (v && !list.includes(v)) { list.push(v); draw(); onChange([...list]); }
  }
  wrap.append(input);
  function draw() {
    for (const c of [...wrap.querySelectorAll('.chip')]) c.remove();
    for (let i = 0; i < list.length; i++) {
      const v = list[i];
      const idx = i;
      input.before(h('span', { class: 'chip' }, h('span', { text: v }),
        h('button', { type: 'button', class: 'chip-x', 'aria-label': 'Remove ' + v,
          onpointerdown: (e) => e.preventDefault(),
          onclick: () => { list.splice(idx, 1); draw(); onChange([...list]); } }, icon('x'))));
    }
  }
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ',') { e.preventDefault(); commit(); }
    else if (e.key === 'Backspace' && !input.value && list.length) { list.pop(); draw(); onChange([...list]); input.focus(); }
    if (e.key !== 'Escape' && e.key !== 'Tab') e.stopPropagation();
  });
  input.addEventListener('blur', commit);
  wrap.addEventListener('click', () => input.focus());
  draw();
  return wrap;
}
