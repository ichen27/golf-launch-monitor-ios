// SwingScope requires this bridge on iPhone and simulator. Only standalone
// browser demos create the WebGL scene. Both share session and physics code.
export const player = globalThis.webkit?.messageHandlers?.golfDisplay;

export function courseProjection(start, end) {
  const dx = end[0] - start[0], dy = end[1] - start[1];
  const length = Math.hypot(dx, dy);
  const cx = start[0] + dx / 2, cy = start[1] + dy / 2;
  const u = dx / length, v = dy / length;
  const span = Math.max(length * 1.25, 154);
  // LinksMap uses a 1:2 texture stretched to the existing 408 x 700 overlay.
  return {
    point: ([x, y]) => [
      204 + ((y - cy) * u - (x - cx) * v) * 816 / span,
      350 - ((x - cx) * u + (y - cy) * v) * 700 / span,
    ],
    back: (x, y) => {
      const right = (x - 204) * span / 816, ahead = (350 - y) * span / 700;
      return [cx + ahead * u - right * v, cy + ahead * v + right * u];
    },
  };
}

// Cap bandwidth on long shots. Always include the exact interpolated playhead.
// Seeking backwards drops every sample that would reveal the future path.
export function pathTo(flight, sample) {
  if (!sample) return [];
  const path = [];
  const step = Math.max(1, Math.ceil(sample.index / 198));
  for (let i = 0; i < sample.index; i += step) {
    const [, a, b, h] = flight.trace[i];
    path.push(a, b, h);
  }
  return path.concat(sample.frame.slice(1, 4));
}

function rectangle(element) {
  const r = element.getBoundingClientRect();
  return {x:r.x / innerWidth, y:r.y / innerHeight,
    width:r.width / innerWidth, height:r.height / innerHeight};
}

let previous;
export function present(state, view, map, flight, sample) {
  if (!innerWidth || !innerHeight || !view.clientWidth) return;
  const frame = JSON.stringify({
    ...state, view: rectangle(view), map: rectangle(map),
    path: pathTo(flight, sample),
    progress: sample ? sample.frame[0] / Math.max(.01, flight.hang) : 0,
  });
  if (frame !== previous) player.postMessage(frame);
  previous = frame;
}
