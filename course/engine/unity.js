// Unity practice supplies map X/Y in metres and a synchronous terrain callback.
// Wind is a map vector in mph. Heading already incorporates the launch direction.
import { simulate } from "../physics.js";

export function launch(sample, x, y, east, south, speed, loft, spin, wx, wy, axis) {
  const course = sample ? {
    height: ([u, v]) => sample(u, v),
    surface: ([u, v]) => sample(u, v, true),
  } : { height: () => 0, surface: () => "fairway" };
  // Unity stores the rotated vector as two floats. Rounding an allowed
  // 50 mph wind can put its magnitude a few millionths above the limit.
  const magnitude = Math.hypot(wx, wy);
  const wind = magnitude > 50 && magnitude < 50.00002 ? 50 : magnitude;
  const shot = simulate(course, [x, y], Math.atan2(south, east), {
    speed, loft, spin, axis, direction: 0,
    wind, bearing: Math.atan2(wy, wx),
  });

  // The two Unity camera sequences advance by sample index. Preserve their
  // original cadence while keeping first contact and rest at exact indices.
  const { trace, hang, time } = shot;
  const impact = Math.max(1, Math.round(hang / 0.03));
  const roll = time > hang ? Math.max(1, Math.round((time - hang) / 0.04)) : 0;
  const packed = new Float64Array(4 + 3 * (impact + roll + 1));
  packed.set([impact, shot.carry, shot.total, shot.peak]);
  let right = 1;
  for (let i = 0; i <= impact + roll; i++) {
    const t = i === impact + roll ? time : i === impact ? hang :
      i < impact ? hang * i / impact : hang + (time - hang) * (i - impact) / roll;
    while (right < trace.length - 1 && trace[right][0] < t) right++;
    const a = trace[right - 1], b = trace[right];
    const f = (t - a[0]) / (b[0] - a[0]);
    const at = (j) => t === b[0] ? b[j] : a[j] + (b[j] - a[j]) * f;
    packed.set([at(1), at(3), -at(2)], 4 + 3 * i);
  }
  return packed;
}
