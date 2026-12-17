import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { flight } from "./flight.js";
import test from "node:test";
import assert from "node:assert/strict";
import { event } from "./generate.js";
import { localFromCenter } from "./mechanics.js";
import { bag, shapes, solve } from "./model.js";
import { counts, plan, portraitEvent, spinEvent, uniqueEvents } from "./spin-pilot.js";

test("Every pilot split covers each valid club, shape and swing mode", () => {
  assert.deepEqual(counts, { train: 5000, dev: 500, test: 500 });
  const ids = new Set();
  for (const [split, n] of Object.entries(counts)) {
    const clubs = Object.keys(bag);
    const cells = new Map();
    for (const club of clubs) {
      const pairs = new Map();
      for (const shape of shapes) {
        if (shape === "Chip" && club !== "Sand wedge") continue;
        for (const body of [0, 1]) pairs.set(shape + body, 0);
      }
      cells.set(club, pairs);
    }
    for (let i = 0; i < n; i++) {
      const { id, family, club, shape, config } = plan(split, i);
      assert.equal(family, id);
      assert.ok(!ids.has(id));
      ids.add(id);
      assert.equal(club, config.delivery.club);
      const deck = cells.get(club);
      const key = shape + config.settings.body;
      assert.ok(deck.has(key));
      deck.set(key, deck.get(key) + 1);
    }
    for (const deck of cells.values()) {
      const sizes = [...deck.values()];
      assert.ok(Math.min(...sizes) >= 1);
      assert.ok(Math.max(...sizes) - Math.min(...sizes) <= 1);
      const total = sizes.reduce((a, b) => a + b);
      assert.ok(Math.abs(total - n / clubs.length) < 1);
    }
  }
  assert.throws(() => plan("validation", 0), RangeError);
  assert.throws(() => plan("train", -1), RangeError);
  assert.throws(() => plan("test", counts.test), RangeError);
});

test("Pilot is reproducible and keeps the actual delivered strike and trajectory", () => {
  const first = spinEvent("train", 0);
  assert.deepEqual(spinEvent("train", 0), first);
  assert.notEqual(first.id, event("train", 0).id);
  assert.notDeepEqual(first.config, plan("dev", 0).config);
  const modes = new Set();
  for (let i = 0; i < Object.keys(bag).length; i++) {
    const e = spinEvent("train", i);
    modes.add(e.config.settings.body);
    const replay = solve(e.config);
    assert.deepEqual(e.delivery, replay.delivery);
    assert.deepEqual(e.contact, localFromCenter(replay.delivery));
    assert.deepEqual(e.launch, replay.launch);
    assert.deepEqual(e.path, replay.path);
    assert.ok(
      e.path.length > 1 &&
        e.path.every(
          (p, j) =>
            p.length === 5 &&
            p.every(Number.isFinite) &&
            (!j || p[0] > e.path[j - 1][0]),
        ),
    );
  }
  assert.equal(modes.size, 2);
});

test("A renamed copy cannot move an event or its family into a second split", () => {
  const check = uniqueEvents();
  const train = spinEvent("train", 0),
    dev = spinEvent("dev", 0);
  check(train);
  assert.throws(() => check({ ...dev, id: train.id }), /Duplicate/);
  assert.throws(() => check({ ...dev, family: train.family }), /Duplicate/);
  assert.throws(
    () => check({ ...train, id: dev.id, family: dev.family, split: "dev" }),
    /Duplicate/,
  );
  check(dev);
});

test("Batch launch replay keeps invalid slots and uses first landing in yards", () => {
  const script = fileURLToPath(new URL("./spin-flight.js", import.meta.url));
  const run = (input) =>
    spawnSync(process.execPath, [script], { input, encoding: "utf8" });
  const launch = [145, 13, -1, 2500, -4];
  const mirror = [145, 13, 1, 2500, 4];
  const { carry, offline, total } = flight({
    speed: 145,
    loft: 13,
    direction: -1,
    spin: 2500,
    axis: -4,
  });
  assert.ok(carry < total && offline < 0);
  const result = run(
    JSON.stringify([
      launch,
      null,
      [],
      {},
      ["145", 13, 1, 2500, 4],
      [145, 13, 1, -1, 4],
      [...launch, 0],
      mirror,
    ]),
  );
  assert.equal(result.status, 0);
  assert.equal(result.stderr, "");
  assert.deepEqual(JSON.parse(result.stdout), [
    [carry, offline],
    null,
    null,
    null,
    null,
    null,
    null,
    [carry, -offline],
  ]);
  for (const invalid of ["private-input", "{}"]) {
    const rejected = run(invalid);
    assert.equal(rejected.status, 1);
    assert.equal(rejected.stdout, "");
    assert.equal(
      rejected.stderr,
      "Expected a JSON array of launch tuples on stdin.\n",
    );
  }
});

test("Portrait augmentation has its own checked, reproducible streams", () => {
  const unique = uniqueEvents();
  for (const split of ["train", "test"]) {
    unique(spinEvent(split, 0));
    const e = portraitEvent(split, 0);
    unique(e);
    assert.equal(e.split, split);
    assert.deepEqual(e, portraitEvent(split, 0));
    assert.equal(e.version, "trail-arm-v2");
  }
  assert.throws(() => portraitEvent("train", 100000), RangeError);
  assert.throws(() => portraitEvent("test", 1000), RangeError);
  assert.throws(() => portraitEvent("dev", 0), RangeError);
});

test("camera calibration draws have distinct keys and repeatable delivery", async () => {
  const { cameraEvent } = await import("./spin-pilot.js");
  const unique = uniqueEvents();
  for (const index of [0, 1, 499]) {
    unique(spinEvent("dev", index));
    for (const split of ["train", "test"]) {
      const e = cameraEvent(split, index);
      assert.equal(e.version, "camera-accuracy-v1");
      assert.equal(e.split, split);
      assert.deepEqual(cameraEvent(split, index).delivery, e.delivery);
      unique(e);
    }
  }
  assert.throws(() => cameraEvent("dev", 0), RangeError);
  assert.throws(() => cameraEvent("train", 500), RangeError);
});
