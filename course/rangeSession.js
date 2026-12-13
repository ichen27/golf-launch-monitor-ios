import { bag, simulate, yard } from "./physics.js";
import { strokeRecord } from "./session.js";

// The range scores first contact. Preserve roll and the complete path in the archive.
export function rangeStroke(id, pin, aim, preset, capture, strokes) {
  const heading = Math.atan2(pin.x, pin.z) + (aim * Math.PI) / 180;
  const state = {
    scores: [], number: 1, strokes, pos: [0, 0], wind: 0, bearing: 0,
    aim: heading, target: pin.yd, offset: aim,
  };
  const [, , loft, spin] = bag.find(([name]) => name === preset.club);
  const launch = capture ?? {
    speed: preset.speed, loft, spin, direction: 0, axis: 0,
  };
  const flight = simulate(
    { height: () => 0, surface: () => "fairway" }, state.pos, heading, launch,
  );
  const [z, x] = flight.first.map(v => v / yard);
  const miss = Math.hypot(pin.x - x, pin.z - z);
  const mark = { x, z, miss, hit: miss <= pin.radius };
  const shot = strokeRecord(
    capture?.id ?? id, capture ? "capture" : "preset",
    capture ? capture.club || "Recorded swing" : preset.club, state, launch, flight,
    { putts: null, picked: false, remaining: miss * yard },
  );
  shot.target = pin.yd;
  shot.onGreen = mark.hit;
  if (!capture) shot.power = preset.power;
  return { state, shot, mark };
}
