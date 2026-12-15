import "./obstacles.test.js";
import { readShots } from "./records.js";
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { gunzipSync } from "node:zlib";
import {
  simulate, firstBounce,
  angle,
  makeCourse,
  autoPutts,
  blue,
  pars,
  dist,
  yard,
  foot,
  bag,
} from "./physics.js";
const grid = gunzipSync(fs.readFileSync(new URL("height.gz", import.meta.url)));
const course = makeCourse(
  JSON.parse(fs.readFileSync(new URL("layout.json", import.meta.url))),
  new Uint16Array(grid.buffer, grid.byteOffset, grid.length / 2),
);
const flat = { height: () => 0, surface: () => "fairway" };
const launch = { speed: 125, loft: 15, direction: 0, spin: 3200, axis: 8 };
const check = (a, b, tol = 0.002) =>
  assert.ok(Math.abs(a - b) <= tol, a + " vs " + b);
test("18 routes align to playable tee and green polygons and blue scorecard", () => {
  assert.equal(course.paths.length, 18);
  assert.equal(
    blue.reduce((a, b) => a + b),
    6802,
  );
  assert.equal(
    pars.reduce((a, b) => a + b),
    72,
  );
  for (let [i, path] of course.paths.entries()) {
    assert.equal(course.surface(path[0]), "tee");
    assert.equal(course.surface(path.at(-1)), "green");
    check(
      path.slice(1).reduce((sum, p, k) => sum + dist(p, path[k]) / yard, 0),
      blue[i],
      4,
    );
  }
});
test("flight.py reference on level ground, tilted spin, still air", () => {
  const shot = simulate(flat, [0, 0], 0, launch);
  check(shot.carry / yard, 183.54550301);
  check(shot.first[1] / yard, 7.1563208);
  check(shot.peak / foot, 60.20723021);
  check(shot.hang, 4.96531985);
  assert.ok(shot.total > shot.carry);
});
test("same air shot checks up sooner in sand, and headwind shortens carry", () => {
  const baseline = simulate(flat, [0, 0], 0, launch);
  const sand = simulate(
    { ...flat, surface: () => "bunker" },
    [0, 0],
    0,
    launch,
  );
  const windy = simulate(flat, [0, 0], 0, {
    ...launch,
    wind: 15,
    bearing: Math.PI,
  });
  check(sand.carry, baseline.carry);
  assert.ok(sand.total < baseline.total);
  assert.ok(windy.carry < baseline.carry);
});
test("downhill 7th, normal approach reaches green, overshoot enters ocean", () => {
  const p = course.paths[6],
    h = angle(p[0], p.at(-1));
  const wedge = { speed: 78, loft: 31, direction: 0, spin: 9100, axis: 0 };
  const good = simulate(course, p[0], h, wedge);
  assert.ok(good.carry > simulate(flat, p[0], h, wedge).carry);
  assert.equal(good.lie, "green");
  assert.ok(dist(good.end, p.at(-1)) < 3);
  assert.ok(simulate(course, p[0], h, { ...wedge, speed: 115 }).penalty);
});
test("each club on every tee produces a finite track ending on a known surface", () => {
  for (let path of course.paths)
    for (let [, speed, loft, spin] of bag) {
      let r = simulate(course, path[0], angle(...path), {
        ...launch,
        speed,
        loft,
        spin,
      });
      assert.ok(r.trace.flat().every(Number.isFinite));
      assert.ok(r.time > 0 && r.time < 30);
      assert.ok(r.trace.every((f, i) => i === 0 || f[0] >= r.trace[i - 1][0]));
      assert.equal(course.surface(r.end), r.lie);
    }
});
test("fixed putting boundaries and original launch limits", () => {
  assert.deepEqual(
    [0, 1, 10, 65, 66].map((x) => autoPutts(x * foot)),
    [0, 1, 2, 2, 3],
  );
  for (let fields of [
    { speed: NaN },
    { loft: -10 },
    { spin: -1 },
    { axis: 181 },
    { direction: 91 },
  ])
    assert.throws(() => simulate(flat, [0, 0], 0, { ...launch, ...fields }));
});
test("local launch import distinguishes normalized inputs and rejects missing, flagged and nonfinite rows", () => {
  const header =
    "normalized_ball_speed_mph,normalized_launch_angle_deg,normalized_launch_direction_deg,normalized_spin_rate_rpm,normalized_spin_axis_deg,reduced_accuracy,notes";
  const data = readShots(
    header +
      '\r\n125,15,0,3200,8,[],"test, swing"\r\n100,15,,3000,2,,x\n125,18,2,6000,0,low,x\nNaN,18,0,3255,2,,x',
  );
  assert.equal(data.kind, "Normalized");
  assert.equal(data.skipped, 3);
  assert.deepEqual(data.shots, [{ ...launch, index: 1 }]);
  assert.throws(() => readShots("name,speed\nfoo,123"));
});
test("captured launch accepts the same bounded flight profile as the native solver", () => {
  const aero = [0.2, 0.25, 0.05, 2, 4];
  const shot = simulate(flat, [0, 0], 0, { ...launch, aero });
  check(shot.carry / yard, 192.8615);
  check(shot.first[1] / yard, 9.01611);
  for (const invalid of [[], null, [0.2, 0.25, 0.05, 2, NaN], [1, 0, 0, 1, 1]]) {
    assert.throws(() => simulate(flat, [0, 0], 0, { ...launch, aero: invalid }), /profile/);
  }
});

test("first contact responds to descent and surviving backspin", () => {
  const speed = (down, backspin) => firstBounce("fairway", 22, down, backspin)[1];
  assert.ok(speed(18, 6) < speed(6, 6));
  assert.ok(speed(12, 14) < speed(12, 3));
  assert.equal(firstBounce("bunker", 22, 12, 6)[0], 0);
});

test("equal flat landings roll farthest on green, then fairway, rough and sand", () => {
  for (const [, speed, loft, spin] of bag) {
    const run = (type) => simulate({ ...flat, surface: () => type }, [0, 0], 0,
      { ...launch, speed, loft, spin });
    const [green, fairway, rough, sand] = ["green", "fairway", "rough", "sand"].map(run);
    for (const flight of [fairway, rough, sand]) {
      assert.deepEqual(flight.first, green.first);
      assert.equal(flight.hang, green.hang);
    }
    assert.ok(green.total > fairway.total && fairway.total > rough.total && rough.total > sand.total);
    assert.equal(run("bunker").total, sand.total);
    for (const type of ["deepRough", "vegetation", "tree", "bush"]) {
      const stopped = run(type);
      assert.equal(stopped.total, stopped.carry);
      assert.equal(stopped.penalty, false);
    }
  }
});

test("intercepting an obstacle during a hop or in flight ends horizontal motion", () => {
  const reference = simulate(flat, [0, 0], 0, launch);
  for (const limit of [25, reference.first[0] + 0.8]) {
    const course = { ...flat, obstacle: ([x], [next]) =>
      x < limit && next >= limit ? (limit - x) / (next - x) : null };
    const flight = simulate(course, [0, 0], 0, launch);
    check(flight.end[0], limit);
    check(flight.first[0], Math.min(limit, reference.first[0]));
    assert.ok(flight.trace.every((p, i) => !i || p[0] >= flight.trace[i-1][0]));
    assert.equal(flight.trace.at(-1)[0], flight.time);
    assert.equal(flight.lie, "fairway");
  }
});
