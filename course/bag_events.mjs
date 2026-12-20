// Private training event authoring. Never use an event record as camera input.
// Each physical seed must stay in one partition across clubs, tees and views.
import { createHash } from "node:crypto";
import { solve } from "./engine/model.js";
import { trainingBag, trainingVersion } from "./engine/trainingBag.js";

export const labels = Object.freeze(Object.keys(trainingBag));

function sampler(seed) {
  // No split, ID, club or tee in the latent swing stream. A renamed or
  // re-rendered seed stays recognizable as the same underlying motion.
  const bytes = createHash("sha256").update(trainingVersion + "/" + seed).digest();
  let index = 0;
  return (low, high) => {
    const u = (bytes.readUInt16LE(2 * index++) + 0.5) / 65536;
    return low + (high - low) * u;
  };
}

/**
 * Make a regulation-ball, clean-contact synthetic event, with path coordinates
 * in metres from the address ball center. teeMM is clearance under the ball,
 * independent of shaft length, buried tee length and vertical face offset.
 * The delivery distribution is an assumption for camera coverage. Very high
 * tees and off-deck drivers are stress cases, not typical playing conditions.
 */
export function bagEvent({ club, teeMM, seed, split, id }) {
  if (typeof club !== "string" || !Object.hasOwn(trainingBag, club))
    throw TypeError("Expected an exact club picker label");
  if (!Number.isInteger(teeMM) || teeMM < 0 || teeMM > 102)
    throw RangeError("Expected 0–102 mm under the ball");
  if (!(Number.isSafeInteger(seed) && seed >= 0) &&
      !(typeof seed === "string" && seed.trim() && seed === seed.trim()))
    throw TypeError("Expected a nonnegative integer or nonempty string seed");
  if (!["train", "dev", "test"].includes(split) ||
      typeof id !== "string" || !id.trim() || id.trim() !== id)
    throw TypeError("Expected a train, dev or test partition and an event ID");

  const spec = trainingBag[club];
  const uniform = sampler(seed);
  const driver = spec.family === "driver";
  const rounded = spec.head.wood;
  const band = Math.floor(uniform(0, 3));
  const clubSpeed = spec.speed * (0.78 + 0.12 * band + uniform(0, 0.12));
  // On a low tee, use a shallower, lower-face strike with a driver. Keep
  // posture adaptation bounded instead of adding tee height to face height.
  const raised = Math.min(1, teeMM / (driver ? 35 : rounded ? 18 : 12));
  const attack = driver
    ? -1 + 4 * raised + (0.65 + 1.75 * raised) * uniform(-1, 1)
    : spec.attack + 1.6 * raised + uniform(-1.9, 1.9);
  const dynamicLoft = spec.dynamicLoft + uniform(-3.5, 3.5) +
    (driver ? -2 * (1 - raised) : 1.5 * raised);
  const path = uniform(-5.5, 5.5);
  const face = path * 0.55 + uniform(-3, 3);
  const shape = face - path > 1.5 ? "Fade" : face - path < -1.5 ? "Draw" : "Stock";
  const u = uniform(0, 1);
  const low = driver ? -15 + u * 3 : rounded ? -10 + u * 9 : -5 + u * 8;
  const height = low * (1 - raised) + (-5 + u * 14) * raised;
  // Draw inside the solver's strike ellipse, including the lowest contacts.
  const span = Math.min(21, 31 * Math.sqrt(1 - (height / 17) ** 2));
  const side = span * uniform(-1, 1);
  const region = height < -5 ? "low" : height > 5 ? "high" :
    side < -8 ? "heel" : side > 8 ? "toe" : "center";
  const config = {
    trainingProfile: trainingVersion,
    teeMM,
    delivery: { club, clubSpeed, dynamicLoft, attack, side, height, path, face },
    settings: { body: 0, wind: 0, grade: 0, crossGrade: 0, moisture: 0, grass: 0 },
  };
  return {
    id, split, club, teeMM, shape, region, band, config,
    version: trainingVersion,
    assumedProfile: { family: spec.family, staticLoftDeg: spec.loft },
    light: ["sun", "overcast", "low-sun"][Math.floor(uniform(0, 3))],
    ...solve(config),
  };
}
