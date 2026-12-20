import { blue, pars, dist, angle, move } from "./physics.js";

// Score slots always belong to the full course. A back-nine round still uses
// holes 10–18, including in saved shots and the Unity player.
export function itinerary(options = {}) {
  const holes = options?.holes ?? pars.map((_, i) => i + 1);
  if (!Array.isArray(holes) || holes.length === 0 || new Set(holes).size !== holes.length ||
      holes.some(n => !Number.isInteger(n) || n < 1 || n > pars.length)) {
    throw Error("Invalid round itinerary");
  }
  return {
    holes,
    par: holes.reduce((sum, n) => sum + pars[n - 1], 0),
    yards: holes.reduce((sum, n) => sum + blue[n - 1], 0),
    mulligans: options?.mulligans !== false,
    // A legacy round may have started on any hole via its old scorecard.
    next(current, scores) {
      const i = holes.indexOf(current);
      if (i < 0) throw Error("Hole outside round itinerary");
      for (let j = 1; j < holes.length; j++) {
        const n = holes[(i + j) % holes.length];
        if (scores[n - 1] == null) return n;
      }
      return null;
    },
  };
}

export function mapTarget(ball, point, pin) {
  return {
    heading: angle(ball, point),
    distance: dist(ball, point),
    left: dist(point, pin),
    point,
  };
}

// Only this preview changes when the player looks around. The accepted
// heading and distance enter the shot together, after an explicit commit.
export function lookTarget(ball, heading, distance, pin) {
  return mapTarget(ball, move(ball, heading, distance), pin);
}
