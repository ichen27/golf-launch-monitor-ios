// Bake signed distances to the original outlines, independently of map colors,
// tree shadows and painted labels. Each channel spans about eight world units.
import { readFileSync, writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { Resvg } from "@resvg/resvg-js";
import { landscape, bunkers } from "./range/terrain.js";
import { fairway, pond, sandShape } from "./range/field.js";
import { cliff, grass, sand, traps } from "./range/paint.js";
import { pins } from "./range/model.js";

function bake(name, width, height, scale, layers) {
  const w = width * scale,
    h = height * scale;
  const bytes = Buffer.alloc(w * h * 4);
  for (const [channel, layer] of layers.entries()) {
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${width} ${height}">${layer}</svg>`;
    const mask = new Resvg(svg).render().pixels;
    // Seed subpixel edges from coverage, then propagate in both directions.
    const step = 32 / scale,
      diag = Math.round(step * Math.SQRT2);
    const d = new Uint8Array(w * h);
    for (let i = 0; i < d.length; i++) {
      const a = mask[i * 4 + 3];
      d[i] =
        a === 0 || a === 255 ? 127 : Math.round(step * Math.abs(a / 255 - 0.5));
    }
    function visit(i, j, cost) {
      const inside = mask[4 * i + 3] >= 128;
      const crosses = inside !== mask[4 * j + 3] >= 128;
      d[i] = Math.min(d[i], crosses ? cost / 2 : d[j] + cost);
    }
    for (const dir of [1, -1]) {
      for (let k = 0; k < d.length; k++) {
        const i = dir === 1 ? k : d.length - k - 1;
        const left = k % w !== 0,
          right = k % w !== w - 1;
        if (left) visit(i, i - dir, step);
        if (k < w) continue;
        visit(i, i - dir * w, step);
        if (left) visit(i, i - dir * (w + 1), diag);
        if (right) visit(i, i - dir * (w - 1), diag);
      }
    }
    for (let i = 0; i < d.length; i++)
      bytes[i * 4 + channel] = 128 + (mask[i * 4 + 3] >= 128 ? -d[i] : d[i]);
  }
  writeFileSync(
    new URL(`../Unity/Assets/Resources/${name}.bytes`, import.meta.url),
    gzipSync(bytes),
  );
}

const course = JSON.parse(
  readFileSync(new URL("layout.json", import.meta.url)),
);
const path = (d) => `<path fill-rule="evenodd" d="${d}"/>`;
const shapes = (type) =>
  course.layers[type]
    .map((rings) =>
      path(rings.map((ring) => "M" + ring.join("L") + "Z").join("")),
    )
    .join("");
bake(
  "LinksCourse",
  2300,
  2200,
  1,
  ["green", "bunker", "fairway", "tee"].map(shapes),
);

const group = (x, y, a, shape) =>
  `<g transform="translate(${x} ${y}) rotate(${a})">${shape}</g>`;
const ellipse = (w, d) => `<ellipse rx="${w}" ry="${d}"/>`;
// Practice uses the fourth channel for the shoreline. Positive is land.
bake("LinksRange", 200, 360, 2, [
  landscape()
    .spots.map((s) => group(100 + s.x, 340 - s.z, s.angle, ellipse(s.w, s.d)))
    .join(""),
  bunkers
    .map(([x, z, w, d, a]) =>
      group(
        100 + x,
        340 - z,
        a,
        `<g transform="scale(${w / 10} ${d / 5})">${path(sandShape)}</g>`,
      ),
    )
    .join(""),
  path(fairway),
  path(pond),
]);
bake("LinksPins", 200, 360, 2, [
  pins
    .map((p) => group(100 + p.x, 340 - p.z, 0, ellipse(p.radius, p.radius)))
    .join(""),
  traps.map(([x, y, a]) => group(x, y, a, path(sand))).join(""),
  path(grass),
  path("M0 0H200V360H0Z " + cliff),
]);
