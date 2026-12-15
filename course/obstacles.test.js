import assert from "node:assert/strict";
import { test } from "node:test";
import { courseTreeStops, rangeTreeStops, treeStops } from "./obstacles.js";
import { rangeStroke } from "./rangeSession.js";
import { ballRadius, yard } from "./scale.js";

const near = (actual, expected) =>
  assert.ok(Number.isFinite(actual) && Math.abs(actual - expected) < 1e-7,
    `Expected ${expected}, got ${actual}`);

test("swept ball stops at the first trunk even when a step crosses two trees", () => {
  const hit = treeStops([[7, 0, 10], [3, 0, 10]]);
  const radius = 0.3 + ballRadius;
  near(hit([0, 0], [10, 0], 0, 0), (3 - radius) / 10);
  near(hit([10, 0], [0, 0], 4, 4), (3 - radius) / 10);
  assert.equal(hit([0, 0.4], [10, 0.4], 0, 0), null);
  assert.equal(hit([3 - radius, 0], [0, 0], 0, 1), null);
  assert.equal(hit([3, 0], [2, 0], 0, 0), null);
});

test("trunk height applies only during the horizontal crossing", () => {
  const hit = treeStops([[5, 0, 10]]);
  assert.equal(hit([0, 0], [10, 0], 11, 11), null);
  assert.equal(hit([0, 0], [10, 0], 0, 30), null);
  assert.equal(hit([0, 0], [10, 0], 30, 0), null);
  near(hit([0, 0], [10, 0], 20, 0), 0.5);
  near(hit([5, 0], [5, 0], 20, 0), 0.5);
});

test("course checks only the grove loaded for the active Unity hole", () => {
  const hit = courseTreeStops([[20, 260, 8], [20, 261, 8]], [[20, 0], [20, 100]]);
  near(hit([19, 260], [21, 260], 1, 1), (1 - 0.24 - ballRadius) / 2);
  assert.equal(hit([19, 261], [21, 261], 0, 0), null);
});

test("range trees use right and downrange yards, with height converted once", () => {
  const hit = rangeTreeStops([{x: -8, z: 100, h: 10}]);
  const from = [99 * yard, -8 * yard], to = [101 * yard, -8 * yard];
  near(hit(from, to, 0, 0), (yard - 0.3 * yard - ballRadius) / (2 * yard));
  assert.equal(hit(from, to, 9.2, 9.2), null);
});

test("range strokes stop in flight or after landing and pin scoring uses first contact", () => {
  const preset = {club: "Driver", speed: 158, power: 100};
  const trunk = rangeTreeStops([{x: 0, z: 12, h: 20}]);
  const blocked = rangeStroke("short", null, 0, preset, null, 0, trunk).shot;
  near(blocked.carry, 12 * yard - 0.42 - ballRadius);
  near(blocked.total, blocked.carry);
  assert.equal(blocked.lie, "fairway");
  assert.equal(blocked.penalty, false);

  const open = rangeStroke("open", null, 0, preset, null, 0).shot;
  const pin = {x: 0, z: open.carry / yard, yd: open.carry / yard, radius: 13};
  const beyond = treeStops([[open.carry + 0.75, 0, 10]]);
  const {shot, mark} = rangeStroke("pin", pin, 0, preset, null, 0, beyond);
  near(shot.carry, open.carry);
  near(shot.total, open.carry + 0.75 - 0.3 - ballRadius);
  assert.equal(mark.hit, true);
  assert.deepEqual(mark.end, shot.first);
});
