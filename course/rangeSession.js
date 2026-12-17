import { bag, simulate, yard } from "./physics.js";
import { rangeLanding } from "./range/model.js";
import { strokeRecord } from "./session.js";

// Range coordinates are forward and right in metres. Marks on the chart use yards.
// A null pin means the striped range, where the target is the center line.
export function rangeCheckpoint(pin, aim, strokes) {
  const heading = (pin ? Math.atan2(pin.x, pin.z) : 0) + (aim * Math.PI) / 180;
  return {
    scores: [], number: 1, strokes, pos: [0, 0], wind: 0, bearing: 0,
    aim: heading, target: pin?.yd ?? 0, offset: aim,
  };
}

export function rangeStroke(id, pin, aim, preset, capture, strokes, obstacle) {
  const state = rangeCheckpoint(pin, aim, strokes);
  const [, , loft, spin] = bag.find(([name]) => name === preset.club);
  const launch = capture ?? {
    speed: preset.speed, loft, spin, direction: 0, axis: 0,
  };
  // The selected green affects bounce and roll. Score only the first contact.
  const surface = ([forward, right]) =>
    pin && Math.hypot(pin.x - right / yard, pin.z - forward / yard) <= pin.radius
      ? "green" : "fairway";
  const flight = simulate({ height: () => 0, surface, obstacle }, state.pos, state.aim, launch);
  const [forward, right] = flight.first.map(v => v / yard);
  const {x, z} = !pin && !capture
    ? rangeLanding(flight.carry / yard, aim)
    : {x: right, z: forward};
  const miss = pin ? Math.hypot(pin.x - x, pin.z - z) : Math.abs(x);
  const mark = { x, z, miss, carry: flight.carry / yard, hit: pin ? flight.land === "green" : null };
  const shot = strokeRecord(
    capture?.id ?? id, capture ? "capture" : "preset",
    capture ? capture.club || "Recorded swing" : preset.club, state, launch, flight,
    { putts: null, picked: false, remaining: miss * yard },
  );
  shot.target = state.target;
  shot.onGreen = mark.hit;
  if (!capture) shot.power = preset.power;
  mark.club = shot.club;
  mark.end = pin ? shot.first : shot.end;
  return { state, shot, mark };
}

// Same convention as GameStroke.signedOffline. Map markers remain in world space.
export function carrySideYards(shot) {
  const forward = shot.first[0] - shot.start[0];
  const right = shot.first[1] - shot.start[1];
  return (right * Math.cos(shot.aim) - forward * Math.sin(shot.aim)) / yard;
}

// Use first impact, with a separate best for each flag. Misses still count as attempts.
export function pinScore(marks, target) {
  const attempts = marks.filter(mark => mark.target === target);
  const best = attempts.reduce((winner, mark) =>
    mark.hit && (!winner || mark.miss < winner.miss) ? mark : winner, null);
  return { count: attempts.length, best };
}
