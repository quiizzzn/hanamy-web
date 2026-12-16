// Рисует сцену в аниме-стиле: чистые цвета, тени пятнами, свет от заката.
// Всё считается один раз при показе; случайность с зерном, поэтому картинка всегда одинакова.
function paint(W, H, cv) {
  let seed = 20261216;
  const R = () => { seed = seed + 0x6D2B79F5 | 0; let t = Math.imul(seed ^ seed >>> 15, 1 | seed); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; };
  const rr = (a, b) => a + R() * (b - a);
  const TAU = Math.PI * 2, u = H / 1000;
  const horizon = H * .70, sunX = W * .55, sunY = H * .615;
  const ctx = (c, w = W, h = H) => { c.width = w; c.height = h; return c.getContext('2d'); };
  const layer = (w, h) => { const c = document.createElement('canvas'); return [c, ctx(c, Math.ceil(w), Math.ceil(h))]; };
  const grad = (g, x0, y0, x1, y1, stops) => { const l = g.createLinearGradient(x0, y0, x1, y1); stops.forEach(([p, c]) => l.addColorStop(p, c)); return l; };
  const glow = (g, x, y, r, stops) => { const l = g.createRadialGradient(x, y, 0, x, y, r); stops.forEach(([p, c]) => l.addColorStop(p, c)); g.fillStyle = l; g.fillRect(x - r, y - r, r * 2, r * 2); };
  const dot = (g, x, y, r) => { g.moveTo(x + r, y); g.arc(x, y, r, 0, TAU); };

  // ---------------------------------------------------------------- небо
  const s = ctx(cv.sky);
  s.fillStyle = grad(s, 0, 0, 0, horizon, [[0, '#2a2f86'], [.2, '#4650b4'], [.42, '#7d74d4'], [.6, '#bb8ee0'], [.76, '#f5a0cb'], [.9, '#ffc3b4'], [1, '#ffe2b8']]);
  s.fillRect(0, 0, W, H);
  for (let i = 0; i < 190; i++) {
    const y = R() ** 1.7 * H * .42, r = rr(.5, 1.5) * u * (R() < .08 ? 1.9 : 1);
    s.globalAlpha = (1 - y / (H * .44)) * rr(.35, 1); s.fillStyle = '#fff'; s.beginPath(); dot(s, R() * W, y, r); s.fill();
  }
  s.globalAlpha = 1;
  glow(s, sunX, sunY, H * .75, [[0, 'rgba(255,240,200,.85)'], [.18, 'rgba(255,205,170,.5)'], [.5, 'rgba(255,150,190,.2)'], [1, 'rgba(255,150,200,0)']]);

  // ---------------------------------------------------------------- облака
  const c = ctx(cv.clouds, Math.ceil(W * 1.1));
  // Кучевое облако: общий силуэт тенью, внутри сдвинутые к солнцу светлые пятна.
  function cloud(x, base, w, h, lit, tones) {
    const pad = h * .6, [img, g] = layer(w + pad * 2, h + pad * 2), puffs = [], flat = Math.min(1, h / w * 2.4);
    // Несколько куполов разной высоты, каждый плотно заполнен клубами.
    const domes = flat < .45 ? [[.2, .5], [.42, .95], [.62, .7], [.82, .4]] : [[.14, .42], [.34, .78], [.52, 1], [.72, .68], [.88, .36]];
    for (const [cx, top] of domes) {
      const R0 = h * top * .5, wide = Math.max(R0, w * .13);
      for (let i = 0; i < 46; i++) {
        const a = R() * TAU, q = Math.sqrt(R()), up = 1 - Math.abs(Math.cos(a)) * .35;
        puffs.push([pad + cx * w + Math.cos(a) * q * wide, pad + h - R0 + Math.sin(a) * q * R0 * up, R0 * rr(.24, .42) * (1.15 - q * .35)]);
      }
    }
    for (let i = 0; i < 40; i++) { const k = R(); puffs.push([pad + k * w, pad + h * (1 - .06 - .1 * Math.sin(Math.PI * k)), h * rr(.07, .15)]); }
    const tone = (color, dx, dy, k) => { g.fillStyle = color; g.beginPath(); for (const [px, py, r] of puffs) dot(g, px + dx * r, py + dy * r, r * k); g.fill(); };
    tone(tones[0], 0, 0, 1);
    g.globalCompositeOperation = 'source-atop';
    tone(tones[1], lit * .22, -.24, .86);
    tone(tones[2], lit * .42, -.44, .6);
    tone(tones[3], lit * .58, -.6, .34);
    g.fillStyle = grad(g, 0, pad + h * .35, 0, pad + h * 1.05, [[0, 'rgba(255,170,200,0)'], [1, 'rgba(250,168,206,.85)']]);
    g.fillRect(0, 0, img.width, img.height);
    g.globalCompositeOperation = 'destination-out';
    g.fillStyle = grad(g, 0, pad + h * .74, 0, pad + h * 1.1, [[0, 'rgba(0,0,0,0)'], [1, '#000']]);
    g.fillRect(0, 0, img.width, img.height);
    c.drawImage(img, x - w / 2 - pad, base - h - pad);
  }
  const far = ['#b392dc', '#d9a6dd', '#f6c0da', '#ffe0e2'], near = ['#9d87dc', '#cda3e4', '#f9c6de', '#fff3ec'];
  cloud(W * .60, H * .66, W * .42, H * .13, -.4, far);
  cloud(W * .93, H * .67, W * .36, H * .2, -1, far);
  cloud(W * .08, H * .60, W * .46, H * .36, 1, near);
  cloud(W * .47, H * .665, W * .3, H * .16, .5, far);
  cloud(W * .36, H * .30, W * .2, H * .055, .6, near);
  cloud(W * .20, H * .17, W * .13, H * .03, .6, near);
  // Перистые мазки.
  for (let i = 0; i < 16; i++) {
    const x = R() * W * 1.1, y = rr(.06, .46) * H, l = rr(.1, .3) * W;
    c.globalAlpha = rr(.1, .34);
    c.fillStyle = grad(c, x, 0, x + l, 0, [[0, 'rgba(255,214,234,0)'], [.5, '#ffd6ea'], [1, 'rgba(255,214,234,0)']]);
    c.beginPath(); c.ellipse(x + l / 2, y, l / 2, rr(1, 4) * u, -.04, 0, TAU); c.fill();
  }
  c.globalAlpha = 1;

  // ---------------------------------------------------------------- горы, озеро, берег
  const l = ctx(cv.land);
  // Солнце касается дальнего берега.
  glow(l, sunX, sunY, H * .2, [[0, 'rgba(255,252,236,1)'], [.2, 'rgba(255,246,216,.95)'], [.25, 'rgba(255,226,180,.55)'], [1, 'rgba(255,190,170,0)']]);
  const ridge = (y, amp, color, k) => {
    l.fillStyle = color; l.beginPath(); l.moveTo(0, horizon);
    for (let x = 0; x <= W; x += 6) l.lineTo(x, y - amp * (.5 + .28 * Math.sin(x / W * 7 * k + k) + .16 * Math.sin(x / W * 19 * k + 2) + .06 * Math.sin(x / W * 53 * k)));
    l.lineTo(W, horizon); l.fill();
  };
  // Фудзи.
  const fx = W * .245, top = H * .315, halfTop = H * .028;
  const side = (d, y) => halfTop + (d ? 1.06 : 1) * Math.pow((y - top) / (horizon - top), 1.45) * H * .6;
  const fuji = () => {
    l.beginPath(); l.moveTo(fx - halfTop, top);
    l.quadraticCurveTo(fx - halfTop * .3, top + 9 * u, fx, top + 4 * u); l.quadraticCurveTo(fx + halfTop * .5, top + 8 * u, fx + halfTop, top - 1 * u);
    for (let y = top; y <= horizon; y += 4) l.lineTo(fx + side(1, y), y);
    for (let y = horizon; y >= top; y -= 4) l.lineTo(fx - side(0, y), y);
    l.closePath();
  };
  l.save(); fuji(); l.clip();
  l.fillStyle = grad(l, 0, top, 0, horizon, [[0, '#6a67bd'], [.6, '#8f7fce'], [1, '#e0a2d2']]); l.fillRect(0, 0, W, horizon);
  l.fillStyle = grad(l, 0, top, 0, horizon, [[0, '#8c7fd0'], [.6, '#b592d8'], [1, '#f4b4d2']]);
  for (const [at, w, k] of [[.06, 9, 1], [.42, 1, .55]]) {
    l.globalAlpha = k; l.beginPath(); l.moveTo(fx + at * halfTop * 2, top);
    for (let y = top; y <= horizon; y += 6) { const q = (y - top) / (horizon - top); l.lineTo(fx + at * side(1, y) + Math.sin(q * 13) * 9 * u * q + Math.sin(q * 31) * 4 * u, y); }
    l.lineTo(W, horizon); l.lineTo(W, top); l.fill();
  }
  l.globalAlpha = 1;
  // Снег с зубчатым краем.
  const snow = (from, to, depth, color) => {
    l.fillStyle = color; l.beginPath(); l.moveTo(fx + from * side(0, H * .5), top - 12 * u);
    const n = 13; for (let i = 0; i <= n; i++) { const t = from + (to - from) * i / n, y = top + depth * H * (i % 2 ? rr(.7, 1.1) : rr(.42, .6)); l.lineTo(fx + t * side(1, y), y); }
    l.lineTo(fx + to * side(1, H * .5), top - 12 * u); l.fill();
  };
  snow(-1.1, 1.1, .12, '#c9c3f2'); snow(.02, 1.1, .115, '#fff1f0');
  l.restore();
  ridge(horizon - H * .004, H * .075, '#b48ad0', 1);
  ridge(horizon, H * .042, '#8d6fc0', 1.7);
  l.fillStyle = grad(l, 0, horizon - H * .1, 0, horizon, [[0, 'rgba(255,205,200,0)'], [1, 'rgba(255,205,200,.5)']]); l.fillRect(0, horizon - H * .1, W, H * .1);

  // Озеро: отражение всего, что выше, плюс полосы света.
  l.fillStyle = grad(l, 0, horizon, 0, H, [[0, '#ffc9bd'], [.16, '#f0a0cb'], [.45, '#a983da'], [1, '#4d4fae']]); l.fillRect(0, horizon, W, H - horizon);
  l.save(); l.beginPath(); l.rect(0, horizon, W, H - horizon); l.clip(); l.globalAlpha = .34;
  l.translate(0, horizon * 1.55); l.scale(1, -.55);
  l.drawImage(cv.clouds, 0, 0); l.drawImage(cv.land, 0, 0, W, horizon, 0, 0, W, horizon); l.restore();
  for (let i = 0; i < 260; i++) {
    const t = R() ** 1.5, y = horizon + t * (H - horizon), w = (20 + 150 * t) * u * rr(.4, 1.3);
    l.globalAlpha = rr(.07, .3); l.fillStyle = R() < .6 ? '#ffd9e6' : '#6f62c4';
    l.beginPath(); l.ellipse(R() * W, y, w, (.7 + 2 * t) * u, 0, 0, TAU); l.fill();
  }
  const glints = [];
  for (let i = 0; i < 120; i++) {
    const t = R(), y = horizon + 3 * u + t * (H - horizon) * .92, spread = (22 + 120 * t) * u, x = sunX + (R() + R() - 1) * spread, w = (10 + 60 * t) * u * rr(.5, 1.2), h = (1.3 + 2.6 * t) * u;
    l.globalAlpha = rr(.35, .9) * (1 - t * .5); l.fillStyle = '#fff1da'; l.beginPath(); l.ellipse(x, y, w / 2, h, 0, 0, TAU); l.fill();
    if (i % 3 === 0 && t < .7) glints.push({ x: x + rr(-20, 20) * u, y, w: w * .5, h, speed: rr(.7, 2), phase: rr(0, 6.3) });
  }
  l.globalAlpha = 1;

  // Тории в воде.
  (function torii(x, y, k) {
    const red = '#d8434f', dark = '#8c2a55', lit = '#ff8a78';
    const bar = (x0, y0, w, h, f) => { l.fillStyle = f; l.fillRect(x + x0 * k, y + y0 * k, w * k, h * k); };
    const gate = () => {
      for (const d of [-1, 1]) {
        l.fillStyle = red; l.beginPath(); l.moveTo(x + (d * 62 - 9) * k, y); l.lineTo(x + (d * 55 - 7) * k, y - 168 * k); l.lineTo(x + (d * 55 + 7) * k, y - 168 * k); l.lineTo(x + (d * 62 + 9) * k, y); l.fill();
        l.fillStyle = dark; l.beginPath(); l.moveTo(x + (d * 62 - 9) * k, y); l.lineTo(x + (d * 55 - 7) * k, y - 168 * k); l.lineTo(x + (d * 55 - 2) * k, y - 168 * k); l.lineTo(x + (d * 62 - 2) * k, y); l.fill();
        bar(d * 62 - 12, -14, 24, 14, '#4a2a5e');
      }
      bar(-82, -132, 164, 13, red); bar(-82, -123, 164, 4, dark); bar(-7, -168, 14, 38, dark);
      const roof = (y0, w, h, rise, f) => { l.fillStyle = f; l.beginPath(); l.moveTo(x - w * k, y + (y0 - rise) * k); l.quadraticCurveTo(x, y + (y0 + rise * .6) * k, x + w * k, y + (y0 - rise) * k); l.lineTo(x + (w - 8) * k, y + (y0 - rise + h) * k); l.quadraticCurveTo(x, y + (y0 + rise * .6 + h) * k, x - (w - 8) * k, y + (y0 - rise + h) * k); l.fill(); };
      roof(-172, 98, 15, 7, red); roof(-186, 108, 14, 10, '#46305f'); roof(-187, 108, 3.5, 10, lit);
    };
    l.save(); l.globalAlpha = .34; l.translate(0, y * 1.62); l.scale(1, -.62); gate(); l.restore();
    gate();
    for (let i = 0; i < 12; i++) { l.globalAlpha = .5; l.fillStyle = '#ffd9e6'; l.beginPath(); l.ellipse(x + (i % 2 ? 62 : -62) * k + rr(-14, 14) * k, y + rr(-1, 12) * k, rr(10, 24) * k, 1.4 * k, 0, 0, TAU); l.fill(); }
    l.globalAlpha = 1;
  })(W * .155, H * .835, u * 1.12);

  // Ближний берег под сакурой.
  const bank = x => H * 1.0 - H * .155 * Math.pow(Math.max(0, (x / W - .42) / .58), .72) - 3 * u * Math.sin(x / 70 / u);
  l.fillStyle = grad(l, 0, H * .83, 0, H, [[0, '#6a64ad'], [.4, '#4b4a92'], [1, '#2f2f6c']]);
  l.beginPath(); l.moveTo(W * .42, H); for (let x = W * .42; x <= W + 6; x += 6) l.lineTo(x, bank(x)); l.lineTo(W, H); l.fill();
  const blades = (n, dy, tones, len) => {
    for (let i = 0; i < n; i++) {
      const x = rr(.43, 1.01) * W, y = bank(x) + R() * dy * H, h = len * rr(.5, 1.2) * u, b = rr(-.5, .25) * h;
      l.fillStyle = tones[R() * tones.length | 0]; l.beginPath(); l.moveTo(x - 1.7 * u, y + 2 * u); l.quadraticCurveTo(x + b * .2, y - h * .6, x + b, y - h); l.quadraticCurveTo(x + b * .3 + 2 * u, y - h * .5, x + 1.7 * u, y + 2 * u); l.fill();
    }
  };
  blades(700, .01, ['#b988cf', '#e3a3cf', '#8d78c4'], 20);
  blades(1500, .15, ['#585399', '#6f66b2', '#47458a', '#8a76c2'], 26);
  for (let i = 0; i < 420; i++) { const x = rr(.5, 1) * W, y = bank(x) + R() ** 1.3 * H * .14; l.fillStyle = ['#ffc6da', '#ffdfea', '#ef9bc0'][i % 3]; l.beginPath(); l.ellipse(x, y, rr(2, 4.4) * u, rr(1.1, 2) * u, rr(-.6, .6), 0, TAU); l.fill(); }

  // Девушка смотрит на закат: спиной к нам, волосы и юбку сносит ветром.
  (function girl(x, k) {
    const y = bank(x) + 5 * u, P = (f, path) => { l.fillStyle = f; l.fill(new Path2D(path)); };
    l.save(); l.translate(x, y); l.scale(k, k);
    P('#f6c5bd', 'M-7 -44 L-6 -4 L-1.6 -4 L-1 -44Z M2 -44 L2.6 -4 L7 -4 L8 -44Z');
    P('#37305f', 'M-6.6 -24 L-6.2 -3 L-1.2 -3 L-1.4 -24Z M2.3 -24 L2.4 -3 L7.2 -3 L7.4 -24Z');
    P('#2a2350', 'M-9 -4 Q-9 0 -1 0 L-1 -5 L-6.5 -5Z M2 -5 L2 0 L8.6 0 Q9 -3 7 -5Z');
    P('#3b3f86', 'M-10 -78 L10 -78 Q13 -60 16 -42 Q4 -37 -8 -40 Q-18 -38 -24 -44 Q-14 -58 -10 -78Z');
    P('#2c2f6c', 'M-4 -78 L-8 -40 L-13 -41 L-7 -78Z M4 -78 L6 -39 L1 -39 L1 -78Z');
    P('#fdf0f4', 'M-11 -108 Q0 -113 11 -108 L14 -80 Q12 -74 10 -77 L-10 -77 Q-13 -74 -14 -80Z');
    P('#cdb8e6', 'M2 -110 L11 -108 L14 -80 Q12 -74 10 -77 L4 -77Z');
    P('#f6c5bd', 'M-14 -82 L-12 -66 L-9.5 -66 L-10.5 -82Z M14 -82 L13.5 -64 L10.5 -64 L10.5 -82Z');
    P('#3b3f86', 'M-11 -108 Q0 -112 11 -108 L9 -99 L-9 -99Z');
    P('#3a2a5a', 'M0 -136 Q13 -136 13.5 -121 Q14 -104 10 -88 Q6 -80 -2 -82 Q-12 -80 -22 -88 Q-32 -92 -40 -86 Q-32 -100 -20 -100 Q-13 -106 -13.5 -121 Q-13 -136 0 -136Z');
    P('#5b4184', 'M-3 -135 Q-12 -133 -12.5 -120 Q-12 -107 -17 -101 Q-26 -98 -33 -93 Q-22 -95 -14 -94 Q-7 -104 -8 -119 Q-8 -130 -3 -135Z');
    P('#ffb9a8', 'M-2 -136 Q-13 -135 -13.6 -121 L-12.2 -121 Q-11.6 -133 -2 -135Z M-14 -82 L-12 -66 L-11.2 -66 L-12.8 -82Z M-11 -78 Q-15 -58 -24 -44 L-22.6 -43.2 Q-13 -58 -9.6 -78Z');
    l.restore();
  })(W * .735, u * .98);

  // ---------------------------------------------------------------- сакура
  const t = ctx(cv.tree), tips = [];
  const dark = '#3b2656', bark = '#5a3a70', rim = '#e58fa8';
  const limbs = [];
  (function grow(x, y, a, w, len, depth) {
    const pts = [[x, y, w]]; const steps = 9; let bend = rr(-.05, .05);
    for (let i = 1; i <= steps; i++) {
      a += bend + rr(-.1, .1); x += Math.cos(a) * len / steps; y += Math.sin(a) * len / steps; pts.push([x, y, w * (1 - .42 * i / steps)]);
      if (depth > 0 && depth < 4 && i > 3) tips.push([x, y, depth]);
    }
    limbs.push(pts);
    const end = w * .58;
    if (depth >= 4 || end < 1.2 * u) { tips.push([x, y, 5]); return; }
    const kids = depth === 0 ? [-.62, -.16, .42] : [-.46, .4];
    kids.forEach(k => grow(x, y, a + k + rr(-.14, .14) - (Math.cos(a) > 0 ? .06 : -.02), end * rr(.8, 1), len * (depth === 0 ? rr(.8, 1) : rr(.68, .86)), depth + 1));
  })(W * .905, bank(W * .905) + 12 * u, -1.72, 56 * u, 330 * u, 0);
  // Длинная ветка тянется влево над озером.
  (function bough(x, y) {
    const pts = []; for (let i = 0; i <= 22; i++) { const k = i / 22; pts.push([x - k * W * .27, y - Math.sin(k * 2.5) * H * .07 + k * k * H * .05, (19 - 16 * k) * u]); if (i > 3) tips.push([pts[i][0], pts[i][1], i % 3 ? 4 : 2]); }
    limbs.push(pts);
  })(W * .762, H * .285);
  // И ещё одна входит в кадр слева сверху.
  (function twig() {
    const pts = []; for (let i = 0; i <= 16; i++) { const k = i / 16; pts.push([-10 + k * W * .25, H * .015 + Math.sin(k * 2.2) * H * .055 + k * H * .025, (13 - 11 * k) * u]); if (i > 1) tips.push([pts[i][0], pts[i][1], 5]); }
    limbs.push(pts);
  })();

  const limb = (g, pts, color, dx, k) => {
    g.fillStyle = color; g.beginPath();
    const n = pts.map((p, i) => { const q = pts[Math.min(i + 1, pts.length - 1)], o = pts[Math.max(i - 1, 0)], a = Math.atan2(q[1] - o[1], q[0] - o[0]) + Math.PI / 2; return [Math.cos(a), Math.sin(a)]; });
    pts.forEach((p, i) => g.lineTo(p[0] + n[i][0] * p[2] / 2 * k + dx * p[2], p[1] + n[i][1] * p[2] / 2 * k));
    for (let i = pts.length - 1; i >= 0; i--) g.lineTo(pts[i][0] - n[i][0] * pts[i][2] / 2 * k + dx * pts[i][2], pts[i][1] - n[i][1] * pts[i][2] / 2 * k);
    g.fill(); g.beginPath(); for (const p of pts) dot(g, p[0] + dx * p[2], p[1], p[2] / 2 * k); g.fill();
  };

  // Пять лепестков с выемкой, для крупных цветов на краях кроны.
  const bloom = (g, x, y, r, a, light) => {
    g.fillStyle = light;
    for (let i = 0; i < 5; i++) { const b = a + i * TAU / 5; g.beginPath(); g.moveTo(x, y); g.quadraticCurveTo(x + Math.cos(b - .62) * r * 1.05, y + Math.sin(b - .62) * r * 1.05, x + Math.cos(b - .13) * r, y + Math.sin(b - .13) * r); g.lineTo(x + Math.cos(b) * r * .84, y + Math.sin(b) * r * .84); g.lineTo(x + Math.cos(b + .13) * r, y + Math.sin(b + .13) * r); g.quadraticCurveTo(x + Math.cos(b + .62) * r * 1.05, y + Math.sin(b + .62) * r * 1.05, x, y); g.fill(); }
    g.fillStyle = '#e0568f'; g.beginPath(); dot(g, x, y, r * .17); g.fill();
  };
  // Шапки цветов: задний слой темнее, передний светлее; свет идёт слева снизу, от солнца, и сверху от неба.
  const crown = (list, size, tones, count) => {
    const [img, g] = layer(W, H), puffs = [];
    for (const [x, y, d] of list) for (let i = 0; i < count; i++) { const r = size * rr(.45, 1) * u * (d === 5 ? .85 : 1), a = R() * TAU, q = Math.sqrt(R()) * size * 1.25 * u; puffs.push([x + Math.cos(a) * q, y + Math.sin(a) * q * .7, r]); }
    const tone = (color, dx, dy, k, crumbs) => {
      g.fillStyle = color; g.beginPath();
      for (const [x, y, r] of puffs) {
        // Край пятна рваный: мелкие кружки по контуру читаются как цветы.
        dot(g, x + dx * r, y + dy * r, r * k * .8);
        for (let i = 0; i < crumbs; i++) { const a = R() * TAU; dot(g, x + dx * r + Math.cos(a) * r * k * .8, y + dy * r + Math.sin(a) * r * k * .8, r * rr(.1, .26) * k); }
      }
      g.fill();
    };
    tone(tones[0], 0, 0, 1, 12);
    g.globalCompositeOperation = 'source-atop';
    tone(tones[1], -.14, -.2, .84, 10); tone(tones[2], -.26, -.36, .56, 9); tone(tones[3], -.36, -.48, .28, 7);
    g.globalCompositeOperation = 'source-over';
    t.drawImage(img, 0, 0);
    return puffs;
  };
  crown(tips.filter((_, i) => i % 2 === 0), 50, ['#a4578f', '#c877ab', '#dd92bd', '#eeb0cf'], 3);
  for (const pts of limbs) { limb(t, pts, dark, 0, 1); limb(t, pts, bark, -.13, .6); limb(t, pts, rim, -.4, .13); }
  const front = crown(tips.filter(() => R() < .62), 40, ['#d56a9f', '#f08fb8', '#ffb9d2', '#ffe3ec'], 3);
  for (const [x, y, r] of front) for (let i = 0; i < 3; i++) { const a = R() * TAU, q = r * rr(.5, 1.12); bloom(t, x + Math.cos(a) * q, y + Math.sin(a) * q, rr(4.5, 8.5) * u, R() * TAU, ['#fff0f5', '#ffd3e2', '#ffc0d6', '#ffe6ee'][R() * 4 | 0]); }
  // Трава закрывает основание ствола.
  for (let i = 0; i < 130; i++) {
    const x = W * .905 + rr(-62, 62) * u, y = bank(x) + rr(8, 34) * u, h = rr(20, 44) * u, b = rr(-.5, .25) * h;
    t.fillStyle = ['#585399', '#6f66b2', '#47458a', '#8a76c2'][i % 4];
    t.beginPath(); t.moveTo(x - 2 * u, y); t.quadraticCurveTo(x + b * .2, y - h * .6, x + b, y - h); t.quadraticCurveTo(x + b * .3 + 2 * u, y - h * .5, x + 2 * u, y); t.fill();
  }
  // Тёплая кромка со стороны солнца.
  t.globalCompositeOperation = 'source-atop';
  glow(t, sunX, sunY, W * .5, [[0, 'rgba(255,224,170,.5)'], [.6, 'rgba(255,190,170,.18)'], [1, 'rgba(255,190,170,0)']]);
  t.globalCompositeOperation = 'source-over';

  // ---------------------------------------------------------------- лепестки
  const petals = [['#fff0f5', '#ffb3cf'], ['#ffd3e2', '#f58ab4'], ['#ffc4d9', '#e873a5']].map(([a, b]) => {
    const [img, g] = layer(64, 64); g.translate(32, 32);
    g.beginPath(); g.moveTo(0, 26); g.bezierCurveTo(-24, 10, -20, -18, -6, -26); g.lineTo(0, -19); g.lineTo(6, -26); g.bezierCurveTo(20, -18, 24, 10, 0, 26);
    g.fillStyle = a; g.fill(); g.clip(); g.fillStyle = b; g.beginPath(); g.ellipse(13, 14, 14, 30, .35, 0, TAU); g.fill();
    return img;
  });
  return { petals, glints };
}
