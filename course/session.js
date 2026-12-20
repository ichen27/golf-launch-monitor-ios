// GameStroke.validate in iOS/App/Games.swift accepts up to 3,000 samples.
// Keep the original clock and positions, reserving one slot for first contact
// in case it falls between the evenly distributed indices. Only scale the copy
// sent to storage so the live flight and its score keep their full precision.
function storedStroke(shot) {
  const limit = 3000;
  const trace = shot?.trace;
  if (!trace || trace.length <= limit) return shot;
  const keep = new Set([trace.findIndex(([time]) => time === shot.hang)]);
  for (let i = 0; i < limit - 1; i++) {
    keep.add(Math.round(i * (trace.length - 1) / (limit - 2)));
  }
  return { ...shot, trace: trace.filter((_, i) => keep.has(i)) };
}

// Offline web views use this message boundary. Browser-only play keeps its own storage.
export function sessionBridge(host) {
  let saving = false;
  return {
    get active() { return !!host; },
    get saving() { return saving; },
    async send(action, state, shot) {
      if (!host || saving) throw Error("Session unavailable or already saving.");
      saving = true;
      try {
        return await host.postMessage(JSON.stringify({action, state, shot: storedStroke(shot)}));
      } finally {
        saving = false;
      }
    },
  };
}

export function strokeRecord(id, source, club, state, data, result, score) {
  const {speed, loft, direction, spin, axis} = data;
  return {
    id, source, club, hole: state.number, stroke: state.strokes + 1,
    launch: {speed, loft, direction, spin, axis},
    start: state.pos, aim: state.aim, wind: state.wind, bearing: state.bearing,
    ...(state.aimDistance == null ? {} : { aimDistance: state.aimDistance }),
    ...(state.altitude == null ? {} : { altitude: state.altitude }),
    putts: score.putts, picked: score.picked, remaining: score.remaining,
    ...result,
  };
}
