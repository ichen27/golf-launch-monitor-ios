import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import fs from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import { delivery, event, generate } from "../contact_data.js";
import { freeHead } from "./freeHead.js";
import { strike } from "./impact.js";

test("contact rows evaluate the same delivery under both unchanged solvers", () => {
  for (const seed of [120000000, 120000001, 121009999, 122009998]) {
    const d = delivery(seed);
    const row = event(seed);
    const result = (s) => [s.speed, s.loft, s.direction, s.spin, s.axis];
    assert.deepEqual(row.slice(0, 9), [
      seed,
      Number(d.club === "Driver"),
      d.speed,
      d.loft,
      d.attack,
      d.face,
      d.path,
      d.side,
      d.height,
    ]);
    assert.deepEqual(row.slice(9, 14), result(freeHead(d).launch));
    assert.deepEqual(row.slice(14), result(strike(d)));
    assert.notDeepEqual(row.slice(9, 14), row.slice(14));
  }
});

test("offsets include combinations in every quadrant for each club", () => {
  const groups = { Driver: new Set(), "7 iron": new Set() };
  for (let i = 0; i < 1024; i++) {
    const { club, side, height } = delivery(120000000 + i);
    assert.ok(Math.hypot(side / 32, height / 17) <= 1);
    if (Math.abs(side) > 6 && Math.abs(height) > 4)
      groups[club].add([Math.sign(side), Math.sign(height)].join(","));
  }
  for (const quadrants of Object.values(groups))
    assert.equal(quadrants.size, 4);
});

test("contact exports reproduce the schedule and refuse to replace a dataset", (t) => {
  const base = fs.mkdtempSync(join(tmpdir(), "contact-data-"));
  t.after(() => fs.rmSync(base, { recursive: true, force: true }));
  const target = join(base, "first");
  const study = generate(target, true);
  assert.deepEqual(generate(join(base, "second"), true), study);
  assert.throws(() => generate(target, true), { code: "EEXIST" });
  assert.equal(study.smoke, true);
  const expected = { train: 120000000, dev: 121000000, test: 122000000 };
  assert.deepEqual(Object.keys(study.splits), Object.keys(expected));
  for (const [name, split] of Object.entries(study.splits)) {
    assert.equal(split.start, expected[name]);
    const csv = fs.readFileSync(join(target, split.file), "utf8");
    assert.equal(createHash("sha256").update(csv).digest("hex"), split.sha256);
    const [header, ...data] = csv.trimEnd().split("\n");
    assert.equal(
      header,
      "seed,club,speed,loft,attack,face,path,side,height,ball,elevation,direction,rpm,axis,control_ball,control_elevation,control_direction,control_rpm,control_axis",
    );
    assert.equal(data.length, split.count);
    assert.equal(split.count, 8);
    assert.equal(
      split.grid.flat().reduce((sum, n) => sum + n, 0),
      data.length,
    );
    data.forEach((line, i) =>
      assert.deepEqual(line.split(",").map(Number), event(split.start + i)),
    );
  }
});
