// A single clock for the simulated ball, its tracer, yardage and camera.
// Use sample times, never curve length. The physics step changes during roll.
export function playback(shot, seconds) {
  const {trace, time} = shot;
  const t = Math.min(time, Math.max(0, seconds));
  let lo = 0, hi = trace.length;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (trace[mid][0] <= t) lo = mid;
    else hi = mid;
  }
  const a = trace[lo], b = trace[hi];
  const frame = b ? a.map((v, i) => v + (b[i] - v) * ((t - a[0]) / (b[0] - a[0]))) : a;
  return {frame, index: lo, done: t >= time};
}

// The iPhone camera follows an earlier point on the actual arc. Evaluate from
// the shot clock every time so dropped frames and replay seeks give the same view.
export function courseCameraTravel(shot, seconds) {
  if (!(shot.hang > 0)) return [0, 0, 0];
  const lag = Math.min(1, shot.hang * .28);
  const ramp = lag * .6;
  const time = Math.min(seconds, shot.hang);
  const moving = Math.max(0, time - lag + ramp / 2);
  // Integrate a linear speed ramp out of the tee and into a hold at contact.
  // During bounce and roll the camera pans from that last airborne viewpoint.
  const braking = Math.max(0, time - (shot.hang - ramp));
  const elapsed = moving < ramp
    ? moving * moving / (2 * ramp)
    : time - lag - braking * braking / (2 * ramp);
  const start = shot.trace[0];
  const {frame} = playback(shot, elapsed);
  return [frame[1] - start[1], frame[2] - start[2], frame[3] - start[3]];
}

function smoothstep(t, start, end) {
  const u = Math.min(1, Math.max(0, (t - start) / (end - start)));
  return u * u * (3 - 2 * u);
}

// Track the launch with the lens before travelling behind the ball.
// Compress the original camera move for short chips, never the ball's clock.
export function courseCamera(t, hang) {
  const clock = t * Math.max(1, 2.55 / Math.max(hang, 0.5));
  return {
    focus: smoothstep(clock, 0.08, 0.94),
    chase: smoothstep(clock, 0.8, 2.55),
  };
}

// The range has a raised tee. Lift over the shot and look a little ahead
// toward first contact. For low chips, limit the extra lift to fit the shot.
// Distances are in metres, as in the saved trace.
export function rangeCamera(t, {hang, carry, peak}) {
  const f = Math.min(1, Math.max(0, t / Math.max(hang, 0.001)));
  return {
    side: smoothstep(f, .015, .66) * Math.min(24, carry * .23),
    advance: Math.max(0, f - 0.14) * carry * 0.94,
    lift: Math.sin(Math.PI * f) * peak * 0.66 + f * Math.min(14 * 0.9144, carry / 3),
    focus: smoothstep(f, 0, 0.14),
    lead: f < 1 ? 0.24 : 0,
  };
}

// Preserve the intended framing unless a steep or off-line launch would
// leave the screen. Pan just enough to keep a margin around the ball.
export function frameBall(camera, focus, ball) {
  const view = focus.clone().sub(camera.position);
  const toward = ball.clone().sub(camera.position);
  const angle = view.angleTo(toward);
  const limit = Math.atan(0.72 * Math.tan(camera.fov * Math.PI / 360) * Math.min(1, camera.aspect));
  if (angle > limit) {
    const axis = view.clone().cross(toward).normalize();
    view.applyAxisAngle(axis, angle - limit);
    camera.lookAt(view.add(camera.position));
  } else {
    camera.lookAt(focus);
  }
}

// In the native app only, wait for a real reading. The manual controls belong
// to the explicitly selected preview. Re-arm only after the renderer is ready.
export function swingInput(enabled, host, available, play, error) {
  let waiting = false;
  return async function arm() {
    if (!enabled || waiting || !available()) return;
    waiting = true;
    try {
      const capture = await host.postMessage("watch");
      if (!capture) return;
      // A checkpoint can be saving when analysis completes. Do not drop the
      // reading or request another swing while that checkpoint settles.
      for (let retry = 0; !available(); retry++) {
        if (retry >= 200) throw Error("Shot saved. Reopen camera setup to resume.");
        await new Promise(resolve => setTimeout(resolve, 50));
      }
      await play(capture);
    } catch (e) { error(e); }
    finally { waiting = false; }
  };
}

// Both live cameras announce a new result at landing. Only portrait needs
// the extra handshake for editing a target while a watch is outstanding.
export async function gameNotice(command) {
  if (!window.swingScopePortrait && !(window.swingScopeAuto && command === "landed")) return true;
  try {
    return await window.webkit.messageHandlers.swingWatch.postMessage(command);
  } catch {
    return false;
  }
}
