import { delivery, event } from "./contact_data.js";
import { freeHead, heads } from "./range/freeHead.js";
import { stock, profiles, strike } from "./range/impact.js";

const [start, count] = process.argv.slice(1, 3).map(Number);
const clubs = process.argv.slice(3);
const out = new Float64Array(19 * count);
const result = s => [s.speed, s.loft, s.direction, s.spin, s.axis];
for (let i = 0; i < count; i++) {
  const seed = start + i;
  if (i % 4 < 2) {
    out.set(event(seed), 19 * i);
    continue;
  }
  const index = 2 + (2 * Math.floor(i / 4) + i % 2) % (clubs.length - 2);
  const club = clubs[index];
  const raw = delivery(seed), base = stock(raw.club), target = stock(club);
  const wood = club.endsWith("wood");
  const prior = wood ? "Driver" : "7 iron";
  const speed = target.speed * raw.speed / base.speed;
  const attack = target.attack + raw.attack - base.attack;
  const lift = (raw.loft - base.loft) * (wood ? 8 : 11) / (raw.club === "Driver" ? 8 : 11);
  const loft = Math.max(attack + 4, target.loft + lift);
  const { path, face, side, height } = raw;
  const d = { club, speed, loft, attack, face, path, side, height };
  const mass = profiles[club][0];
  const head = {
    mass, depth: wood ? 0.03 : club.endsWith("iron") ? 0.008 : 0.006,
    inertia: heads[prior].inertia.map(v => v * mass / profiles[prior][0]),
  };
  out.set([seed, index, speed, loft, attack, face, path, side, height,
    ...result(freeHead(d, head).launch), ...result(strike(d))], 19 * i);
}
process.stdout.write(Buffer.from(out.buffer));
