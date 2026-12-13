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
        return await host.postMessage(JSON.stringify({action, state, shot}));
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
    putts: score.putts, picked: score.picked, remaining: score.remaining,
    ...result,
  };
}
