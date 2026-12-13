// Build the native player's course from the same ODbL polygons and USGS grid as the web edition.
import { readFileSync, writeFileSync } from "node:fs";
import { crc32, deflateSync, gunzipSync } from "node:zlib";
import { Resvg } from "@resvg/resvg-js";
import {
  makeCourse,
  angle,
  dist,
  simulate,
  pars,
  blue,
  bag,
} from "./physics.js";

const read = (name) => readFileSync(new URL(name, import.meta.url));
const write = (name, data) =>
  writeFileSync(
    new URL("../Unity/Assets/Resources/" + name, import.meta.url),
    data,
  );
const geo = JSON.parse(read("layout.json"));
const dem = read("height.gz");
const raw = gunzipSync(dem);
const c = makeCourse(
  geo,
  new Uint16Array(raw.buffer, raw.byteOffset, raw.length / 2),
);
const point = ([x, y]) => ({ x, y });
const clubs = bag.map(([name, speed, loft, spin]) => ({
  name,
  speed,
  loft,
  spin,
}));
const holes = geo.paths.map((p, i) => ({
  route: p.map(point),
  par: pars[i],
  yards: blue[i],
  // Independent reference values for the player test, never used to drive play.
  carries: clubs.map(
    (club) =>
      simulate(c, p[0], angle(p[0], p.at(-1)), {
        ...club,
        direction: 0,
        axis: 0,
      }).carry,
  ),
}));
const colors = {
  fairway: "#80ab54",
  tee: "#8bb65d",
  green: "#a8cb69",
  bunker: "#f7dfab",
};
const areas = [];
let svg = '<rect width="2300" height="2200" fill="#4e743e"/>';
for (const [type, list] of Object.entries(geo.layers)) {
  for (const rings of list) {
    const xs = rings[0].map((p) => p[0]),
      ys = rings[0].map((p) => p[1]);
    areas.unshift({
      type,
      left: Math.min(...xs),
      right: Math.max(...xs),
      top: Math.min(...ys),
      bottom: Math.max(...ys),
      rings: rings.map((r) => ({ points: r.map(point) })),
    });
    const path = rings.map((r) => "M" + r.join("L") + "Z").join("");
    const edge =
      type === "green"
        ? 'stroke="#669346" stroke-width="3.6"'
        : type === "bunker"
          ? 'stroke="#716139" stroke-width="1.3"'
          : "";
    svg += `<path d="${path}" fill-rule="evenodd" ${edge} fill="${colors[type]}"/>`;
  }
}
const atlas = new Resvg(
  `<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="3918" viewBox="0 0 2300 2200" preserveAspectRatio="none">${svg}</svg>`,
).render();
write("PebbleTurf.png", atlas.asPng());
write("PebbleDEM.bytes", dem);
const tex = atlas.pixels;
// Tree anchors stay clear of the line of play, tees, greens and sand.
let seed = 24;
function random() {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return seed / 4294967296;
}
const trees = [];
for (let i = 0; i < 12000; i++) {
  const x = Math.round(random() * 2300),
    y = Math.round(random() * 2200);
  const h = c.height([x, y]);
  if (h < 6 || c.surface([x, y]) !== "rough") continue;
  let near = Infinity;
  for (const path of geo.paths)
    for (let j = 1; j < path.length; j++) {
      const [a, b] = path[j - 1],
        dx = path[j][0] - a,
        dy = path[j][1] - b;
      const t = Math.min(
        1,
        Math.max(0, ((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy)),
      );
      near = Math.min(near, Math.hypot(x - a - t * dx, y - b - t * dy));
    }
  if (near < 42 || near > 175 || dist([x, y], geo.paths[6][1]) < 95) continue;
  trees.push({ x, y: h, z: -y, h: 7 + random() * 10, w: 3 + random() * 4 });
}
write(
  "Pebble.json",
  JSON.stringify({ width: c.w, height: c.h, holes, areas, clubs, trees }),
);

// One north-independent chart per hole. Pin is up, tee down. Same transform as PebbleMap.
const width = 1800,
  height = 1800,
  stride = width * 3 + 1;
const pixels = Buffer.alloc(stride * height);
geo.paths.forEach((path, i) => {
  const a = path[0],
    b = path.at(-1),
    d = dist(a, b),
    dx = (b[0] - a[0]) / d,
    dy = (b[1] - a[1]) / d;
  const size = Math.max(d * 1.25, 154);
  for (let row = 0; row < 600; row++)
    for (let col = 0; col < 300; col++) {
      const u = ((col - 150) * size) / 600,
        v = ((300 - row) * size) / 600 + d / 2;
      const x = a[0] + dx * v - dy * u,
        y = a[1] + dy * v + dx * u;
      const k =
        (((i / 6) | 0) * 600 + row) * stride + 1 + ((i % 6) * 300 + col) * 3;
      const z = c.height([x, y]);
      const j =
        4 *
        (Math.floor((y * 3918) / 2200) * 4096 + Math.floor((x * 4096) / 2300));
      const shade =
        1 +
        Math.max(-0.18, Math.min(0.16, (c.height([x + 1, y + 1]) - z) * 0.65));
      const rgb =
        z < 1.05
          ? [28, 98, 121]
          : z < 2.2
            ? [76, 157, 164]
            : tex.subarray(j, j + 3);
      for (let m = 0; m < 3; m++) pixels[k + m] = Math.min(255, rgb[m] * shade);
    }
});
function word(n) {
  const b = Buffer.alloc(4);
  b.writeUInt32BE(n);
  return b;
}
function chunk(tag, body) {
  const data = Buffer.concat([Buffer.from(tag), body]);
  return Buffer.concat([word(body.length), data, word(crc32(data))]);
}
write(
  "PebbleMaps.png",
  Buffer.concat([
    Buffer.from("89504e470d0a1a0a", "hex"),
    chunk(
      "IHDR",
      Buffer.concat([word(width), word(height), Buffer.from([8, 2, 0, 0, 0])]),
    ),
    chunk("IDAT", deflateSync(pixels)),
    chunk("IEND", Buffer.alloc(0)),
  ]),
);
