// Private, offline numerical study. This emits no frames or detector inputs.
// The fixed wire order is checked in rust/lead/src/venue/iron/bag/tests.rs before use.
import { bagEvent, labels } from "./bag_events.mjs";

const [split, startText, repetitionsText] = process.argv.slice(2);
const start = Number(startText);
const repeats = Number(repetitionsText);
if (!["train", "dev", "test"].includes(split) ||
    !Number.isSafeInteger(start) || start < 0 || ![1, 4].includes(repeats))
  throw Error("Use train/dev/test, first independent seed and 1 or 4 replicates");

const fields = [
  "seed", "club", "tee_mm", "club_mph", "path_deg", "attack_deg", "face_deg",
  "loft_deg", "side_mm", "height_mm", "ball_mph", "spin_rpm", "carry_yd",
];
const count = labels.length * 103 * repeats;
const data = Buffer.alloc(count * fields.length * 8);
for (let i = 0; i < count; i++) {
  const club = Math.floor(i / 103) % labels.length;
  const teeMM = i % 103;
  const seed = start + i;
  const e = bagEvent({ club: labels[club], teeMM, seed, split, id: String(seed) });
  const d = e.delivery;
  const values = [
    seed, club, teeMM, d.clubSpeed, d.path, d.attack, d.face,
    d.dynamicLoft, d.side, d.height, e.launch.speed, e.launch.spin, e.carry,
  ];
  if (values.length !== fields.length || !values.every(Number.isFinite) ||
      e.path[0][3] !== 0 || e.path[e.first][3] + teeMM / 1000 !== 0)
    throw Error("Bad scene delivery or flight");
  values.forEach((v, j) => data.writeDoubleLE(v, (i * fields.length + j) * 8));
}
process.stdout.write(JSON.stringify({ fields, labels }) + "\n");
process.stdout.write(data);
