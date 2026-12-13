// Draw the fairway in map space, 200 x 360 yards, with the tee at (100,340).
// The flat texture is shared by both 3D scenes. The map adds overhead canopies.
import { Resvg } from "@resvg/resvg-js";
import { pins } from "./model.js";

export const cliff =
  "M0 0H165Q190 28 170 44T183 86Q194 101 175 136T175 183Q188 202 170 219T157 257Q170 269 144 309T153 360H0Z";
export const grass =
  "M81 319 C65 265 29 286 38 228 S13 166 43 135 S31 92 56 63 S61 12 101 15 S121 58 157 78 S134 139 157 187 S124 214 140 255 S118 288 118 320 Q105 337 81 319Z";
export const sand =
  "M-9 1 C-10 -4 -2 -5 1 -2 S8 -4 9 0 Q10 5 4 4 T-4 3 Q-9 5 -9 1Z";
export const traps = [
  [70, 304, 36],
  [136, 280, -39],
  [55, 227, 68],
  [125, 202, -10],
  [74, 181, 58],
  [149, 162, -55],
  [76, 136, 26],
  [129, 110, 40],
  [43, 108, 83],
  [114, 58, -26],
  [77, 28, -60],
  [120, 27, 35],
];

export function paint() {
  let seed = 17;
  const r = () =>
    (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296;
  let svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="2160" viewBox="0 0 200 360">';
  const oval = (x, y, a, b, c, alpha = 1) =>
    '<ellipse cx="' +
    x +
    '" cy="' +
    y +
    '" rx="' +
    a +
    '" ry="' +
    b +
    '" fill="' +
    c +
    '" opacity="' +
    alpha +
    '"/>';
  const path = (d, c, line = "none", w = 0) =>
    '<path d="' +
    d +
    '" fill="' +
    c +
    '" stroke="' +
    line +
    '" stroke-width="' +
    w +
    '"/>';
  svg +=
    '<defs><pattern id="cut" width="18" height="18" patternUnits="userSpaceOnUse" patternTransform="rotate(24)"><rect width="18" height="18" fill="#79ab57"/><rect width="9" height="18" fill="#85b85c"/></pattern><clipPath id="l">' +
    path(cliff, "white") +
    "</clipPath></defs>";
  svg += path("M0 0H200V360H0Z", "#12657b");
  for (let i = 0; i < 2200; i++)
    svg += oval(
      125 + r() * 80,
      r() * 360,
      0.4 + r() * 3,
      0.05 + r() * 0.16,
      "#b5f8ec",
      r() * 0.42,
    );
  for (const [w, c] of [
    [19, "#218597"],
    [11, "#5bb8b0"],
    [6, "#d5ecd3"],
    [4, "#b7a37b"],
    [2, "#7a7952"],
  ])
    svg += path(cliff, "#3c7249", c, w);
  svg += '<g clip-path="url(#l)">';
  svg += path(
    "M14 360 Q38 291 22 237 T18 119 Q47 53 28 0",
    "none",
    "#a9a76a",
    2.4,
  );
  svg += path(grass, "url(#cut)", "#568947", 10) + path(grass, "url(#cut)");
  for (let i = 0; i < 24000; i++)
    svg += oval(
      r() * 200,
      r() * 360,
      r() * 1.9,
      r() * 0.81,
      i % 2 ? "#edf7a4" : "#1d491e",
      r() * 0.078,
    );
  for (const [x, y, a] of traps)
    svg +=
      '<g transform="translate(' +
      x +
      " " +
      y +
      ") rotate(" +
      a +
      ')">' +
      path(sand, "#f1da9e", "#668345", 1) +
      "</g>";
  for (const p of pins) {
    let x = 100 + p.x,
      y = 340 - p.z,
      a = p.radius;
    svg +=
      oval(x, y, a + 1.6, a + 1.6, "#437b41") + oval(x, y, a, a, "#a9d66a");
    for (const f of [0.98, 0.65, 0.32])
      svg +=
        '<circle cx="' +
        x +
        '" cy="' +
        y +
        '" r="' +
        a * f +
        '" fill="none" stroke="#f7ffd7" stroke-width=".48" opacity=".84"/>';
    svg += oval(x, y, a * 0.3, a * 0.3, p.color, 0.64);
  }
  svg +=
    '<rect x="85" y="329" width="30" height="20" rx="4" fill="#477c3b"/><rect x="86" y="330" width="28" height="18" rx="3" fill="#91be61"/>';
  const trees = [];
  let cover = "";
  for (let i = 0; i < 500; i++) {
    const z = r() * 360 - 20,
      x = -99 + r() * 199;
    if (
      x > (z < 25 ? -32 : z < 88 ? -48 : z > 260 ? -53 : -68) &&
      (z < 95 || x < 67)
    )
      continue;
    if (x > 0 && (x > 70 || z < 145 || z > 280)) continue;
    if (trees.some((t) => Math.hypot(x - t.x, z - t.z) < 5)) continue;
    const h = 6 + 11 * r(),
      w = h * (0.25 + r() * 0.17),
      u = 100 + x,
      v = 340 - z;
    trees.push({ x, z, h, w });
    svg += oval(u - w * 0.6, v + w, w * 1.3, w * 1.5, "#0e372b", 0.37);
    cover += oval(u, v, w, w, "#18463b");
    for (let k = 0; k < 9; k++)
      cover += oval(
        u + w * (r() - 0.44),
        v + w * (r() - 0.66),
        w * 0.45,
        w * 0.41,
        ["#265a3d", "#306940", "#467c44", "#598e4a"][Math.floor(4 * r())],
      );
  }
  svg += "</g>";
  const png = (extra) => new Resvg(svg + extra + "</svg>").render().asPng();
  return { trees, ground: png(""), map: png(cover) };
}
