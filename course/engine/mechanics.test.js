import { test } from "node:test";
import assert from "node:assert/strict";
import { profiles, stock } from "../range/impact.js";
import { contactModel, freeHead } from "../range/freeHead.js";
import {
  centerFromLocal,
  controls,
  defaults,
  diagnosticLabels,
  mechanics,
  swingTrace,
} from "./mechanics.js";

import { fileURLToPath } from "node:url";
import { review } from "./review.js";
import { evaluate } from "./evaluate.js";
import { checkSession, historical, fit } from "./calibrate.js";
import { flight } from "./flight.js";
import { yard } from "../physics.js";

function setup(club) {
  const { speed, loft, ...rest } = stock(club);
  return { ...rest, clubSpeed: speed, dynamicLoft: loft };
}
const iron = Object.freeze({ ...setup("7 iron"), club: "7 Iron" });
const driver = setup("Driver");
const wedge = { ...setup("SW"), club: "Sand wedge" };
const chip = {
  ...wedge,
  chip: true,
  clubSpeed: 34,
  dynamicLoft: 38,
  attack: -4,
};
const close = (a, b, tol = 1e-8) =>
  assert.ok(Math.abs(a - b) < tol, a + " != " + b);

test("native and Arc club names resolve to the same collision, including shafts", () => {
  const wedges = {
    PW: "Pitching wedge",
    GW: "Gap wedge",
    SW: "Sand wedge",
    LW: "Lob wedge",
  };
  for (const club of Object.keys(profiles)) {
    const native = setup(club);
    const alias =
      wedges[club] ?? club.replace(" wood", " Wood").replace(" iron", " Iron");
    for (const body of [0, 1]) {
      const run = mechanics({ ...native, club: alias }, { body });
      assert.deepEqual(run.launch, mechanics(native, { body }).launch);
      assert.equal(run.delivery.club, alias);
      for (const [key, value] of Object.entries(run.diagnostics)) {
        assert.ok(Number.isFinite(value), key);
        assert.ok(diagnosticLabels[key], key);
      }
      assert.ok(
        run.launch.speed > 0 && run.launch.loft > 0 && run.launch.spin > 0,
      );
      assert.ok(run.diagnostics.energyLossJ > 0);
      assert.ok(run.diagnostics.momentumError < 1e-10);
      assert.ok(run.diagnostics.angularMomentumError < 1e-10);
      if (body) assert.ok(run.diagnostics.workErrorJ < 1e-5);
    }
  }
  assert.throws(() => freeHead(stock("GW")), /Unsupported club/);
  assert.throws(
    () => freeHead(stock("GW"), { mass: 0.3 }),
    /Invalid contact parameters/,
  );
});

test("direct mode preserves input speed and angles, bypassing body and shaft", () => {
  const run = mechanics(iron);
  assert.deepEqual(run.delivery, iron);
  assert.notEqual(run.delivery, iron);
  assert.deepEqual(
    run,
    mechanics(iron, {
      ...defaults,
      groundForce: 450,
      wristTorque: 7,
      shaftHz: 4,
    }),
  );
  assert.deepEqual(mechanics(chip).delivery, chip);
  assert.equal(run.diagnostics.turfLossJ, 0);
});

test("joint torques and shaft response propagate through to launch", () => {
  const swing = (options = {}) => mechanics(iron, { body: 1, ...options });
  const base = swing();
  assert.deepEqual(base, mechanics({ ...iron, clubSpeed: 46 }, { body: 1 }));
  close(base.diagnostics.groundTorqueNm, 0.39 * defaults.groundForce);
  for (const key of [
    "groundForce",
    "trunkTorque",
    "armTorque",
    "wristTorque",
    "release",
  ]) {
    const other = swing({ [key]: controls.find((c) => c.key === key).min });
    assert.ok(
      Math.abs(other.delivery.clubSpeed - base.delivery.clubSpeed) > 0.1,
      key,
    );
    assert.notEqual(other.launch.speed, base.launch.speed);
  }
  const flexible = swing({ shaftHz: 4 });
  assert.notEqual(flexible.diagnostics.droopMm, base.diagnostics.droopMm);
  assert.notEqual(flexible.delivery.dynamicLoft, base.delivery.dynamicLoft);
  assert.notEqual(swing({ twistHz: 35 }).delivery.face, base.delivery.face);
  assert.notEqual(
    swing({ damping: 30 }).diagnostics.leadMm,
    base.diagnostics.leadMm,
  );
  assert.ok(
    mechanics(chip, { body: 1 }).delivery.clubSpeed <
      mechanics(wedge, { body: 1 }).delivery.clubSpeed,
  );
});

test("swing trace finds impact between frames and converges under timestep refinement", () => {
  const { samples, diagnostics } = swingTrace(iron);
  assert.equal(samples[0].t, 0);
  assert.deepEqual(samples[0].rates, [0, 0, 0, 0, 0]);
  for (const [i, s] of samples.entries()) {
    assert.ok(i === 0 || samples[i - 1].t < s.t);
    close(Math.hypot(...s.grip), 0.67);
    close(Math.hypot(s.head[0] - s.grip[0], s.head[1] - s.grip[1]), 0.85);
    if (i < samples.length - 1) assert.ok(s.angles[4] < 0);
  }
  const end = samples.at(-1);
  close(end.angles[4], 0);
  close(end.t * 1000, diagnostics.swingMs);
  close(end.workJ, diagnostics.workJ);
  close(end.rates[4], diagnostics.shaftRadS);
  close((end.twist * 180) / Math.PI, diagnostics.twistDeg);
  const refined = swingTrace(iron, {}, 0.00025).diagnostics;
  for (const key of ["speedMps", "leadMm", "twistDeg", "swingMs", "workJ"])
    close(diagnostics[key], refined[key], 1e-5);
  assert.ok(refined.workErrorJ < diagnostics.workErrorJ);
});

test("layer deflections sum, and a square centered shot matches the two-mass solution", () => {
  const square = { ...driver, dynamicLoft: 6, attack: 6 };
  const { launch, diagnostics: d } = mechanics(square);
  close(d.coreMm + d.mantleMm + d.coverMm + d.faceMm, d.compressionMm);
  const m = d.headMassG / 1000,
    b = contactModel.ballMass;
  close(launch.speed, ((1 + d.restitution) * square.clubSpeed * m) / (m + b));
  close(launch.spin, 0);
  close(d.impulseNs, b * launch.speed * 0.44704);
  close(d.ballEnergyJ, 0.5 * b * (launch.speed * 0.44704) ** 2);
  assert.ok(d.restitution > 0 && d.restitution < 1);
  assert.ok(
    mechanics({ ...square, clubSpeed: 69 }).diagnostics.restitution >
      d.restitution,
  );
  assert.ok(
    mechanics(square, { core: 60 }).diagnostics.contactUs > d.contactUs,
  );
  assert.ok(mechanics(square, { cover: 150 }).diagnostics.coverMm < d.coverMm);
  assert.ok(
    mechanics(square, { headMassScale: 120 }).launch.speed > launch.speed,
  );
});

test("toe and heel mirror, and greater yaw inertia resists twisting", () => {
  const strike = (side, moiScale = 100) =>
    mechanics({ ...driver, side }, { moiScale });
  const toe = strike(12),
    heel = strike(-12);
  close(toe.launch.speed, heel.launch.speed);
  close(toe.launch.axis, -heel.launch.axis);
  close(toe.launch.direction, -heel.launch.direction);
  close(toe.diagnostics.headTurnRadS, -heel.diagnostics.headTurnRadS);
  assert.ok(toe.launch.axis < 0 && toe.launch.direction > 0);
  assert.ok(
    Math.abs(strike(12, 150).diagnostics.headTurnRadS) <
      Math.abs(toe.diagnostics.headTurnRadS),
  );
});

test("moisture and grass reduce grip, while bounce redirects the sole and limits loss", () => {
  const dry = mechanics(wedge);
  const wet = mechanics(wedge, { moisture: 100 });
  assert.ok(wet.diagnostics.friction < dry.diagnostics.friction);
  assert.ok(wet.launch.spin < dry.launch.spin);
  assert.ok(mechanics(wedge, { grass: 10 }).launch.spin < dry.launch.spin);
  const flat = mechanics(wedge, { depth: 10, bounce: 0 });
  const bounce = mechanics(wedge, { depth: 10, bounce: 18 });
  assert.ok(bounce.delivery.attack > flat.delivery.attack);
  assert.ok(bounce.diagnostics.turfLossJ < flat.diagnostics.turfLossJ);
  close(
    flat.diagnostics.turfLossJ,
    ((0.5 * flat.diagnostics.headMassG) / 1000) *
      0.44704 ** 2 *
      (wedge.clubSpeed ** 2 - flat.delivery.clubSpeed ** 2),
  );
});

test("invalid states fail explicitly before producing training rows", () => {
  for (const value of [null, NaN, Infinity, "55"])
    assert.throws(() => mechanics(iron, { wristTorque: value }), /Check/);
  for (const c of controls)
    assert.throws(() => mechanics(iron, { [c.key]: c.max + c.step }), /Check/);
  assert.throws(() => mechanics(iron, { body: 0.5 }), /Check/);
  assert.throws(() => mechanics(iron, { unknown: 1 }), /Unknown/);
  assert.throws(() => mechanics({ ...iron, club: "constructor" }), /Unknown/);
  assert.throws(() => mechanics({ ...iron, side: 32, height: 17 }), /delivery/);
  assert.throws(
    () => mechanics({ ...chip, clubSpeed: 8 }, { depth: 18 }),
    /stopped/,
  );
  assert.throws(() => swingTrace(iron, {}, 0), /timestep/);
});

function sampleSession() {
  const local = { ...driver, side: 12, height: 3 };
  const l = mechanics(centerFromLocal(local)).launch;
  const r = flight(l);
  return {
    kind: "VIRTUAL_RANGE",
    strokes: [
      {
        club: "Driver",
        time: "2026-01-03T18:20:00Z",
        measurement: {
          id: "sample",
          kind: "Measurement",
          playerDexterity: "Right",
          reducedAccuracy: null,
          clubSpeed: local.clubSpeed * 0.44704,
          dynamicLoft: local.dynamicLoft,
          attackAngle: local.attack,
          faceAngle: local.face,
          clubPath: local.path,
          impactOffset: local.side / 1000,
          impactHeight: local.height / 1000,
          ballSpeed: l.speed * 0.44704,
          launchAngle: l.loft,
          launchDirection: l.direction,
          spinRate: l.spin,
          spinAxis: l.axis,
          carry: r.carry * yard,
          carrySide: r.offline * yard,
        },
      },
    ],
  };
}
test("monitor controls keep labels separate, score common deliveries and allow launch-only records", () => {
  const s = sampleSession(),
    m = s.strokes[0].measurement;
  const base = evaluate(s);
  for (const paired of Object.values(base.paired)) close(paired.mae.missYd, 0);
  m.spinRate += 1500;
  const changed = evaluate(s);
  close(changed.paired.delivery.mae.missYd, 0);
  assert.ok(changed.paired.monitorSpin.mae.missYd > 0);
  m.carry += 10;
  const moved = evaluate(s);
  assert.equal(moved.paired.delivery.mae.speedMph, 0);
  assert.ok(moved.paired.delivery.mae.missYd > 0);
  m.impactOffset = null;
  const missing = evaluate(s);
  assert.equal(missing.allMonitorLaunch.n, 1);
  assert.equal(missing.paired.delivery.n, 0);
  assert.equal(missing.excluded.missingDelivery, 1);
  assert.ok(!JSON.stringify(missing).includes("sample"));
  s.strokes.push(s.strokes[0]);
  assert.throws(() => evaluate(s), /duplicate/);
});
test("calibration enforces Eastern day separation and rejects repeated training IDs", () => {
  const s = sampleSession();
  checkSession(s, "2026-01-03");
  s.strokes[0].time = "2026-01-03T00:30:00Z";
  assert.throws(() => checkSession(s, "2026-01-03"), /overlaps/);
  const row = { shot_key: "demo", activity_date_et: "2026-01-03" };
  assert.equal(historical([row], "2026-01-03").training.length, 0);
  assert.throws(() => historical([row, row], "2026-01-03"), /duplicate/);
  assert.throws(() => fit([]), /at least 20/);
});
test("two-parameter calibration recovers known coefficients from varied synthetic launches", () => {
  const training = Array.from({ length: 20 }, (_, i) => {
    const launch = {
      speed: 80 + 4 * i,
      loft: 31 - i,
      spin: 6900 - 190 * i,
      direction: 3,
      axis: i - 10,
    };
    const r = flight(launch, { drag: 104, lift: 109 });
    const [, x, y] = r.path[r.first];
    return { launch, forward: x / yard, right: y / yard };
  });
  const result = fit(training);
  close(result.settings.drag, 104, 0.02);
  close(result.settings.lift, 109, 0.02);
  assert.ok(result.candidateMeanMissYd < result.baselineMeanMissYd);
});
test("aerodynamic training admits missing deliveries only in launch-only mode", () => {
  const record = {
    shot_key: "one",
    activity_date_et: "2026-01-01",
    activity: "Virtual range",
    player_dexterity: "Right",
    reduced_accuracy: "",
    club: "7Iron",
    ball_speed_mph: "99",
    launch_angle_deg: "22",
    launch_direction_deg: "0",
    spin_rate_rpm: "5400",
    spin_axis_deg: "0",
    carry_yd: "130",
    carry_side_yd: "2",
  };
  const before = "2026-01-02";
  assert.equal(historical([record], before).training.length, 1);
  assert.equal(historical([record], before, true).training.length, 0);
  assert.equal(
    historical([{ ...record, spin_axis_deg: "" }], before).training.length,
    0,
  );
  assert.equal(
    historical([{ ...record, activity_date_et: before }], before).training
      .length,
    0,
  );
});

test("offline review links the sample hit and whiff without inventing full flights", () => {
  const base = new URL("../../examples/engine-video/", import.meta.url);
  const page = review(
    fileURLToPath(new URL("event.jsonl", base)),
    fileURLToPath(new URL("capture/", base)),
  );
  assert.equal(
    (page.match(/inputs\/train\/[0-9a-f]{20}\/swing\.mp4/g) || []).length,
    2,
  );
  assert.ok(page.includes('"miss":true'));
  assert.ok(page.includes('"status":"Unscored"'));
  assert.ok(page.includes('"tests":{}'));
  assert.ok(!page.includes("file:///"));
});
