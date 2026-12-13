// Yards from the tee. The measured lane stays at datum through the entire
// +/-8 degree shot fan, including a margin for the two-yard mesh cells.
const greens = [
  [-20, 48, 9, 6, -18],
  [32, 94, 12, 8, 24],
  [-42, 164, 14, 9, -34],
  [48, 216, 12, 9, 8],
  [-56, 276, 15, 10, 27],
];
export const bunkers = [
  [14, 30, 7, 3, -24],
  [-14, 40, 5, 2.6, 14],
  [-32, 55, 5, 9, -30],
  [26, 81, 9, 4, 29],
  [46, 97, 5, 7, 34],
  [-37, 118, 10, 5, 56],
  [-31, 152, 7, 4, -20],
  [48, 181, 11, 5, -43],
  [42, 206, 8, 3, 10],
  [-58, 259, 11, 5, 37],
  [62, 292, 8, 13, -25],
];
const hills = [
  [26, 36, 13, 18, 2.65],
  [-38, 60, 15, 26, 5.3],
  [58, 92, 19, 25, 6.7],
  [-48, 122, 20, 23, 4.9],
  [42, 150, 19, 27, 3.6],
  [-79, 175, 25, 46, 9],
  [76, 221, 23, 29, 8.4],
  [-65, 272, 28, 41, 5],
  [76, 321, 22, 30, 5],
  [-41, 338, 41, 14, 4],
];

function height(x, z) {
  const t = Math.max(
    0,
    Math.min(1, (Math.abs(x) - 4 - 0.142 * Math.max(0, z)) / 15),
  );
  if (!t) return 0;
  let y = 0;
  for (const [u, v, w, d, h] of hills)
    y += h * Math.exp(-(((x - u) / w) ** 2 + ((z - v) / d) ** 2));
  // Soften slopes under the greens and scoop the sand out of the banks.
  for (const [u, v, w, d] of greens) {
    const r = Math.hypot((x - u) / w, (z - v) / d);
    y += (0.95 - y) * Math.max(0, Math.min(1, (1.65 - r) * 1.2));
  }
  for (const [u, v, w, d] of bunkers)
    y -= 0.8 * Math.exp(-(((x - u) / w) ** 2 + ((z - v) / d) ** 2));
  return Math.max(0, y) * t * t * (3 - 2 * t);
}

export function landscape() {
  const heights = [];
  for (let z = 340; z >= -20; z -= 2)
    for (let x = -100; x <= 100; x += 2) heights.push(+height(x, z).toFixed(3));
  const spots = greens.map(([x, z, w, d, angle]) => ({
    x,
    z,
    w,
    d,
    angle,
    y: height(x, z),
  }));
  let seed = 2026;
  function random() {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  }
  const woods = [];
  for (const [cx, cz, rx, rz, count] of [
    [-34, 22, 11, 15, 9],
    [42, 49, 12, 21, 10],
    [-60, 79, 15, 35, 18],
    [72, 110, 16, 49, 18],
    [-78, 164, 16, 35, 12],
    [66, 166, 9, 21, 6],
    [-68, 231, 20, 24, 10],
    [82, 252, 12, 38, 16],
    [-84, 305, 13, 27, 10],
    [-54, 334, 26, 5, 8],
    [38, 334, 32, 5, 12],
  ]) {
    for (let i = 0, placed = 0; i < count * 4 && placed < count; i++) {
      const x = 2 * Math.round((cx + (random() - 0.5) * 2 * rx) / 2);
      const z = 2 * Math.round((cz + (random() - 0.5) * 2 * rz) / 2);
      if (woods.some((o) => Math.hypot(o.x - x, o.z - z) < 6)) continue;
      const h = 7 + random() * 11;
      placed++;
      woods.push({ x, z, y: height(x, z), h, w: h * (0.24 + random() * 0.16) });
    }
  }
  return { heights, spots, woods };
}

export function yardageRows() {
  return Array.from({ length: 13 }, (_, i) => {
    const yards = (i + 1) * 25;
    return { yards, row: 340 - yards, major: yards % 50 === 0 };
  });
}
