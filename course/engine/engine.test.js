import "./unity.test.js";
import "./native.test.js";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { event } from "./generate.js";
import { flight } from "./flight.js";
import { bag, preset, shapes, solve, experiment } from "./model.js";
import { centerFromLocal, localFromCenter } from "./mechanics.js";
const shot = solve(preset());
const launch = shot.launch;
test("World flight respects mirror symmetry, pressure overrides, grades and shear", () => {
  const still = flight(launch);
  const a = flight(launch, { wind: 12, bearing: 90 });
  const b = flight(launch, { wind: 12, bearing: -90 });
  assert.ok(Math.abs(still.offline) < 1e-5);
  assert.ok(a.offline > 0);
  assert.ok(Math.abs(a.offline + b.offline) < 1e-5);
  assert.notEqual(
    flight(launch, { wind: 12, bearing: 90, shear: 0 }).offline,
    a.offline,
  );
  assert.ok(flight(launch, { altitude: 2500 }).air.density < still.air.density);
  assert.equal(
    flight(launch, { pressure: 875, altitude: 2500 }).carry,
    flight(launch, { pressure: 875 }).carry,
  );
  assert.ok(flight(launch, { grade: 4 }).hang < still.hang);
  assert.ok(flight(launch, { crossGrade: 4 }).path.at(-1)[2] < 0);
  assert.throws(() => flight(launch, { pressure: 99 }));
  assert.throws(() => flight(launch, { wind: NaN }));
  assert.throws(() => flight({ ...launch, loft: 1 }, { grade: 6 }));
});
test("Ground contact dissipates energy and isolates carry from surface", () => {
  const bunker = flight(launch, { surface: "Bunker" });
  assert.equal(bunker.carry, shot.carry);
  assert.ok(bunker.total < shot.total);
  for (const f of [
    bunker,
    shot,
    flight(launch, { wetness: 95, firmness: 70 }),
  ]) {
    assert.ok(f.contacts.every((c) => c.lostJ >= -1e-10 && c.normalNs > 0));
    assert.equal(f.path[f.first][3], 0);
    assert.equal(f.path.at(-1)[4], 0);
    assert.ok(f.hang <= f.rollStart && f.rollStart <= f.rest);
  }
});
test("The whole bag and all presets produce finite, time-ordered exportable shots", () => {
  for (const club of Object.keys(bag))
    for (const shape of shapes) {
      const c = preset(club, shape);
      const r = solve(c);
      assert.ok(r.carry > 0 && r.peak > 0);
      assert.ok(
        r.path.every(
          (q, i) => q.every(Number.isFinite) && (!i || q[0] > r.path[i - 1][0]),
        ),
      );
      assert.equal(
        r.peak,
        Math.max(...r.path.slice(0, r.first + 1).map((q) => q[3])),
      );
      assert.deepEqual(experiment(c, r).current.path, r.path);
    }
});
test("Engine tests retain requested delivery, realized speed and three distinct controlled paths", () => {
  const c = preset("Driver", "Toe");
  c.settings.body = 1;
  const r = solve(c);
  const local = localFromCenter(r.delivery);
  assert.notEqual(local.face, r.delivery.face);
  assert.ok(Math.abs(centerFromLocal(local).face - r.delivery.face) < 1e-9);
  const t = experiment(c, r, {
    speed: 120,
    loft: 22,
    spin: 3400,
    direction: 1,
    axis: -4,
    carry: 196,
    offline: 3,
    prediction: "estimated",
  });
  assert.notEqual(t.experiment.delivery.clubSpeed, t.pinned.delivery.clubSpeed);
  assert.equal(t.pinned.input.speed, t.current.input.speed);
  assert.equal(t.trackman.input.spin, t.current.input.spin);
  assert.equal(t.reference.method, "delivery");
  assert.notEqual(t.trackman.input.speed, t.current.input.speed);
  assert.deepEqual(solve(t.experiment).path, t.pinned.path);
});
test("Stable event identity, distinct physical launches, clubs and all shot treatments across splits", () => {
  const ids = new Set(),
    launches = new Set();
  for (const split of ["train", "dev", "test"]) {
    const rows = Array.from({ length: 13 }, (_, i) => event(split, i));
    assert.equal(new Set(rows.map((r) => r.club)).size, 13);
    assert.equal(new Set(rows.map((r) => r.shape)).size, 12);
    assert.deepEqual(rows[0], event(split, 0));
    for (const r of rows) {
      ids.add(r.id);
      launches.add(JSON.stringify(r.launch));
    }
  }
  assert.equal(ids.size, 39);
  assert.equal(launches.size, 39);
  assert.throws(() => event("train", 1.5));
});
test("The shipped iOS and Arc Lab bundles share the same executable and reproduce reference shots", () => {
  const script = readFileSync(
    new URL("../../examples/engine/engine.js", import.meta.url),
    "utf8",
  );
  const page = readFileSync(
    new URL("../../iOS/Fixtures/PhysicsLab.html", import.meta.url),
    "utf8",
  );
  assert.ok(page.includes(script));
  const lab = runInNewContext(script + "\nDimpleEngine");
  for (const body of [0, 1]) {
    const c = preset("Driver", "Heel");
    Object.assign(c.settings, { body, wind: 4, grade: 1, wetness: 25 });
    assert.equal(JSON.stringify(lab.solve(c)), JSON.stringify(solve(c)));
  }
});
