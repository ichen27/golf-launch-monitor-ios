import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { angle, makeCourse, bag, blue, pars, simulate } from "./physics.js";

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
