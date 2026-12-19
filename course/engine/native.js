// JavaScriptCore entry points. Arguments cross as values, never executable text.
// Only the simulated regulation launch leaves impact. The camera's observations
// stay in Swift, including the two foam angles used to infer delivery.
import { mechanics } from "./mechanics.js";
import { flight } from "./flight.js";

export function impact(club, clubSpeed, path, attack, face, dynamicLoft) {
  const { speed, loft, direction, spin, axis } = mechanics({
    club,
    clubSpeed,
    path,
    attack,
    face,
    dynamicLoft,
    side: 0,
    height: 0,
  }).launch;
  return JSON.stringify({ mph: speed, elevation: loft, direction, rpm: spin, axis });
}

// Preserve the native review format of a still-air trace every 50 ms, ending
// exactly at first contact. Save the same solve's level fairway finish separately.
export function project(launch, aero) {
  const f = flight(launch, { aero });
  const end = f.path[f.first];
  const stepSeconds = 0.05;
  const points = [];
  let i = 1;
  for (let n = 0; n * stepSeconds < f.hang; n++) {
    const t = n * stepSeconds;
    while (i < f.first && f.path[i][0] < t) i++;
    const a = f.path[i - 1], b = f.path[i];
    const u = (t - a[0]) / (b[0] - a[0]);
    points.push([1, 2, 3].map((k) => a[k] + u * (b[k] - a[k])));
  }
  points.push(end.slice(1, 4));
  return JSON.stringify({
    carryYards: f.carry,
    sideYards: f.offline,
    totalYards: f.total,
    restMeters: f.path.at(-1).slice(1, 4),
    peakFeet: f.peak / 0.3048,
    seconds: f.hang,
    landingAngle: f.landingAngle,
    points,
    stepSeconds,
  });
}

// Use the same finite-contact law as the replay. Return a change in signed
// spin components, never a replacement for the observed ball launch.
import { strike } from "../../vision/compliant_strike.mjs";

export function ironSpinDelta(clubSpeed, path, attack, face, dynamicLoft, side, height) {
  const profile = { friction: 0.32, shearRatio: 0.035, shearDamping: 0.65, lossScale: 0.75 };
  const delivery = { club: "7 Iron", clubSpeed, path, attack, face, dynamicLoft };
  function components(side, height) {
    const { spin, axis } = strike({ ...delivery, side, height }, profile);
    const angle = (axis * Math.PI) / 180;
    return [spin * Math.cos(angle), spin * Math.sin(angle)];
  }
  const center = components(0, 0);
  const offset = components(side, height);
  return JSON.stringify(offset.map((spin, i) => spin - center[i]));
}
