import "../bag_events.test.mjs";
import "../engine/spin-pilot.test.js";
import "../engine/mechanics.test.js";
import "../engine/engine.test.js";
import "./contact.test.js";
import "./contactData.test.js";
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { pins, landing, shots, rangeLanding } from "./model.js";
import {
  landscape,
  teeCamera,
  teeLabelOffset,
  yardageRows,
} from "./terrain.js";
const data = JSON.parse(
  fs.readFileSync(
    new URL("../../Unity/Assets/Resources/Cove.json", import.meta.url),
  ),
);
const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-5, a + " != " + b);

test("pin numbers are radial yards and target circles fit without overlap", () => {
  assert.deepEqual(
    pins.map((p) => p.yd),
    [50, 75, 100, 125, 150, 175, 200, 225, 250, 300],
  );
  for (const p of pins) {
    near(Math.hypot(p.x, p.z), p.yd);
    assert.ok(Math.abs(p.x) + p.radius < 100 && p.z + p.radius < 340);
    for (const q of pins)
      if (q !== p)
        assert.ok(Math.hypot(p.x - q.x, p.z - q.z) > p.radius + q.radius);
    for (const t of data.trees)
      assert.ok(Math.hypot(p.x - t.x, p.z - t.z) > p.radius + t.w);
  }
});

test("Unity data matches the SwingScope flight model through first impact", () => {
  const packed = (object) =>
    JSON.parse(
      JSON.stringify(object, (_, n) =>
        typeof n === "number" ? +n.toFixed(5) : n,
      ),
    );
  assert.deepEqual(data.pins, packed(pins));
  assert.deepEqual(data.shots, packed(shots()));
  for (const shot of data.shots) {
    assert.ok(shot.points.length > 2);
    near(shot.points.at(-1).z, shot.carry);
    for (let i = 1; i < shot.points.length; i++) {
      assert.ok(shot.points[i].t > shot.points[i - 1].t);
      assert.ok(shot.points[i].z > shot.points[i - 1].z);
    }
  }
});

test("every green is reachable and a right miss counts against the selected pin", () => {
  for (const pin of pins) {
    assert.ok(data.shots.some((s) => landing(pin, s.carry, 0).hit));
    const p = landing(pin, pin.yd, 0);
    near(p.miss, 0);
    assert.ok(landing(pin, pin.yd, 5).x > p.x);
  }
  assert.equal(landing(pins[4], 150, 8).hit, false);
  assert.equal(landing(pins[4], 150, -8).hit, false);
  assert.equal(landing(pins[5], 174.54189, -1).miss.toFixed(1), "3.1");
});

test("range measures lateral miss from a fixed centerline, independently of carry", () => {
  for (const { carry } of data.shots) {
    near(rangeLanding(carry, 0).x, 0);
    near(rangeLanding(carry, 0).z, carry);
    const left = rangeLanding(carry, -8),
      right = rangeLanding(carry, 8);
    assert.ok(left.x < 0 && right.x > 0);
    near(left.x, -right.x);
    near(Math.hypot(right.x, right.z), carry);
    assert.ok(right.x < 82 && right.z < 325);
  }
  near(rangeLanding(200, 30).x, 100);
});

test("all 25-yard labels fall on the corresponding downrange map row", () => {
  const rows = yardageRows();
  assert.equal(rows.length, 13);
  rows.forEach(({ yards, row, major }, i) => {
    assert.equal(yards, (i + 1) * 25);
    assert.equal(row, 340 - rangeLanding(yards, 0).z);
    assert.equal(major, yards % 50 === 0);
  });
});

test("near markers form one vertical column in the tee camera", () => {
  const { height, back, look } = teeCamera;
  const tilt = Math.atan2(height, look + back);
  const screenX = (z) =>
    teeLabelOffset(z) / ((z + back) * Math.cos(tilt) + height * Math.sin(tilt));
  for (const z of [100, 150, 200]) near(screenX(z), screenX(50));
});

test("the hollow ends before the shortest preset lands and no bank clips a shot", () => {
  const { heights, woods, spots } = landscape();
  assert.equal(heights.length, 101 * 181);
  assert.deepEqual(data.heights, heights);
  assert.ok(Math.max(...heights) > 5);
  assert.ok(heights[160 * 101 + 50] < -1.5);
  assert.ok(
    Math.min(...data.shots.map((s) => rangeLanding(s.carry, 8).z)) > 32,
  );
  for (const { x, y, z } of [...woods, ...spots]) {
    const i = ((340 - z) / 2) * 101 + (100 + x) / 2;
    assert.equal(+y.toFixed(3), heights[i]);
  }
  // Each point between grid vertices lies on a triangle. Check all four
  // corners of every cell intersected by an allowed heading up to 325 yd.
  for (let row = 7; row <= 170; row++) {
    const maxZ = 340 - 2 * row;
    const halfWidth = Math.ceil((maxZ * Math.tan((8 * Math.PI) / 180)) / 2);
    for (let column = 50 - halfWidth; column <= 50 + halfWidth; column++) {
      const i = row * 101 + column;
      for (const vertex of [i, i + 101]) {
        const z = 340 - 2 * Math.floor(vertex / 101);
        if (z >= 32 || z <= 6) assert.equal(heights[vertex], 0);
        else assert.ok(heights[vertex] <= 0);
      }
    }
  }
});

import { contact, controls, profiles, stock } from "./impact.js";
import { labLaunch, labShot, presets } from "./lab.js";
import { preset, solve } from "../engine/model.js";
import { ballRadius, yard } from "../scale.js";

test("Shot Lab matches Physics Lab from impact to rest on a level fairway", () => {
  const compare = (setup, config) => {
    const shot = labShot(setup);
    const reference = solve(config);
    assert.deepEqual(shot.launch, reference.launch);
    near(shot.carry / yard, reference.carry);
    near(shot.first[1] / yard, reference.offline);
    near(shot.hang, reference.hang);
    near(shot.total / yard, reference.total);
    near(shot.time, reference.rest);
    near(shot.peak, reference.peak);
    const points = reference.path.map(([t, x, y, z]) => [t, x, y, z + ballRadius]);
    assert.deepEqual(shot.trace, points);
  };
  compare(stock("7 iron"), preset("7 Iron"));
  for (const [shape, club] of [
    ["Draw", "7 Iron"], ["Fade", "7 Iron"], ["Hook", "Driver"],
    ["Slice", "Driver"], ["Chip", "Sand wedge"],
  ]) compare(presets[shape], preset(club, shape));

  const driver = preset("Driver");
  const edits = { path: 4, face: -2, attack: 1, side: 15, height: -5 };
  Object.assign(driver.delivery, edits, { clubSpeed: 99, dynamicLoft: 13 });
  compare({ ...stock("Driver"), ...edits, speed: 99, loft: 13 }, driver);
});

test("Shot Lab presets and stock clubs produce repeatable finite tracks", () => {
  for (const setup of [...Object.values(presets), ...Object.keys(profiles).map(stock)]) {
    const flight = labShot(setup);
    assert.deepEqual(flight, labShot(setup));
    assert.ok(flight.trace.flat().every(Number.isFinite));
    assert.ok(flight.hang > 0 && flight.hang <= flight.time);
    for (const [key, [, min, max]] of Object.entries(controls))
      assert.ok(setup[key] >= min && setup[key] <= max);
  }
  assert.ok(labShot(presets.Stinger).peak < labShot(presets["High ball"]).peak);
  assert.ok(labLaunch(presets.Flop).loft > 50);
  assert.ok(labShot(presets["Flighted wedge"]).peak < labShot(stock("SW")).peak);
});

test("face and path independently change the start line and spin", () => {
  const base = stock("Driver");
  const open = labLaunch({ ...base, face: 5 });
  const outward = labLaunch({ ...base, path: 5 });
  assert.ok(open.direction > outward.direction && outward.direction > 0);
  assert.ok(open.axis > 0 && outward.axis < 0);
  near(labLaunch({ ...base, face: -5, path: -5 }).axis, 0);
  near(labShot(presets.Hook).first[1], -labShot(presets.Slice).first[1]);
  assert.ok(labShot(presets.Hook).first[1] < -15);
  assert.ok(labShot(presets["Far right"]).first[1] > 70);
  assert.ok(labShot(presets["Far left"]).first[1] < -70);
});

test("dragging across the face changes efficiency, curvature and spin", () => {
  const base = stock("Driver");
  const toe = labLaunch({ ...base, ...contact(1,0) });
  const heel = labLaunch({ ...base, ...contact(-1,0) });
  assert.ok(toe.speed < labLaunch(base).speed);
  assert.ok(toe.axis < 0 && heel.axis > 0);
  near(toe.axis, -heel.axis);
  assert.ok(labLaunch({ ...base, height: 10 }).spin < labLaunch({ ...base, height: -10 }).spin);
  for (let x = -2; x <= 2; x += .1)
    for (let y = -2; y <= 2; y += .1)
      assert.ok(Number.isFinite(labLaunch({ ...base, ...contact(x,y) }).speed));
});

test("speed, attack and invalid deliveries are handled explicitly", () => {
  const base = stock("Driver");
  assert.ok(labShot({ ...base, speed: 80 }).carry < labShot(base).carry);
  assert.ok(labLaunch({ ...base, attack: -5 }).spin > labLaunch(base).spin);
  assert.throws(() => labLaunch({ ...base, speed: NaN }));
  assert.throws(() => labLaunch({ ...base, loft: 75, attack: -15, face: -30, path: 20 }));
  assert.throws(() => labLaunch({ ...base, side: 40 }));
});
