import { ballRadius } from "../scale.js";
import { bag, simulate, yard } from "../physics.js";

// Coordinates in yards from the tee. Positive x is right, z is downrange.
// Keep the flag's radial carry accurate even for the side greens.
export const pins = [
  [50, -12, 8, "ffd05a"],
  [75, 18, 9, "ff9162"],
  [100, -31, 11, "ff7768"],
  [125, 36, 12, "ff99ab"],
  [150, 0, 13, "c2fa76"],
  [175, -41, 14, "76edd5"],
  [200, 32, 15, "86ddff"],
  [225, -20, 15, "9eb6ff"],
  [250, 43, 16, "cab0ff"],
  [300, 0, 19, "fff9d8"],
].map(([yd, x, radius, color]) => ({
  yd,
  x,
  z: Math.sqrt(yd ** 2 - x ** 2),
  radius,
  color: "#" + color,
}));

// Sample SwingScope trajectories once for both clients. Only the heading
// changes at play time. Scoring always uses first landing, never roll.
export function shots() {
  const range = { height: () => 0, surface: () => "fairway" };
  const result = [];
  for (const [club, base, loft, spin] of bag) {
    for (let power = 70; power <= (club === "Driver" ? 130 : 110); power += 5) {
      const speed = (base * power) / 100;
      const flight = simulate(range, [0, 0], 0, {
        speed,
        loft,
        spin,
        direction: 0,
        axis: 0,
      });
      const samples = flight.trace.filter(
        (p, i) => p[0] < flight.hang - 0.00001 && i % 4 === 0,
      );
      const points = samples.map(([t, x, , y]) => ({
        t,
        z: x / yard,
        y: y / yard,
      }));
      const carry = flight.carry / yard;
      points.push({ t: flight.hang, z: carry, y: ballRadius / yard });
      result.push({
        club,
        power,
        speed,
        carry,
        peak: flight.peak / yard,
        points,
      });
    }
  }
  return result;
}
export function landing(pin, carry, degrees) {
  const angle = Math.atan2(pin.x, pin.z) + (degrees * Math.PI) / 180;
  const x = Math.sin(angle) * carry,
    z = Math.cos(angle) * carry;
  const miss = Math.hypot(pin.x - x, pin.z - z);
  return { x, z, miss, hit: miss <= pin.radius };
}

export function rangeLanding(carry, degrees) {
  const angle = (degrees * Math.PI) / 180;
  return { x: carry * Math.sin(angle), z: carry * Math.cos(angle), carry };
}
