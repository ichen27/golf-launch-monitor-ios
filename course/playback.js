// A single clock for the simulated ball, its tracer, yardage and camera.
// Use sample times, never curve length. The physics step changes during roll.
export function playback(shot, seconds) {
  const {trace, hang, time} = shot;
  const t = Math.min(time, Math.max(0, seconds));
  let lo = 0, hi = trace.length;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (trace[mid][0] <= t) lo = mid;
    else hi = mid;
  }
  const a = trace[lo], b = trace[hi];
  const frame = b ? a.map((v, i) => v + (b[i] - v) * ((t - a[0]) / (b[0] - a[0]))) : a;
  const u = Math.min(1, Math.max(0, (t - hang) / 0.65));
  return {frame, index: lo, follow: u*u*(3-2*u), done: t >= time};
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
