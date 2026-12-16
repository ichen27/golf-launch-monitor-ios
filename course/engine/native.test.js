import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { flight } from "./flight.js";
import { bag, preset, solve } from "./model.js";

const script = readFileSync(
  new URL("../../iOS/Fixtures/NativePhysics.js", import.meta.url),
  "utf8",
);
const native = runInNewContext(script + "\nNativePhysics");

test("The shipped phone adapter matches Physics Lab impact and first landing across the bag", () => {
  for (const club of Object.keys(bag)) {
    const config = preset(club, "Draw");
    const { clubSpeed, path, attack, face, dynamicLoft } = config.delivery;
    const { launch } = solve(config);
    const impact = JSON.parse(native.impact(club, clubSpeed, path, attack, face, dynamicLoft));
    assert.deepEqual(impact, {
      mph: launch.speed,
      elevation: launch.loft,
      direction: launch.direction,
      rpm: launch.spin,
      axis: launch.axis,
    });
    for (const aero of [[0.21, 0.18, 0.1, 1.6, 3], [0.2, 0.25, 0.05, 2, 4]]) {
      const r = JSON.parse(native.project(launch, aero));
      const f = flight(launch, { aero });
      assert.equal(r.carryYards, f.carry);
      assert.equal(r.sideYards, f.offline);
      assert.equal(r.peakFeet, f.peak / 0.3048);
      assert.equal(r.seconds, f.hang);
      assert.equal(r.landingAngle, f.landingAngle);
      assert.deepEqual(r.points[0], [0, 0, 0]);
      assert.deepEqual(r.points.at(-1), f.path[f.first].slice(1, 4));
      assert.equal(r.points.length, 1 + Math.ceil(f.hang / r.stepSeconds));
    }
  }
});

test("The phone adapter rejects unsupported deliveries and invalid flight profiles", () => {
  const { launch } = solve(preset());
  assert.throws(() => native.impact("Unknown", 84, 2, -4, 0, 28));
  assert.throws(() => native.project(launch, []));
  assert.throws(() => native.project({ ...launch, speed: NaN }));
});
