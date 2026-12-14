import { test } from "node:test";
import { courseProjection, pathTo } from "./display.js";
import { courseCameraTravel, playback } from "./playback.js";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import * as scale from "./scale.js";
import { angle, dist, inside, move, makeCourse, bag, blue, pars, simulate } from "./physics.js";

const read = (name) => readFileSync(new URL(name, import.meta.url));
const resource = (name) => read("../Unity/Assets/Resources/" + name);
const player = JSON.parse(resource("Pebble.json"));
const layout = JSON.parse(read("layout.json"));
const grid = gunzipSync(read("height.gz"));
const course = makeCourse(
  layout,
  new Uint16Array(grid.buffer, grid.byteOffset, grid.length / 2),
);
const pair = ({ x, y }) => [x, y];

test("Unity preserves the terrain samples, surface order, holes and clubs", () => {
  assert.deepEqual(resource("PebbleDEM.bytes"), read("height.gz"));
  assert.equal(player.width, course.w);
  assert.equal(player.height, course.h);
  assert.deepEqual(
    player.holes.map((h) => h.route.map(pair)),
    layout.paths,
  );
  assert.deepEqual(
    player.holes.map((h) => h.yards),
    blue,
  );
  assert.deepEqual(
    player.holes.map((h) => h.par),
    pars,
  );
  assert.deepEqual(
    player.clubs.map((c) => [c.name, c.speed, c.loft, c.spin]),
    bag,
  );
  assert.deepEqual(
    player.areas.map((a) => [a.type, a.rings.map((r) => r.points.map(pair))]),
    Object.entries(layout.layers)
      .flatMap(([type, areas]) => areas.map((rings) => [type, rings]))
      .reverse(),
  );
});

test("Unity player fixtures match current browser trajectories for all 234 tee shots", () => {
  for (const [i, path] of layout.paths.entries()) {
    const heading = angle(path[0], path.at(-1));
    for (const [j, club] of player.clubs.entries()) {
      const shot = simulate(course, path[0], heading, {
        ...club,
        axis: 0,
        direction: 0,
      });
      assert.ok(
        Math.abs(shot.carry - player.holes[i].carries[j]) < 1e-5,
        `Hole ${i + 1} ${club.name}`,
      );
    }
  }
});

function contours(name, width, height, scale) {
  const bytes = gunzipSync(resource("Links" + name + ".bytes"));
  assert.equal(bytes.length, width * height * scale * scale * 4);
  return (x, y, channel) => {
    const col = Math.floor(x * scale);
    const row = Math.floor(y * scale);
    return (bytes[4 * (col + row * width * scale) + channel] - 128) / 32;
  };
}

test("the same equipment dimensions reach Unity, the native tracker and the course", () => {
  const unity = read("../Unity/Assets/GolfFlight.cs").toString();
  const prefab = read("../Unity/Assets/CoastalKit/Generated/Prefabs/Pearl Ball.prefab").toString();
  const native = read("../iOS/Core/Calibration.swift").toString();
  const root = prefab.split("m_Father: {fileID: 0}")[0].split("m_LocalScale: ").at(-1);
  const axes = root.match(/[xyz]: ([\d.]+)/g).map(s => Number(s.slice(3)));
  assert.equal(axes.length, 3);
  for (const axis of axes) assert.ok(Math.abs(axis * scale.yard - scale.ballDiameter) < 1e-7);
  assert.equal(scale.ballDiameter, .04267);
  assert.equal(scale.cupRadius * 2, .108);
  assert.equal(Number(native.match(/let radius = ([\d.]+)/)[1]), scale.ballRadius);
  for (const name of ["ballDiameter", "cupRadius", "poleHeight", "poleDiameter",
    "flagWidth", "flagHeight", "markerDiameter"]) {
    const field = name[0].toUpperCase() + name.slice(1);
    assert.equal(Number(unity.match(new RegExp(field + " = ([0-9.]+)f"))[1]), scale[name], name);
  }
  // A second scale assignment in a playback path previously undid the authored dimensions.
  for (const path of ["SwingScopePlayer", "CoveRange", "PebblePlay", "PebbleWorld", "Tour/TourWorld"])
    assert.doesNotMatch(read("../Unity/Assets/" + path + ".cs").toString(), /ball\.localScale\s*=/);
  for (const path of ["scene.js", "range/play.js", "tracer.js"])
    assert.doesNotMatch(read(path).toString(), /ball\.scale\b/);
});

test("mapped fairways, greens and bunkers preserve real-world dimensions", () => {
  const { paths, layers } = layout;
  function area(ring) {
    return Math.abs(ring.reduce((sum, [x, y], i) => {
      const [a, b] = ring[(i + 1) % ring.length];
      return sum + x * b - y * a;
    }, 0)) / 2;
  }
  const greens = paths.map(path => layers.green.find(([ring]) => inside(path.at(-1), ring)));
  const squareFeet = greens.map(([outer, ...holes]) =>
    (area(outer) - holes.reduce((sum, ring) => sum + area(ring), 0)) / scale.foot ** 2);
  // Published approximate dimensions and measurement conventions in docs/GOLF-SCALE.md.
  const mean = squareFeet.reduce((sum, size) => sum + size, 0) / greens.length;
  assert.ok(Math.abs(mean - 3500) < 350);
  const pin = paths[17].at(-1);
  const nearby = layers.bunker.filter(([ring]) => ring.some(p => dist(p, pin) < 30));
  const span = Math.max(...nearby.map(([ring]) =>
    Math.max(...ring.map(p => Math.max(...ring.map(q => dist(p, q))))))) / scale.yard;
  assert.ok(Math.abs(span - 140) < 7);

  // Cross-sections perpendicular to the route, 250 yd from each par 4 and 5 tee.
  const cut = contours("Course", player.width, player.height, 1);
  const widths = [];
  for (const [i, path] of paths.entries()) {
    if (pars[i] === 3) continue;
    let remaining = 250 * scale.yard, j = 1;
    while (dist(path[j - 1], path[j]) < remaining) {
      remaining -= dist(path[j - 1], path[j]);
      j++;
    }
    const bearing = angle(path[j - 1], path[j]);
    const centre = move(path[j - 1], bearing, remaining);
    const [ring] = layers.fairway.find(([r]) => inside(centre, r));
    function width(onFairway) {
      let yards = 0;
      for (const side of [-1, 1]) {
        for (let k = 0; k < 1000; k++) {
          const p = move(centre, bearing + side * Math.PI / 2, k * scale.yard / 10);
          if (!onFairway(p)) break;
          yards += .1;
        }
      }
      return yards;
    }
    const model = width(p => inside(p, ring));
    const rendered = width(([x, y]) => cut(x, y, 2) < 0);
    assert.ok(Math.abs(model - rendered) < 2, `Hole ${i + 1}: ${model} vs ${rendered}`);
    widths.push(model);
  }
  assert.equal(widths.length, 14);
  assert.ok(Math.abs(widths.reduce((a, b) => a + b) / widths.length - 43) < 5);
});

test("Tour contours use the same course coordinates as the lie model", () => {
  const cut = contours("Course", player.width, player.height, 1);
  for (const hole of player.holes) {
    const tee = hole.route[0],
      pin = hole.route.at(-1);
    assert.ok(cut(tee.x, tee.y, 3) < 0);
    assert.ok(cut(pin.x, pin.y, 0) < 0);
  }
  let samples = 0;
  for (let y = 0.5; y < player.height; y += 5) {
    for (let x = 0.5; x < player.width; x += 5) {
      const bed = cut(x, y, 1);
      if (Math.abs(bed) > 0.75 && bed < 3 && course.height([x, y]) > 2) {
        assert.equal(bed < 0, course.surface([x, y]) === "bunker");
        samples++;
      }
    }
  }
  assert.ok(samples > 250);
});

test("Tour practice cuts keep every target, pond and ocean on the correct side", () => {
  const { pins, spots } = JSON.parse(resource("Cove.json"));
  const range = contours("Range", 200, 360, 2);
  const drill = contours("Pins", 200, 360, 2);
  for (const p of pins) {
    assert.ok(drill(100 + p.x, 340 - p.z, 0) < -3);
    assert.ok(drill(100 + p.x, 340 - p.z, 3) > 0);
    assert.ok(drill(100 + p.x + p.radius + 1, 340 - p.z, 0) > 0);
  }
  for (const p of spots) assert.ok(range(100 + p.x, 340 - p.z, 0) < -3);
  assert.ok(range(113, 307, 1) < -1);
  assert.ok(range(139, 280, 3) < 0);
  assert.ok(drill(195, 255, 3) < 0);
  for (const field of [range, drill]) assert.ok(field(100, 340, 3) > 3);
});

test("native overhead markers and tap coordinates match the Unity camera on all holes", () => {
  for (const {route} of player.holes) {
    const tee = pair(route[0]), pin = pair(route.at(-1));
    const {point, back} = courseProjection(tee, pin);
    const span = Math.max(154, Math.hypot(pin[0]-tee[0], pin[1]-tee[1]) * 1.25);
    const h = angle(tee, pin);
    for (const direction of [h, h + Math.PI / 2]) {
      const pixels = dist(point(tee), point(move(tee, direction, 20)));
      assert.ok(Math.abs(pixels - 20 * 700 / span) < 1e-7);
    }
    for (const {x, y} of route) {
      const [px, py] = point([x, y]);
      const [east, south] = back(px, py);
      assert.ok(Math.hypot(east-x, south-y) < 1e-7);
      const dx = x - (tee[0]+pin[0])/2, dy = y - (tee[1]+pin[1])/2;
      assert.ok(Math.abs(px/408 - (.5 + (700/408)*(dy*Math.cos(h)-dx*Math.sin(h))/span)) < 1e-7);
      assert.ok(Math.abs(py/700 - (.5 - (dx*Math.cos(h)+dy*Math.sin(h))/span)) < 1e-7);
    }
    assert.ok(point(pin)[1] < point(tee)[1]);
  }
});

test("native tracer follows the saved clock on long flights, seeks and roll", () => {
  const trace = Array.from({length: 2001}, (_, i) => [i/100, i, -i, i/2]);
  const flight = {time: 20, trace};
  for (const t of [0, 12.123, 20, 4.567, 0]) {
    const sample = playback(flight, t);
    const path = pathTo(flight, sample);
    assert.ok(path.length <= 600);
    assert.deepEqual(path.slice(-3), sample.frame.slice(1));
    for (let i = 0; i < path.length; i += 3) assert.ok(path[i] <= t*100+1e-6);
  }
  assert.deepEqual(pathTo(null, null), []);
});

test("course camera gives the ball a head start and trails the curved path through seeks", () => {
  const shot = {hang: 6, time: 8, trace: [
    [0, 500, 300, 10], [1, 560, 298, 21], [3, 650, 310, 32],
    [6, 710, 330, 12], [8, 721, 334, 11],
  ]};
  const at = t => courseCameraTravel(shot, t);
  assert.deepEqual(at(.7), [0, 0, 0]);
  assert.ok(at(1)[0] > 0 && at(1)[0] < 12);
  assert.deepEqual(at(4), [150, 10, 22]);
  assert.deepEqual(at(6), at(8));
  assert.ok(at(8)[0] < 210);
  assert.deepEqual(at(3), [105, 4, 16.5]);
  assert.deepEqual(at(0), [0, 0, 0]);
});

test("short chips shorten the camera delay and never track ahead of the ball", () => {
  for (const hang of [0, .3, .9, 2, 3.6, 7]) {
    const shot = {hang, time: 8, trace: [[0, 0, 0, 0], [8, 80, 0, 0]]};
    let last = 0;
    for (let i = 0; i <= 100; i++) {
      const t = hang * i / 100;
      const [x] = courseCameraTravel(shot, t);
      assert.ok(x >= last && x <= t * 10);
      if (hang && i === 50) assert.ok(x > 0 && x < t * 10);
      last = x;
    }
  }
});
