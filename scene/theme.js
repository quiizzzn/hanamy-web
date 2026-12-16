// Общее для панели, всплывающих окон и настроек: поля, темы, фоны, украшения, частицы.
const DEFAULTS = {
  on: 0, edge: 'bottom', shape: 'islands', align: 'center', size: 30, pad: 8, gap: 4, margin: 6, radius: 16, hide: 0,
  fill: 'gradient', c1: '#ff6fa8', c2: '#8a5cff', angle: 90, alpha: 70, image: '',
  border: 1, borderColor: '#ffc2da', glow: 0,
  iconAlpha: 100, fx: 'none', tint: '#ff9cc4', hover: 'zoom', plate: 'none', plateColor: '#ffffff', dot: 'line', dotColor: '#ffffff',
  decor: 'sakura', fall: 'petals', fallCount: 40,
  text: '#ffffff', font: 'system', start: 'clover',
  search: 1, view: 1, tray: 1, lang: 1, sound: 1, seconds: 0, date: 1,
  ownStart: 1, ownCal: 1, ownQuick: 1, winkey: 1,
  panelAlpha: 95, panelDim: 55, panelRadius: 18, panelDecor: 1, cols: 6, startIcon: 38, startH: 720,
  zStart: 80, zCalendar: 80, zQuick: 80, zTray: 80, zLang: 80,
  scene: '', sceneFall: 'petals', sceneCount: 60, sceneClock: 1, sceneDim: 0,
};

const look = o => ({ ...Object.fromEntries(['shape', 'margin', 'radius', 'fill', 'c1', 'c2', 'angle', 'alpha', 'border', 'borderColor', 'glow', 'fx', 'tint', 'plate', 'plateColor', 'dot', 'dotColor', 'decor', 'fall', 'text', 'font', 'start', 'hover', 'panelDim', 'panelRadius', 'iconAlpha'].map(k => [k, DEFAULTS[k]])), ...o });
const THEMES = [
  ['Сакура', look({})],
  ['Зимняя ночь', look({ fill: 'winter', c1: '#20406e', c2: '#86b6e8', alpha: 85, borderColor: '#d8ecff', decor: 'snow', fall: 'snow', start: 'snow', hover: 'jump' })],
  ['Неон', look({ fill: 'color', c1: '#150a2c', c2: '#2a0f4d', alpha: 92, border: 2, borderColor: '#ff3fa4', glow: 1, decor: 'none', fall: 'none', dot: 'bar', dotColor: '#32e6ff', start: 'bolt', hover: 'glow', font: 'mono', panelDim: 30 })],
  ['Осень', look({ fill: 'autumn', c1: '#8a3b1c', c2: '#e09a3c', alpha: 88, borderColor: '#ffd79a', decor: 'leaves', fall: 'leaves', start: 'leaf', dotColor: '#ffd27a', hover: 'tilt' })],
  ['Космос', look({ fill: 'space', c1: '#0b0d26', c2: '#43267a', alpha: 95, borderColor: '#8f86ff', decor: 'stars', fall: 'stars', start: 'moon', dot: 'dot', dotColor: '#bdb4ff', panelDim: 35 })],
  ['Океан', look({ fill: 'waves', c1: '#0d4b73', c2: '#27a6b8', alpha: 90, borderColor: '#a6f0f2', decor: 'none', fall: 'bubbles', start: 'drop', dotColor: '#a6f0f2', radius: 24, hover: 'jump' })],
  ['Лес', look({ fill: 'forest', c1: '#12352c', c2: '#3f7a55', alpha: 92, borderColor: '#a9d8a0', decor: 'none', fall: 'fireflies', start: 'leaf', dot: 'dot', dotColor: '#ffe27a' })],
  ['Ночной город', look({ fill: 'city', c1: '#1c1440', c2: '#c4487f', alpha: 94, borderColor: '#ff9d6b', decor: 'none', fall: 'rain', start: 'bolt', dotColor: '#ffb36b', radius: 8 })],
  ['Котики', look({ fill: 'color', c1: '#ffd9c7', c2: '#ffb7c9', alpha: 92, borderColor: '#c9765f', text: '#5a2b2b', decor: 'cat', fall: 'none', start: 'cat', dot: 'dot', dotColor: '#c9765f', font: 'round', hover: 'jump', panelDim: 0 })],
  ['Валентинка', look({ fill: 'gradient', c1: '#ff4d6d', c2: '#ff9eb5', alpha: 88, borderColor: '#ffe0e8', decor: 'hearts', fall: 'hearts', start: 'heart', radius: 24, font: 'round' })],
  ['Стекло', look({ shape: 'dock', fill: 'color', c1: '#ffffff', c2: '#ffffff', alpha: 22, borderColor: '#ffffff', decor: 'none', fall: 'none', start: 'windows', radius: 20, margin: 10 })],
  ['Чёрное золото', look({ shape: 'bar', fill: 'gradient', c1: '#0e0d0c', c2: '#2a2418', alpha: 96, borderColor: '#d8b25c', decor: 'none', fall: 'none', start: 'windows', fx: 'tint', tint: '#e6c271', dotColor: '#d8b25c', text: '#f0dca8', font: 'serif', radius: 10 })],
  ['Минимал', look({ shape: 'flat', margin: 0, fill: 'color', c1: '#16161a', c2: '#16161a', alpha: 96, border: 0, decor: 'none', fall: 'none', start: 'windows', fx: 'gray', dot: 'line', panelRadius: 12 })],
  ['Сны', look({ shape: 'dock', fill: 'aurora', c1: '#161a3d', c2: '#4ee0b5', alpha: 90, borderColor: '#b7fff0', decor: 'none', fall: 'fireflies', start: 'star', plate: 'circle', plateColor: '#ffffff', radius: 28, margin: 10, size: 28 })],
];

const FONTS = {
  system: '"Segoe UI Variable Text","Segoe UI",sans-serif', round: '"Comic Sans MS","Segoe UI",sans-serif', mono: '"Cascadia Mono",Consolas,monospace',
  serif: 'Georgia,"Times New Roman",serif', script: '"Segoe Script","Segoe Print",cursive', wide: 'Bahnschrift,"Segoe UI",sans-serif',
};

const full = c => ({ ...DEFAULTS, ...(c || {}) });
// Всплывающие окна: ключ масштаба и размер вместе с ним.
const zoomKey = kind => 'z' + kind[0].toUpperCase() + kind.slice(1);
const popupSize = (kind, c) => ({ start: [c.cols * 96 + 60, c.startH], calendar: [380, 800], quick: [380, 620], tray: [280, 320], lang: [310, 420] }[kind].map(v => Math.ceil(v * c[zoomKey(kind)] / 100)));
const strip = c => c.size + 2 * c.pad + 2 * c.margin;
const place = c => [c.on ? 1 : 0, c.edge, strip(c), 48, c.hide ? 1 : 0, c.winkey && c.ownStart ? 1 : 0].join(' ');
const rgba = (hex, a) => { const n = parseInt(hex.slice(1), 16); return `rgb(${n >> 16} ${n >> 8 & 255} ${n & 255} / ${a})`; };
const mix = (a, b, t) => { const p = s => [1, 3, 5].map(i => parseInt(s.slice(i, i + 2), 16)), x = p(a), y = p(b); return '#' + x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, '0')).join(''); };
const light = hex => { const n = parseInt(hex.slice(1), 16); return (n >> 16) * .3 + (n >> 8 & 255) * .59 + (n & 255) * .11 > 150; };

// ---------------------------------------------------------------- фоны-картинки
function rng(seed) { return () => { seed = seed + 0x6D2B79F5 | 0; let t = Math.imul(seed ^ seed >>> 15, 1 | seed); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; }; }
const svg = (w, h, body) => `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMax slice">${body}</svg>`)}")`;
const ridge = (R, w, y, amp, step, color, bottom) => { let d = `M0 ${y}`; for (let x = step; x <= w; x += step) d += ` Q${x - step / 2} ${y - amp * R()} ${x} ${x >= w ? y : y - amp * .3 * R()}`; return `<path d="${d}V${bottom}H0Z" fill="${color}"/>`; };
const SCENES = {
  winter(c) { const R = rng(4); let s = ridge(R, 600, 70, 60, 100, mix(c.c1, c.c2, .55), 100) + ridge(R, 600, 88, 34, 75, mix(c.c2, '#ffffff', .6), 100); for (let i = 0; i < 46; i++) s += `<circle cx="${R() * 600}" cy="${R() * 60}" r="${.5 + R()}" fill="#fff" opacity="${.3 + R() * .6}"/>`; return s; },
  autumn(c) { const R = rng(8); let s = ridge(R, 600, 76, 30, 100, mix(c.c1, c.c2, .35), 100); for (let i = 0; i < 30; i++) { const x = R() * 600, r = 9 + R() * 16; s += `<rect x="${x - 1}" y="${84 - r * .4}" width="2" height="30" fill="${mix(c.c1, '#000000', .4)}"/><circle cx="${x}" cy="${82 - r * .5}" r="${r}" fill="${mix(c.c1, c.c2, .3 + R() * .7)}"/>`; } return s; },
  space(c) { const R = rng(3); let s = `<ellipse cx="420" cy="50" rx="240" ry="50" fill="${c.c2}" opacity=".5"/><circle cx="470" cy="40" r="20" fill="${mix(c.c2, '#ffb27a', .6)}"/><ellipse cx="470" cy="40" rx="36" ry="7" fill="none" stroke="#ffe3c2" stroke-width="2.4" transform="rotate(-18 470 40)"/>`; for (let i = 0; i < 110; i++) s += `<circle cx="${R() * 600}" cy="${R() * 100}" r="${.4 + R() * 1.1}" fill="#fff" opacity="${.3 + R() * .7}"/>`; return s; },
  waves(c) { let s = ''; for (let k = 0; k < 4; k++) { const y = 34 + k * 18; let d = `M-30 ${y}`; for (let x = -30; x < 600; x += 60) d += `q15 -14 30 0t30 0`; s += `<path d="${d}V100H-30Z" transform="translate(${k * 13 % 30} 0)" fill="${mix(c.c2, c.c1, k / 3.4)}" opacity=".85" stroke="#ffffff" stroke-opacity=".45" stroke-width="1.4"/>`; } return s; },
  forest(c) { const R = rng(6); let s = ''; for (const [y, k, n] of [[78, .6, 26], [92, .25, 22]]) for (let i = 0; i < n; i++) { const x = R() * 600, h = 34 + R() * 40, w = h * .3; s += `<path d="M${x} ${y - h}l${w} ${h * .55}h-${w * .4}l${w * .6} ${h * .5}H${x - w * 1.2}l${w * .6} -${h * .5}h-${w * .4}Z" fill="${mix(c.c1, c.c2, k)}"/>`; } return s; },
  city(c) { const R = rng(12); let s = `<circle cx="450" cy="66" r="30" fill="#ffb36b"/>`; for (let x = 0; x < 600;) { const w = 18 + R() * 30, h = 24 + R() * 58; s += `<rect x="${x}" y="${100 - h}" width="${w}" height="${h}" fill="${mix(c.c1, '#000000', .25 + R() * .3)}"/>`; for (let a = x + 4; a < x + w - 5; a += 6) for (let b = 100 - h + 5; b < 96; b += 8) if (R() < .42) s += `<rect x="${a}" y="${b}" width="2.6" height="3.6" fill="${R() < .7 ? '#ffd98a' : '#7be8ff'}"/>`; x += w; } return s; },
  aurora(c) { const R = rng(21); let s = ''; for (let i = 0; i < 5; i++) s += `<path d="M${i * 130 - 40} 100q60 -70 130 -40t130 -50l20 30q-70 10 -110 50t-100 30Z" fill="${mix(c.c2, '#a06bff', i / 5)}" opacity=".4"/>`; for (let i = 0; i < 50; i++) s += `<circle cx="${R() * 600}" cy="${R() * 70}" r=".9" fill="#fff" opacity="${.4 + R() * .6}"/>`; return s; },
};
const cache = {};
function background(c) {
  if (c.fill === 'color') return c.c1;
  const base = `linear-gradient(${c.angle}deg,${c.c1},${c.c2})`;
  if (c.fill === 'image') return c.image ? `url("https://icons.example/${c.image}") 50% 50% / cover` : base;
  if (c.fill === 'sakura') return 'url(wallpaper.jpg) 50% 6% / cover';
  if (!SCENES[c.fill]) return base;
  const key = c.fill + c.c1 + c.c2;
  return `${cache[key] ||= svg(600, 100, SCENES[c.fill](c))} 50% 100% / auto 100% repeat-x, linear-gradient(180deg,${c.c1},${mix(c.c1, c.c2, .7)})`;
}

// ---------------------------------------------------------------- украшения на углах
const petals = (x, y, r, a, b) => { let s = ''; for (let i = 0; i < 5; i++) { const t = (i * 72 - 90) * Math.PI / 180; s += `<circle cx="${(x + Math.cos(t) * r * .58).toFixed(1)}" cy="${(y + Math.sin(t) * r * .58).toFixed(1)}" r="${(r * .46).toFixed(1)}" fill="${a}" stroke="#d96a9a" stroke-width=".8"/>`; } return s + `<circle cx="${x}" cy="${y}" r="${r * .42}" fill="${a}"/><circle cx="${x}" cy="${y}" r="${r * .24}" fill="#e85c92"/><circle cx="${x}" cy="${y}" r="${r * .1}" fill="#ffe9a8"/>`; };
const leaf = (x, y, r, rot, col) => `<path transform="translate(${x} ${y}) rotate(${rot}) scale(${r / 10})" d="M0 -10C7 -6 8 3 0 10C-8 3 -7 -6 0 -10Z M0 -7V13" fill="${col}" stroke="#7a2f12" stroke-width="1"/>`;
const star = (x, y, r, col) => { let d = ''; for (let i = 0; i < 10; i++) { const t = (i * 36 - 90) * Math.PI / 180, q = i % 2 ? r * .45 : r; d += `${i ? 'L' : 'M'}${(x + Math.cos(t) * q).toFixed(1)} ${(y + Math.sin(t) * q).toFixed(1)}`; } return `<path d="${d}Z" fill="${col}" stroke="${col}" stroke-width="1.6" stroke-linejoin="round"/>`; };
const heart = (x, y, r, rot, col) => `<path transform="translate(${x} ${y}) rotate(${rot}) scale(${r / 10})" d="M0 9C-14 -1 -8 -11 0 -4C8 -11 14 -1 0 9Z" fill="${col}" stroke="#fff" stroke-width="1.2"/>`;
// Рисунок 84×40, кромка панели на высоте 26.
const DECOR = {
  sakura: () => petals(18, 25, 8, '#ffb7d0') + petals(66, 25, 6, '#ffd3e2') + petals(52, 19, 8, '#ffc6da') + petals(34, 17, 11, '#ffd9e6') + petals(8, 28, 5, '#ffe6ee') + petals(78, 28, 4, '#ffd3e2'),
  snow: () => `<path d="M0 34C-1 22 8 19 14 22C18 12 32 12 37 20C42 14 54 14 58 21C66 18 80 22 84 29C78 31 74 28 70 31C64 35 62 28 56 30C50 34 46 28 40 31C33 36 28 29 22 33C16 37 8 31 0 34Z" fill="#fff" stroke="#b9d9f5" stroke-width="1.2"/>`,
  leaves: () => leaf(14, 23, 11, -50, '#d9541f') + leaf(62, 23, 10, 65, '#e8a02d') + leaf(47, 19, 12, 20, '#c43d1b') + leaf(31, 19, 12, -18, '#f0b541') + leaf(76, 27, 7, 100, '#d9541f'),
  stars: () => star(16, 22, 8, '#fff2b0') + star(38, 16, 11, '#ffe27a') + star(60, 23, 7, '#cfc8ff') + star(75, 18, 4, '#fff') + star(4, 14, 3, '#fff'),
  hearts: () => heart(14, 22, 8, -18, '#ff8fa8') + heart(36, 17, 12, 6, '#ff3d62') + heart(58, 22, 9, 18, '#ff6f8e') + heart(74, 25, 6, -10, '#ffc0cd'),
  cat: () => `<g stroke="#8a4a3c" stroke-width="1.6" stroke-linejoin="round"><path d="M16 34C14 24 14 16 17 5L28 13Q38 10 48 13L59 5C62 16 62 24 60 34Z" fill="#fff3ea"/><path d="M20 12L25 15L20 19Z M56 12L51 15L56 19Z" fill="#ff9aa8" stroke="none"/></g><g fill="#5a2b2b"><ellipse cx="30" cy="23" rx="2.2" ry="3"/><ellipse cx="46" cy="23" rx="2.2" ry="3"/><path d="M36 27h4l-2 2.4Z"/></g>`,
  lights: () => `<path d="M0 20Q21 38 42 22T84 20" fill="none" stroke="#3c3550" stroke-width="1.6"/>` + [[10, 27, '#ff5f6d'], [26, 31, '#ffd35c'], [42, 23, '#5cf0a5'], [58, 19, '#5cb8ff'], [74, 20, '#d78bff']].map(([x, y, c]) => `<circle cx="${x}" cy="${y + 4}" r="7" fill="${c}" opacity=".3"/><ellipse cx="${x}" cy="${y + 4}" rx="3" ry="4.2" fill="${c}"/>`).join(''),
};
const decorSvg = kind => DECOR[kind] ? `<svg class="decor" width="84" height="40" viewBox="0 0 84 40">${DECOR[kind]()}</svg>` : '';

// ---------------------------------------------------------------- кнопка «Пуск»
const START = {
  windows: '<path d="M3 3h8.4v8.4H3zM12.6 3H21v8.4h-8.4zM3 12.6h8.4V21H3zM12.6 12.6H21V21h-8.4z" fill="#4cc2ff"/>',
  clover: ['0', '90', '180', '270'].map(a => `<path transform="rotate(${a} 12 12)" d="M12 12C6 9.6 6.4 2.6 9.8 2.6C11.3 2.6 12 4 12 4.6C12 4 12.7 2.6 14.2 2.6C17.6 2.6 18 9.6 12 12Z" fill="#ff8fb8" stroke="#d9588c" stroke-width=".7"/>`).join('') + '<circle cx="12" cy="12" r="1.6" fill="#ffd9e6"/>',
  sakura: petals(12, 12, 9.6, '#ffb7d0'),
  cat: '<g stroke="#8a4a3c" stroke-width="1.2" stroke-linejoin="round"><path d="M3.4 14C3 9 3.2 6 4 2.6L8.6 6Q12 5 15.400 6L20 2.600C20.800 6 21 9 20.600 14C20 21 4 21 3.400 14Z" fill="#fff3ea"/></g><g fill="#5a2b2b"><ellipse cx="8.600" cy="12" rx="1.200" ry="1.800"/><ellipse cx="15.400" cy="12" rx="1.200" ry="1.800"/><path d="M11 15h2l-1 1.300Z"/></g>',
  star: star(12, 12.6, 10, '#ffe27a'), heart: heart(12, 12.6, 11, 0, '#ff3d62'),
  moon: '<path d="M15.500 2.500A10 10 0 1 0 21.500 16A8.400 8.400 0 0 1 15.500 2.500Z" fill="#ffe9ad" stroke="#d8b25c" stroke-width=".8"/>',
  leaf: leaf(12, 11, 9, 30, '#ef9a35'), bolt: '<path d="M13.500 1.500L4 13.500h6.500L9 22.500L20 9.500h-7Z" fill="#32e6ff" stroke="#fff" stroke-width=".8" stroke-linejoin="round"/>',
  drop: '<path d="M12 2C17 8.500 19.500 11.500 19.500 15A7.500 7.500 0 0 1 4.500 15C4.500 11.500 7 8.500 12 2Z" fill="#5cd0f0" stroke="#e2fbff" stroke-width="1"/><path d="M8 15a4 4 0 0 0 3 4" fill="none" stroke="#fff" stroke-width="1.500" stroke-linecap="round"/>',
  snow: '<g stroke="#e4f3ff" stroke-width="1.700" stroke-linecap="round">' + [0, 60, 120].map(a => `<path transform="rotate(${a} 12 12)" d="M12 2v20M9 4.500l3 3l3-3M9 19.500l3-3l3 3" fill="none"/>`).join('') + '</g>',
};
const startSvg = kind => `<svg viewBox="0 0 24 24">${START[kind] || START.windows}</svg>`;

// ---------------------------------------------------------------- падающие частицы
const SHAPES = {
  petals: { v: [8, 18], size: [3, 6], draw(g, p) { g.fillStyle = p.k < .5 ? '#ffc4da' : '#ffe2ec'; g.beginPath(); g.ellipse(0, 0, p.s, p.s * .5, 0, 0, 7); g.fill(); } },
  snow: { v: [7, 16], size: [1.2, 3], draw(g, p) { g.fillStyle = '#fff'; g.beginPath(); g.arc(0, 0, p.s, 0, 7); g.fill(); } },
  leaves: { v: [10, 22], size: [4, 7], draw(g, p) { g.fillStyle = ['#d9541f', '#e8a02d', '#c43d1b'][p.k * 3 | 0]; g.beginPath(); g.moveTo(0, -p.s); g.quadraticCurveTo(p.s * .9, 0, 0, p.s); g.quadraticCurveTo(-p.s * .9, 0, 0, -p.s); g.fill(); } },
  stars: { v: [0, 0], size: [1, 2.4], blink: 1, draw(g, p) { g.fillStyle = p.k < .6 ? '#fff' : '#ffe9a0'; g.beginPath(); for (let i = 0; i < 8; i++) { const t = i * Math.PI / 4, r = i % 2 ? p.s * .35 : p.s * 1.5; g.lineTo(Math.cos(t) * r, Math.sin(t) * r); } g.fill(); } },
  hearts: { v: [-16, -7], size: [3, 6], draw(g, p) { g.rotate(-p.a); g.fillStyle = p.k < .5 ? '#ff6f8e' : '#ffc0cd'; const s = p.s / 10; g.scale(s, s); g.beginPath(); g.moveTo(0, 9); g.bezierCurveTo(-14, -1, -8, -11, 0, -4); g.bezierCurveTo(8, -11, 14, -1, 0, 9); g.fill(); } },
  rain: { v: [130, 190], size: [5, 9], still: 1, draw(g, p) { g.rotate(-p.a + .12); g.strokeStyle = '#a9d4ff'; g.lineWidth = 1.2; g.beginPath(); g.moveTo(0, -p.s); g.lineTo(0, p.s); g.stroke(); } },
  bubbles: { v: [-16, -6], size: [2, 5], draw(g, p) { g.strokeStyle = '#d6fbff'; g.lineWidth = 1; g.beginPath(); g.arc(0, 0, p.s, 0, 7); g.stroke(); g.fillStyle = 'rgb(255 255 255 / .16)'; g.fill(); } },
  fireflies: { v: [-3, 3], size: [1.4, 2.4], blink: 1, draw(g, p) { const l = g.createRadialGradient(0, 0, 0, 0, 0, p.s * 4); l.addColorStop(0, '#fff6b0'); l.addColorStop(.25, 'rgb(255 226 110 / .7)'); l.addColorStop(1, 'rgb(255 226 110 / 0)'); g.fillStyle = l; g.beginPath(); g.arc(0, 0, p.s * 4, 0, 7); g.fill(); } },
};
// Держит ровно столько кадров, сколько нужно глазу, и останавливается, когда падать нечему.
class Fall {
  constructor(canvas) { this.cv = canvas; this.g = canvas.getContext('2d'); this.ps = []; }
  set(kind, count) {
    const { clientWidth: w, clientHeight: h } = this.cv, key = [kind, count, w, h].join();
    if (key === this.key) return;
    this.key = key; this.w = w; this.h = h; this.kind = SHAPES[kind];
    const d = devicePixelRatio; this.cv.width = w * d; this.cv.height = h * d;
    clearInterval(this.t); this.t = 0;
    if (!this.kind || !count || !w) return;
    const r = (a, b) => a + Math.random() * (b - a), { v, size } = this.kind;
    this.ps = Array.from({ length: count }, () => ({ x: r(0, w), y: r(0, h), s: r(...size), v: r(...v), a: r(0, 6.3), w: r(-1, 1), p: r(0, 6.3), k: Math.random() }));
    this.t = setInterval(() => this.step(.04), 40);
  }
  step(dt) {
    if (document.hidden) return;
    const { g, w, h, kind } = this, d = devicePixelRatio;
    g.setTransform(d, 0, 0, d, 0, 0); g.clearRect(0, 0, w, h);
    for (const p of this.ps) {
      p.p += dt * 1.4; p.a += p.w * dt; p.y += p.v * dt; if (!kind.still && p.v) p.x -= (6 + 9 * Math.sin(p.p)) * dt;
      if (p.y > h + 8) p.y = -8; if (p.y < -8) p.y = h + 8; if (p.x < -8) p.x = w + 8; if (p.x > w + 8) p.x = -8;
      g.save(); g.globalAlpha = kind.blink ? .15 + .85 * Math.sin(p.p * (1 + p.k)) ** 2 : .9; g.translate(p.x, p.y); g.rotate(p.a); kind.draw(g, p); g.restore();
    }
  }
}

// ---------------------------------------------------------------- связь с программой
const host = window.chrome?.webview;
const say = (...f) => host?.postMessage(f.join('\t'));
const hear = f => host?.addEventListener('message', e => f(e.data));
const h = (tag, cls, html) => { const e = document.createElement(tag); if (cls) e.className = cls; if (html !== undefined) e.innerHTML = html; return e; };
const icon = file => `https://icons.example/${file}`;

// Переменные темы, общие для панели и всплывающих окон.
function vars(c) {
  const s = document.documentElement.style, set = (k, v) => s.setProperty('--' + k, v);
  set('bg', background(c)); set('alpha', c.alpha / 100); set('radius', c.radius + 'px'); set('border', c.border + 'px'); set('line', c.borderColor);
  set('glow', c.glow ? `0 0 6px ${c.borderColor},0 0 14px ${rgba(c.borderColor, .6)}` : '0 0 0 transparent');
  set('text', c.text); set('font', FONTS[c.font] || FONTS.system); set('size', c.size + 'px'); set('pad', c.pad + 'px'); set('gap', c.gap + 'px'); set('margin', c.margin + 'px');
  set('icon-alpha', c.iconAlpha / 100); set('fx', { gray: 'grayscale(1)', tint: 'url(#tint)', mono: 'url(#mono)' }[c.fx] || 'none');
  set('dot', c.dotColor); set('plate', rgba(c.plateColor, .18));
  const dark = !light(c.text);
  set('veil', dark ? `rgb(255 255 255 / ${c.panelDim / 100})` : `rgb(14 10 32 / ${c.panelDim / 100})`);
  set('shade', dark ? 'none' : '0 1px 3px rgb(10 5 30 / .75)'); set('soft', rgba(c.text, .72)); set('tile', rgba(c.text, .1)); set('tile2', rgba(c.text, .2)); set('accent', c.borderColor); set('on-accent', light(c.borderColor) ? '#2a1030' : '#ffffff');
  set('panel-alpha', c.panelAlpha / 100); set('panel-radius', c.panelRadius + 'px');
  let f = document.getElementById('filters');
  if (!f) { f = h('div'); f.id = 'filters'; f.style.cssText = 'position:absolute;width:0;height:0'; document.body.append(f); }
  const [r, g, b] = [1, 3, 5].map(i => parseInt(c.tint.slice(i, i + 2), 16) / 255), row = v => `${.36 * v} ${.72 * v} ${.12 * v} 0 ${.1 * v}`;
  f.innerHTML = `<svg width="0" height="0"><filter id="tint" color-interpolation-filters="sRGB"><feColorMatrix values="${row(r)} ${row(g)} ${row(b)} 0 0 0 1 0"/></filter><filter id="mono" color-interpolation-filters="sRGB"><feColorMatrix values="0 0 0 0 ${r} 0 0 0 0 ${g} 0 0 0 0 ${b} .5 .9 .3 0 -.35"/><feComposite in2="SourceGraphic" operator="in"/></filter></svg>`;
}
