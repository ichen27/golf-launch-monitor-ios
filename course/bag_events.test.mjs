import test from "node:test";
import assert from "node:assert/strict";
import { bagEvent, labels } from "./bag_events.mjs";
import { bag, preset, solve } from "./engine/model.js";

const base = { id: "example", split: "dev", seed: 24, club: "Driver", teeMM: 35 };

test("scene generator matches the picker without extending the original bag", () => {
  assert.deepEqual(labels, [
    "PW", "GW", "SW", "LW",
    "PW 44°", "PW 46°", "PW 48°", "GW 50°", "GW 52°", "SW 54°", "SW 56°",
    "LW 58°", "LW 60°", "LW 62°", "LW 64°",
    "2 iron", "3 iron", "4 iron", "5 iron", "6 iron", "7 iron", "8 iron", "9 iron",
    "2 hybrid", "3 hybrid", "4 hybrid", "5 hybrid", "6 hybrid", "7 hybrid",
    "8 hybrid", "9 hybrid",
    "Driver", "3 wood", "4 wood", "5 wood", "6 wood", "7 wood", "8 wood", "9 wood",
  ]);
  assert.equal(Object.keys(bag).length, 13);
  assert.throws(() => preset("2 hybrid"), /Unknown/);
  const hybrid = bagEvent({ ...base, club: "2 hybrid" });
  const { trainingProfile, ...legacy } = hybrid.config;
  assert.throws(() => solve(legacy), /Unknown/);
  assert.throws(() => solve({ ...legacy, trainingProfile: "future" }), /Unknown/);
  assert.deepEqual(solve(structuredClone(hybrid.config)).path, hybrid.path);
  assert.equal(hybrid.assumedProfile.family, "hybrid");
  assert.ok(Math.abs(hybrid.diagnostics.headMassG - 233) < 1e-8);
  assert.notDeepEqual(hybrid.launch, bagEvent({ ...base, club: "2 iron" }).launch);
});

test("picker events have a single tee offset and land and roll at grade", () => {
  let seed = 100;
  for (const club of labels) {
    for (const teeMM of [0, 35, 102]) {
      const e = bagEvent({ ...base, club, teeMM, seed: seed++ });
      const gap = teeMM / 1000;
      assert.equal(e.club, club);
      assert.equal(e.delivery.club, club);
      assert.equal(e.teeMM, teeMM);
      assert.equal(e.config.teeMM, teeMM);
      if (club.endsWith("°"))
        assert.equal(e.assumedProfile.staticLoftDeg, Number(club.slice(3, 5)));
      assert.ok(e.carry > 0 && e.peak > 0 && e.launch.spin >= 0);
      assert.ok(e.diagnostics.energyLossJ >= 0 && e.diagnostics.momentumError < 1e-8);
      assert.ok(e.path.every((p, i) =>
        p.length === 5 && p.every(Number.isFinite) && p[3] >= -gap &&
        (!i || p[0] > e.path[i - 1][0])));
      assert.deepEqual(e.path[0].slice(0, 4), [0, 0, 0, 0]);
      assert.equal(e.path[e.first][3] + gap, 0);
      assert.equal(e.path.at(-1)[3] + gap, 0);
      assert.equal(e.path.at(-1)[4], 0);
      assert.equal(e.path[e.apex][3], e.peak);
    }
  }
  const ground = bagEvent({ ...base, teeMM: 0 });
  assert.ok(ground.delivery.height < -11 && ground.delivery.attack < 0);
  // Hold the strike constant to isolate the launch-height effect.
  const elevated = solve({ ...ground.config, teeMM: 102 });
  assert.deepEqual(elevated.launch, ground.launch);
  assert.ok(elevated.hang > ground.hang && elevated.carry > ground.carry);
});

test("one-millimetre increments, stable latent swings and input rejection", () => {
  for (let teeMM = 0; teeMM <= 102; teeMM++) {
    const e = bagEvent({ ...base, teeMM, club: labels[teeMM % labels.length] });
    assert.equal(e.path[e.first][3] + teeMM / 1000, 0);
  }
  const shot = bagEvent(base);
  const renamed = bagEvent({ ...base, split: "test", id: "different" });
  assert.deepEqual(renamed.delivery, shot.delivery);
  assert.deepEqual(renamed.path, shot.path);
  const other = bagEvent({ ...base, seed: "new-example" });
  for (const field of ["clubSpeed", "dynamicLoft", "path", "side", "height"])
    assert.notEqual(other.delivery[field], shot.delivery[field]);
  for (const teeMM of [-1, 103, 0.5, Infinity, NaN, "35", null, undefined]) {
    assert.throws(() => bagEvent({ ...base, teeMM }), /under the ball/);
    assert.throws(() => solve({ ...shot.config, teeMM }), /clearance/);
  }
  for (const club of ["7 Iron", "prototype", "GW 46°", "2 wood", "", null])
    assert.throws(() => bagEvent({ ...base, club }), /picker/);
  for (const seed of [-1, 0.5, NaN, false, "", null, {}, Number.MAX_SAFE_INTEGER + 1])
    assert.throws(() => bagEvent({ ...base, seed }), /seed/);
  for (const change of [{ id: " " }, { split: "holdout" }])
    assert.throws(() => bagEvent({ ...base, ...change }), /partition/);
});
