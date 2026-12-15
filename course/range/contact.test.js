import test from "node:test";
import assert from "node:assert/strict";
import { profiles, stock, strike } from "./impact.js";
import { freeHead, heads, contactModel } from "./freeHead.js";
import { syntheticStudy, trackmanStudy } from "./contactStudy.js";

const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-8, a + " != " + b);
const driver = stock("Driver");
test("centered normal collision agrees with the elastic two-mass solution", () => {
  const d = { ...driver, loft: 8, attack: 8, face: 3, path: 3 };
  const { launch, balance, head } = freeHead(d, { restitution: 1 });
  const mass = profiles.Driver[0],
    ball = contactModel.ballMass;
  near(launch.speed, (2 * mass * d.speed) / (mass + ball));
  near(head.v[0], (d.speed * 0.44704 * (mass - ball)) / (mass + ball));
  near(launch.direction, 3);
  near(launch.loft, 8);
  near(launch.spin, 0);
  near(launch.axis, 0);
  near(balance.loss, 0);
});
test("zero arm recovers the control for oblique impacts, including spin convention", () => {
  for (const club of Object.keys(heads))
    for (const face of [-5, 0, 4]) {
      const d = { ...stock(club), face, path: 2 };
      const model = freeHead(d, { depth: 0 }).launch;
      const control = strike(d);
      for (const key of ["speed", "direction", "loft", "spin", "axis"])
        near(model[key], control[key]);
    }
});
test("heel and toe mirror gear effect, launch and head rotation", () => {
  for (const club of Object.keys(heads)) {
    const run = (side, height = 0) =>
      freeHead({ ...stock(club), side, height });
    const toe = run(12),
      heel = run(-12);
    assert.ok(
      toe.launch.axis < 0 && toe.launch.direction > 0 && toe.head.omega[2] < 0,
    );
    near(toe.launch.axis, -heel.launch.axis);
    near(toe.launch.direction, -heel.launch.direction);
    near(toe.head.omega[2], -heel.head.omega[2]);
    near(toe.launch.speed, heel.launch.speed);
    assert.ok(run(0, 7).launch.spin < run(0, 0).launch.spin);
    assert.ok(run(0, -7).launch.spin > run(0, 0).launch.spin);
    assert.ok(run(12, 7).launch.speed < run(0).launch.speed);
  }
});
test("frictionless glancing impulse matches independent normal effective mass", () => {
  const d = { ...driver, side: 13, height: -6 };
  const { impulse, launch, head } = freeHead(d, { friction: 0 });
  const [, pitch, yaw] = heads.Driver.inertia;
  const inverse =
    1 / profiles.Driver[0] +
    1 / contactModel.ballMass +
    0.006 ** 2 / pitch +
    0.013 ** 2 / yaw;
  near(
    impulse[0],
    (1.8 *
      d.speed *
      0.44704 *
      Math.cos(((d.loft - d.attack) * Math.PI) / 180)) /
      inverse,
  );
  near(launch.spin, 0);
  near(launch.loft, d.loft);
  assert.ok(Math.abs(head.omega[2]) > 0);
  const sliding = freeHead(d, { friction: 0.01 });
  assert.ok(sliding.capped);
  near(Math.hypot(...sliding.impulse.slice(1)), 0.01 * sliding.impulse[0]);
});
test("balances hold across 1000 combined strikes with incoming head rotation", () => {
  let state = 823;
  const rand = () =>
    ((state = (Math.imul(1664525, state) + 1013904223) >>> 0) / 2 ** 32) * 2 -
    1;
  for (let i = 0; i < 1000; i++) {
    const d = {
      ...stock(i % 2 ? "Driver" : "7 iron"),
      face: 10 * rand(),
      path: 10 * rand(),
      side: 22 * rand(),
      height: 12 * rand(),
      attack: 7 * rand(),
    };
    const { balance, impulse, launch } = freeHead(d, {
      omega: [rand(), 15 * rand(), 25 * rand()],
    });
    near(balance.momentum, 0);
    near(balance.angularMomentum, 0);
    near(balance.restitution, 0);
    assert.ok(balance.loss >= 0);
    assert.ok(
      Math.hypot(...impulse.slice(1)) <=
        contactModel.friction * impulse[0] + 1e-10,
    );
    assert.ok(Number.isFinite(launch.spin));
  }
});
test("rejects impossible inputs, unsupported heads and separating motion", () => {
  for (const options of [
    { depth: -1 },
    { inertia: [1, 1, 4] },
    { omega: [0, Infinity, 0] },
    { friction: -1 },
    { restitution: 1.1 },
    { grip: NaN },
  ])
    assert.throws(() => freeHead(driver, options), /Invalid contact/);
  assert.throws(() => freeHead(stock("PW")), /Unsupported/);
  assert.throws(() => freeHead({ ...driver, height: 20 }), /delivery/);
  assert.throws(
    () => freeHead({ ...driver, side: 15 }, { omega: [0, 0, -5000] }),
    /Separating/,
  );
});
test("synthetic panel exports paired frozen paths for every contact", () => {
  const { rows, tests } = syntheticStudy();
  assert.equal(tests.length, 14);
  assert.equal(new Set(tests.map((t) => t.name)).size, 14);
  for (const [i, t] of tests.entries()) {
    assert.equal(t.schema, "arc-lab/test-v1");
    assert.deepEqual(t.current.delivery, t.pinned.delivery);
    assert.equal(t.current.input.spin, rows[i].candidate.launch.spin);
    assert.equal(t.pinned.input.speed, rows[i].baseline.speed);
    assert.ok(!t.reference);
    for (const shot of [t.current, t.pinned]) {
      near(shot.path[shot.first][3], 0);
      assert.ok(shot.apex > 0 && shot.apex < shot.first);
    }
  }
});
const sample = {
  kind: "Measurement",
  playerDexterity: "Right",
  clubSpeed: 42,
  attackAngle: 3,
  clubPath: 1,
  faceAngle: 2,
  dynamicLoft: 16,
  impactOffset: 0.011,
  impactHeight: -0.005,
  ballSpeed: 60,
  launchAngle: 14,
  launchDirection: 1,
  spinRate: 2500,
  spinAxis: 5,
  carry: 200,
  carrySide: 10,
};
const stroke = (extra = {}) => ({
  club: "Driver",
  measurement: { ...sample, ...extra },
});
test("changing labels or normalized values cannot change predictions", () => {
  const { tests, rows } = trackmanStudy({
    strokes: [
      stroke(),
      {
        ...stroke({ ballSpeed: 33, spinRate: 999, spinAxis: 178, carry: 120 }),
        normalizedMeasurement: { clubSpeed: 13 },
      },
    ],
  });
  assert.equal(rows[0].delivery.height, -5);
  near(rows[0].delivery.side, 11);
  assert.deepEqual(tests[0].current, tests[1].current);
  assert.notDeepEqual(tests[0].trackman.path, tests[1].trackman.path);
  for (const k of ["speed", "loft", "direction", "spin", "axis"])
    near(tests[0].trackman.input[k], tests[0].reference[k]);
  assert.ok(
    !trackmanStudy({ strokes: [stroke({ spinRate: 17000 })] }).tests[0]
      .trackman,
  );
  assert.deepEqual(tests[0].pinned, tests[1].pinned);
  assert.notEqual(
    rows[0].errors.candidate.speed,
    rows[1].errors.candidate.speed,
  );
  assert.ok(Math.abs(rows[1].errors.candidate.axis) <= 180);
});
test("count exclusions and keep launch-only rows when a landing label is missing", () => {
  const { rows, groups, tests } = trackmanStudy({
    strokes: [
      stroke(),
      stroke({ carry: null }),
      stroke({ clubPath: null }),
      stroke({ impactHeight: 0.04 }),
      stroke({ kind: "Normalized" }),
      stroke({ playerDexterity: "Left" }),
      stroke({ spinRate: null }),
      { ...stroke(), club: "Wedge" },
    ],
  });
  assert.equal(rows.length, 8);
  assert.equal(tests.length, 2);
  assert.equal(groups.Driver.metrics.miss.n, 1);
  assert.equal(groups.Driver.metrics.speed.n, 2);
  const { centeredBias, offsetEffect } = groups.Driver.speedSensitivity;
  near(centeredBias + offsetEffect, groups.Driver.metrics.speed.candidate.bias);
  assert.ok(offsetEffect < 0);
  assert.equal(groups.Other.attempts, 1);
  assert.deepEqual(groups.Driver.reasons, {
    "Missing delivery": 1,
    "Outside range controls": 1,
    "Unsupported measurement": 2,
    "Missing launch label": 1,
  });
});

test("the study CLI creates a new private directory with single-test replays and refuses overwrites", async (t) => {
  const fs = await import("node:fs");
  const { join } = await import("node:path");
  const { tmpdir } = await import("node:os");
  const { spawnSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const dir = fs.mkdtempSync(join(tmpdir(), "contact-study-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const out = join(dir, "study");
  const input = join(dir, "input.json");
  fs.writeFileSync(
    input,
    JSON.stringify({ strokes: [{ ...stroke(), time: "private-field" }] }),
  );
  const run = () =>
    spawnSync(
      process.execPath,
      [
        fileURLToPath(new URL("../contact_study.js", import.meta.url)),
        "--out",
        out,
        "--trackman",
        input,
      ],
      { encoding: "utf8" },
    );
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  const read = (name) => fs.readFileSync(join(out, name), "utf8");
  const manifest = JSON.parse(read("manifest.json"));
  assert.equal(manifest.comparisons, 1);
  assert.equal(
    JSON.parse(read(manifest.replays[0].file)).schema,
    "arc-lab/test-v1",
  );
  for (const file of fs.readdirSync(out)) {
    assert.ok(!read(file).includes("private-field"));
    if (process.platform !== "win32")
      assert.equal(fs.statSync(join(out, file)).mode & 0o077, 0);
  }
  assert.match(run().stderr, /EEXIST/);
});
