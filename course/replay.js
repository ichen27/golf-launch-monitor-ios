// A saved stroke has its own clock. Only the renderer sees the playhead.
// No camera requests, physics integration, scoring or session writes.
export function replayClock(duration) {
  let offset = 0, started = null;
  function time(now) {
    return Math.min(duration, offset + (started == null ? 0 : (now - started) / 1000));
  }
  function seek(seconds) {
    offset = Math.max(0, Math.min(duration, seconds));
    started = null;
  }
  return {
    time, seek,
    play(now) {
      if (offset === duration) offset = 0;
      started = now;
    },
    pause(now) { seek(time(now)); },
    get playing() { return started !== null; },
  };
}

export function mountReplay(shot, render) {
  document.body.classList.add("saved-replay");
  const controls = document.createElement("div");
  controls.id = "replayBar";
  controls.innerHTML = '<button aria-label="Restart replay">↺</button>' +
    '<button>Pause</button><input type="range" aria-label="Shot time" min="0" step="any">' +
    '<output></output><button>Landing</button>';
  document.body.append(controls);
  const [restart, toggle, slider, elapsed, landing] = controls.children;
  slider.max = shot.time;
  const clock = replayClock(shot.time);
  let task;
  function draw() {
    cancelAnimationFrame(task);
    const t = clock.time(performance.now());
    if (t === shot.time) clock.seek(t);
    render(t);
    slider.value = t;
    elapsed.textContent = t.toFixed(2) + " s";
    toggle.textContent = clock.playing ? "Pause" : t === shot.time ? "Replay" : "Play";
    if (clock.playing) task = requestAnimationFrame(draw);
  }
  restart.onclick = () => {
    clock.seek(0);
    clock.play(performance.now());
    draw();
  };
  toggle.onclick = () => {
    if (clock.playing) clock.pause(performance.now());
    else clock.play(performance.now());
    draw();
  };
  slider.oninput = () => { clock.seek(slider.valueAsNumber); draw(); };
  landing.onclick = () => { clock.seek(shot.hang); draw(); };
  addEventListener("resize", draw);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) { clock.pause(performance.now()); draw(); }
  });
  // Prime the scene before starting the clock, including the first GPU upload.
  draw();
  window.webkit?.messageHandlers?.replayReady?.postMessage("ready");
  clock.play(performance.now());
  task = requestAnimationFrame(draw);
  return draw;
}
