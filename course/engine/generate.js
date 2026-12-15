// One physical event per seed. Render multiple views of a given event in
// the same split. Never distribute these records as camera observations.
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { once } from "node:events";
import { bag, preset, shapes, solve } from "./model.js";
import { surfaces } from "./flight.js";

export function event(split, index) {
  if (
    !["train", "dev", "test"].includes(split) ||
    !Number.isSafeInteger(index) ||
    index < 0 ||
    index >= 1000000
  )
    throw Error("Invalid event key");
  const key = "engine-v1/" + split + "/" + index;
  const hash = createHash("sha256").update(key).digest("hex");
  let seed = parseInt(hash.slice(0, 8), 16);
  const random = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  const between = (a, b) => a + random() * (b - a);
  const clubs = Object.keys(bag);
  const club = clubs[index % clubs.length];
  const shape =
    shapes[(index + Math.floor(index / clubs.length) * 4) % shapes.length];
  const config = preset(club, shape);
  const { delivery: d, settings: o } = config;
  d.clubSpeed *= between(0.82, 1.1);
  d.dynamicLoft += between(-2, 2);
  d.face += between(-2, 2);
  d.path += between(-2, 2);
  d.attack += between(-1, 1);
  d.side += between(-7, 7);
  d.height += between(-6, 6);
  Object.assign(o, {
    body: index % 8 === 0 ? 1 : 0,
    shaftHz: between(6, 9),
    release: between(140, 165),
    armTorque: between(175, 215),
    groundForce: between(850, 1050),
    headMassScale: between(96, 104),
    moiScale: between(90, 110),
    core: between(85, 115),
    cover: between(80, 120),
    moisture: between(0, 60),
    grass: o.grass || between(0, 4),
    wind: between(0, 16),
    bearing: between(-180, 180),
    shear: between(0, 0.3),
    temperature: between(4, 36),
    humidity: between(10, 100),
    altitude: between(0, 2000),
    grade: between(-3, 3),
    crossGrade: between(-3, 3),
    firmness: between(60, 135),
    wetness: between(0, 60),
    surface: surfaces[Math.floor(random() * 4)],
  });
  const r = solve(config);
  return {
    id: hash.slice(0, 24),
    split,
    index,
    version: "engine-v1",
    club: d.club,
    shape,
    config,
    ...r,
  };
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const n = Number(process.argv[2] ?? 13);
  if (!Number.isSafeInteger(n) || n < 1 || n > 1000000)
    throw Error("Use 1–1000000 events per split");
  for (const split of ["train", "dev", "test"]) {
    for (let i = 0; i < n; i++) {
      const row = event(split, i);
      if (!process.stdout.write(JSON.stringify(row) + "\n"))
        await once(process.stdout, "drain");
    }
  }
}
