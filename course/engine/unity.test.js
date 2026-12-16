import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";
import assert from "node:assert/strict";
import { bag, simulate } from "../physics.js";
import { launch } from "./unity.js";

const script = readFileSync(new URL("../../Unity/Assets/Resources/DimplePhysics.txt", import.meta.url), "utf8");
const player = runInNewContext(script + "\nUnityPhysics");

test("Unity practice uses the packaged game engine, terrain, wind and exact contacts", () => {
  const start = [-12, 40], east = 0.6, south = -0.8;
  const course = {
    height: ([x, y]) => 7 + 0.02 * x + 0.1 * Math.cos(y / 5),
    surface: ([x]) => x < 32 ? "water" : x > 90 ? "green" : "bunker",
  };
  const sample = (x, y, lie) => (lie ? course.surface : course.height)([x, y]);
  for (const [, speed, loft, spin] of bag) {
    const params = [sample, ...start, east, south, speed, loft, spin, -5, 0, 9];
    const data = player.launch(...params);
    assert.deepEqual([...data], [...launch(...params)]);
    const result = simulate(course, start, Math.atan2(south, east), {
      speed, loft, spin, direction: 0, axis: 9, wind: 5, bearing: Math.PI,
    });
    const [impact, carry, total, peak] = data;
    assert.deepEqual([carry, total, peak], [result.carry, result.total, result.peak]);
    const xyz = ([, x, y, z]) => [x, z, -y];
    assert.deepEqual([...data.slice(4, 7)], xyz(result.trace[0]));
    assert.deepEqual([...data.slice(4 + 3 * impact, 7 + 3 * impact)],
      xyz(result.trace.find(([seconds]) => seconds === result.hang)));
    assert.deepEqual([...data.slice(-3)], xyz(result.trace.at(-1)));
    assert.equal(impact, Math.round(result.hang / 0.03));
    assert.equal(data.length, 4 + 3 * (1 + impact + Math.round((result.time - result.hang) / 0.04)));
    assert.ok(data.every(Number.isFinite));
  }
});

test("Unity club selection stays on the same flat fairway as a terrain callback", () => {
  const args = [0, 0, 0, -1, 110.0514745, 20.6921565, 4135.12866, 0, 0, 0];
  const shot = player.launch(0, ...args);
  assert.deepEqual([...shot], [...player.launch((x, y, lie) => lie ? "fairway" : 0, ...args)]);
  assert.ok(Math.abs(shot[1] / 0.9144 - 164.7631) < 0.001);
  assert.ok(Math.abs(shot[2] / 0.9144 - 190.0724) < 0.001);
});

test("Unity accepts a rotated 50 mph vector at float precision and rejects excess wind", () => {
  const inputs = [0, 0, 0, 0, -1, 115, 18, 5600];
  for (let i = 0; i < 24; i++) {
    const angle = i * Math.PI / 12;
    const wx = Math.fround(50 * Math.cos(angle)), wy = Math.fround(50 * Math.sin(angle));
    assert.ok(player.launch(...inputs, wx, wy, 0).every(Number.isFinite));
  }
  assert.throws(() => player.launch(...inputs, 50.01, 0, 0), /Invalid launch/);
});
