// Yards from the tee. A shallow hollow sits between the raised tee and
// the shortest preset landing. The landing fan stays at zero elevation.
const greens = [
  [-20, 48, 9, 6, -18],
  [28, 98, 10, 7, 21],
  [-46, 144, 12, 8, -34],
  [50, 220, 14, 9, 8],
  [-56, 302, 12, 10, 27],
];
export const bunkers = [
  [13, 33, 5.4, 2.4, 36],
  [-14, 40, 5, 2.6, 14],
  [-32, 55, 5, 9, -30],
  [21, 90, 6.5, 3.3, 32],
  [43, 105, 6, 9, 34],
  [-37, 118, 10, 5, 56],
  [-33, 141, 6, 4, -18],
  [48, 181, 11, 5, -43],
  [42, 206, 8, 3, 10],
  [-55, 290, 10, 4, 12],
  [62, 292, 8, 13, -25],
];
const hills = [
  [27, 20, 10, 11, 2.7],
  [-16, 20, 7, 14, 2.25],
  [-29, 76, 12, 18, 4.7],
  [45, 95, 17, 13, 3.8],
  [-45, 50, 18, 28, 5.7],
  [58, 92, 19, 25, 6.7],
  [-48, 122, 20, 23, 4.9],
  [40, 161, 17, 33, 7.2],
  [-79, 175, 25, 46, 9],
  [76, 221, 26, 38, 10.5],
  [-65, 272, 28, 41, 5],
  [76, 321, 22, 30, 5],
  [-41, 338, 48, 21, 9],
];

export function height(x, z) {
  const t = Math.max(
    0,
    Math.min(1, (Math.abs(x) - 4 - 0.142 * Math.max(0, z)) / 15),
  );
  // Blend back to the reference plane before the 33.6-yard lob wedge.
  const dip =
    z > 6 && z < 32 ? -1.8 * Math.sin((Math.PI * (z - 6)) / 26) ** 2 : 0;
  if (!t) return dip;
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
  // Keep the water and immediate shoreline at a single elevation.
  const shore = Math.max(
    0,
    Math.min(1, Math.hypot((x - 39) / 26, (z - 60) / 30) - 1),
  );
  const fade = t * t * (3 - 2 * t);
  return dip * (1 - fade) + Math.max(0, y) * fade * shore;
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
    [-32, 32, 10, 12, 7],
    [64, 52, 8, 22, 8],
    [-58, 83, 15, 33, 14],
    [72, 110, 16, 49, 18],
    [-78, 164, 16, 35, 12],
    [57, 156, 12, 18, 5],
    [-70, 215, 18, 42, 10],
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

// Both renderers look from (0, 12, -29) to (0, 0, 27). Horizontal
// screen position is proportional to lateral offset divided by view depth.
export const teeCamera = { height: 12, back: 29, look: 27 };
export function teeLabelOffset(yards) {
  const { height, back, look } = teeCamera;
  return 0.078 * (yards + back + height ** 2 / (look + back));
}

export function yardageRows() {
  return Array.from({ length: 13 }, (_, i) => {
    const yards = (i + 1) * 25;
    return { yards, row: 340 - yards, major: yards % 50 === 0 };
  });
}
