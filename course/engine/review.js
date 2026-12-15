// Static, local review of a completed synthetic run. The page contains the
// answer key and must stay outside any inputs passed to a blind evaluator.
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { experiment } from "./model.js";

const rows = (path) =>
  readFileSync(path, "utf8")
    .split(/\r?\n/)
    .filter((s) => s.trim())
    .map((line) => JSON.parse(line));
function bundle(eventsPath, folder) {
  const events = new Map(),
    seen = new Set(),
    clips = [],
    tests = {};
  for (const event of rows(eventsPath)) {
    if (
      !/^[a-zA-Z0-9_-]+$/.test(event.id) ||
      typeof event.id !== "string" ||
      events.has(event.id)
    )
      throw Error("Missing or duplicate event ID");
    events.set(event.id, event);
  }
  for (const split of ["test", "dev", "train"]) {
    const path = join(folder, "answers", split + ".jsonl");
    if (!existsSync(path)) continue;
    for (const a of rows(path)) {
      const event = events.get(a.event);
      if (
        !event ||
        event.split !== split ||
        a.club !== event.club ||
        (!a.miss &&
          (!isDeepStrictEqual(a.launch, event.launch) ||
            !isDeepStrictEqual(a.delivery, event.delivery)))
      )
        throw Error("Answer does not match the supplied event and split");
      if (
        typeof a.id !== "string" ||
        !/^[a-f0-9]{20}$/.test(a.id) ||
        seen.has(a.id)
      )
        throw Error("Invalid or duplicate clip ID");
      seen.add(a.id);
      const movie = "inputs/" + split + "/" + a.id + "/swing.mp4";
      if (!existsSync(join(folder, movie))) throw Error("Missing clip " + a.id);
      if (
        !a.frames.length ||
        a.frames[0][0] !== 0 ||
        a.frames.some(
          ([tick], i) =>
            !Number.isSafeInteger(tick) || (i && tick <= a.frames[i - 1][0]),
        )
      )
        throw Error("Invalid video clock");
      const prediction = join(folder, "predictions", split, a.id + ".json");
      const p = existsSync(prediction)
        ? JSON.parse(readFileSync(prediction, "utf8"))
        : null;
      const l = p?.launch;
      const good =
        l &&
        !a.miss &&
        Math.abs(l.mph - a.launch.speed) <= 3 &&
        Math.abs(l.elevation - a.launch.loft) <= 1.5 &&
        Math.abs(l.direction - a.launch.direction) <= 1.5;
      const status = !p
        ? "Unscored"
        : a.miss
          ? l
            ? "False launch"
            : "Whiff"
          : !l
            ? "No read"
            : good
              ? "Within limits"
              : "Outside limits";
      const key = "event-" + event.id;
      // Small video-only fixtures keep the opening of the trajectory.
      // Never reconstruct the missing flight or export it as a full shot.
      const full =
        event.config?.delivery &&
        Number.isFinite(event.carry) &&
        Number.isInteger(event.first) &&
        Number.isInteger(event.apex) &&
        event.path?.[event.first] &&
        event.path?.[event.apex];
      if (!a.miss && full && !Object.hasOwn(tests, key))
        tests[key] = experiment(event.config, event);
      clips.push({
        split,
        movie,
        status,
        key,
        id: a.id,
        miss: a.miss,
        club: event.club,
        shape: a.miss ? "Whiff" : (event.shape ?? "Impact"),
        carry: a.miss ? null : event.carry,
        capture: a.capture,
        profile: a.profile,
        light: a.light,
        inside: a.inside,
        color: a.color,
        mat: a.mat,
        impact: a.impactSeconds,
        ticks: a.frames.map((f) => f[0]),
        launch: a.launch,
        delivery: a.delivery,
        native: p
          ? {
              launch: l,
              club: p.club,
              spin: p.spin,
              clubError: p.clubError,
              detector: p.detector,
            }
          : null,
      });
    }
  }
  if (!clips.length) throw Error("No rendered clips found");
  return { clips, tests };
}

function viewer({ clips, tests }) {
  const el = (id) => document.getElementById(id);
  const video = el("movie"),
    split = el("split"),
    club = el("club"),
    shot = el("shot"),
    scrub = el("scrub");
  const f = (v, n = 1) => (Number.isFinite(v) ? v.toFixed(n) : "—");
  const put = (id, text) => {
    el(id).textContent = text;
  };
  const plural = (n, word) => n + " " + word + (n === 1 ? "" : "s");
  const clock = 60000;
  let matches = [],
    c,
    frame = 0;
  const indexAt = (t) => {
    let i = 0;
    while (i < c.ticks.length - 1 && c.ticks[i + 1] <= t * clock + 0.01) i++;
    return i;
  };
  function show(i) {
    frame = i;
    scrub.value = i;
    const t = c.ticks[i] / clock;
    put("counter", "Frame " + (i + 1) + " / " + c.ticks.length);
    put(
      "stamp",
      f(t * 1000, 2) +
        " ms" +
        (c.miss
          ? ""
          : "  ·  " +
            (t >= c.impact ? "+" : "") +
            f((t - c.impact) * 1000, 2) +
            " ms from impact"),
    );
    el("back").disabled = i === 0;
    el("forward").disabled = i === c.ticks.length - 1;
  }
  function seek(i) {
    video.pause();
    i = Math.max(0, Math.min(c.ticks.length - 1, i));
    show(i);
    // Seek inside the actual PTS interval, including irregular frame gaps.
    const a = c.ticks[i],
      b = c.ticks[i + 1] ?? a + clock / c.capture.fps;
    video.currentTime = (a + 0.25 * (b - a)) / clock;
  }
  function position() {
    if (!video.paused && !video.seeking) show(indexAt(video.currentTime));
  }
  function load() {
    c = matches[shot.selectedIndex];
    video.pause();
    video.src = c.movie;
    el("movieFile").href = c.movie;
    el("save").disabled = c.miss || !Object.hasOwn(tests, c.key);
    el("impact").disabled = c.miss;
    el("status").className =
      c.status === "Within limits" || c.status === "Whiff" ? "good" : "warn";
    put("status", c.status);
    put("title", c.club + " · " + c.shape);
    put(
      "outcome",
      c.miss
        ? "Control with no contact"
        : el("save").disabled
          ? "Impact-only fixture · no full flight"
          : f(c.carry) + " yd simulated carry",
    );
    const d = c.delivery,
      l = c.launch,
      p = c.native,
      a = p?.launch,
      h = p?.club;
    put(
      "source",
      [
        p?.detector,
        p?.spin?.source ? "Spin " + p.spin.source : "",
        p?.spin?.reason,
        p?.clubError,
      ]
        .filter(Boolean)
        .join(" · ") || "Native replay unavailable.",
    );
    const table = el("metrics");
    table.replaceChildren();
    for (const [name, truth, pred, n = 1, limit] of [
      ["Ball speed · mph", l?.speed, a?.mph, 1, 3],
      ["Launch · °", l?.loft, a?.elevation, 2, 1.5],
      ["Direction · °", l?.direction, a?.direction, 2, 1.5],
      ["Spin · rpm", l?.spin, p?.spin?.rpm, 0],
      ["Spin axis · °", l?.axis, p?.spin?.axisDegrees],
      ["Club speed · mph", d?.clubSpeed, h?.speed],
      ["Path · °", d?.path, h?.path],
      ["Attack · °", d?.attack, h?.attack],
      [
        "Impact · ms",
        c.miss ? undefined : c.impact * 1000,
        a?.impactSeconds * 1000,
        2,
      ],
    ]) {
      const row = table.insertRow();
      const diff =
        Number.isFinite(pred) && Number.isFinite(truth) ? pred - truth : NaN;
      const values = [
        name,
        f(truth, n),
        f(pred, n),
        (diff > 0 ? "+" : "") + f(diff, n),
      ];
      for (const val of values) row.insertCell().textContent = val;
      if (Math.abs(diff) > limit) row.lastChild.className = "warn";
    }
    const cam = c.capture;
    put(
      "camera",
      [
        c.profile === "recording"
          ? "Recorded camera settings"
          : "Fixture camera",
        cam.width + " × " + cam.height,
        cam.fps + " fps",
        f(cam.exposure * 1000, 3) + " ms exposure",
        "ISO " + f(cam.iso, 0),
      ].join(" · "),
    );
    put(
      "scene",
      [
        c.inside ? "Indoor" : "Outdoor",
        c.light + " light",
        c.color + " ball",
        "mat " + c.mat,
        c.id,
      ].join(" · "),
    );
    scrub.max = c.ticks.length - 1;
    show(0);
    video.onloadedmetadata = () => {
      video.playbackRate = Number(el("rate").value);
      seek(c.miss ? 0 : indexAt(c.impact));
    };
    put("error", "");
  }
  function choose() {
    matches = clips.filter(
      (x) => x.split === split.value && (!club.value || x.club === club.value),
    );
    shot.replaceChildren(
      ...matches.map(
        (x, i) =>
          new Option(
            i + 1 + " · " + x.club + " · " + x.shape + " · " + x.status,
            i,
          ),
      ),
    );
    const count = (label) => matches.filter((x) => x.status === label).length;
    put(
      "stats",
      [
        plural(matches.length, "clip"),
        count("Within limits") + " within limits",
        count("Outside limits") + " outside limits",
        plural(count("No read"), "no read"),
        count("Unscored") + " unscored",
      ].join(" · "),
    );
    load();
  }
  function filter() {
    const last = club.value;
    const clubs = [
      ...new Set(
        clips.filter((x) => x.split === split.value).map((x) => x.club),
      ),
    ];
    club.replaceChildren(
      new Option("All clubs", ""),
      ...clubs.map((name) => new Option(name, name)),
    );
    if (clubs.includes(last)) club.value = last;
    choose();
  }
  for (const value of new Set(clips.map((c) => c.split)))
    split.add(
      new Option(
        { train: "Training", dev: "Development", test: "Test" }[value],
        value,
      ),
    );
  split.onchange = filter;
  club.onchange = choose;
  shot.onchange = load;
  video.onplay = () => {
    const update = () => {
      if (!video.paused) {
        position();
        requestAnimationFrame(update);
      }
    };
    update();
  };
  video.onseeked = () => {
    if (!video.seeking) show(indexAt(video.currentTime));
  };
  video.onpause = () => {
    if (!video.seeking && video.readyState) show(indexAt(video.currentTime));
  };
  video.onerror = () =>
    put(
      "error",
      "Keep the inputs folder beside index.html and open in a browser with H.264 playback.",
    );
  el("rate").onchange = () => {
    video.playbackRate = Number(el("rate").value);
  };
  el("back").onclick = () => seek(frame - 1);
  el("forward").onclick = () => seek(frame + 1);
  el("impact").onclick = () => seek(indexAt(c.impact));
  scrub.oninput = () => seek(Number(scrub.value));
  el("next").onclick = () => {
    shot.selectedIndex = (shot.selectedIndex + 1) % matches.length;
    load();
  };
  el("save").onclick = () => {
    if (el("save").disabled) return;
    const href = URL.createObjectURL(
      new Blob([JSON.stringify(tests[c.key])], { type: "application/json" }),
    );
    const a = document.createElement("a");
    a.href = href;
    a.download = "arc-" + c.id + ".json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(href), 30000);
  };
  filter();
}

export function review(eventsPath, folder) {
  const payload = JSON.stringify(bundle(eventsPath, folder)).replaceAll(
    "<",
    "\\u003c",
  );
  return `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Dimple · Impact review</title><style>
*{box-sizing:border-box}body{color-scheme:dark;background:#0e1415;color:#f2f6f2;font:15px/1.45 system-ui;margin:0}
main{max-width:1380px;margin:auto;padding:clamp(12px,3vw,42px)}
h1,h2,p{margin:0}h1{font-size:clamp(23px,3vw,34px);letter-spacing:-.04em}h2{font-size:22px;letter-spacing:-.02em}
p,small,label{color:#aebcba}small,label{font-size:13px}.good,a,strong{color:#c5f881}.warn{color:#ffd088}
header,.row{display:flex;flex-wrap:wrap;gap:10px;align-items:center;justify-content:space-between}
nav{display:grid;grid-template-columns:1fr 1fr minmax(230px,3fr) auto;gap:12px;align-items:end;margin:20px 0 9px}
button,select,a{background:#253131;border:1px solid #3e4c49;color:#f1f5f2;border-radius:9px;padding:10px 13px;font:inherit;font-weight:550;cursor:pointer;text-decoration:none}
select{display:block;width:100%;font-size:15px}button:hover,a:hover{border-color:#b7fa6a}
button:disabled{opacity:.45;cursor:default}#save{background:#c4f981;color:#11200f;border:none}
.grid{display:grid;grid-template-columns:minmax(0,1.63fr) minmax(360px,1fr);gap:20px;margin:20px 0}
section{background:#182121;border:1px solid #2e3b39;border-radius:16px;padding:18px;min-width:0}
video{width:100%;display:block;aspect-ratio:16/9;background:#080a0a;border-radius:10px}
input{width:100%;accent-color:#c4f981;margin:14px 0}table{border-collapse:collapse;font-variant-numeric:tabular-nums;width:100%;margin:17px 0}
th,td{border-bottom:1px solid #303d3d;text-align:right;padding:7px 0}th{font-weight:500;color:#b2c3c1}td:first-child,th:first-child{text-align:left}
footer,p{font-size:14px}footer{color:#9fafac}#scene,#camera{margin-top:10px;overflow-wrap:anywhere}
#counter,#stamp{font-variant-numeric:tabular-nums}#stamp{font-size:13px}#error{color:#ffd088}
@media(max-width:920px){.grid{grid-template-columns:1fr}nav{grid-template-columns:1fr 1fr}label:last-of-type{grid-column:1/-1}nav button{grid-column:1/-1}section{padding:12px}}
@media(max-width:500px){table,button,select,a{font-size:13px}button,select,a{padding:10px 8px}}
</style><main><header><div><strong>DIMPLE · SYNTHETIC VIDEO</strong><h1>Impact review</h1></div>
<button id="save">Save Arc Lab JSON</button></header>
<nav><label>Split<select id="split"></select></label><label>Club<select id="club"></select></label>
<label>Shot<select id="shot"></select></label><button id="next">Next clip →</button></nav><p id="stats"></p>
<div class="grid"><section><video id="movie" controls muted playsinline preload="auto"></video><p id="error"></p>
<div class="row"><button id="back">−1 frame</button><button id="impact">Impact</button><button id="forward">+1 frame</button>
<label>Playback<select id="rate"><option value=".125">⅛×</option><option value=".25" selected>¼×</option><option value=".5">½×</option><option value="1">1×</option></select></label></div>
<input id="scrub" type="range" min="0" max="1" value="0" aria-label="Frame">
<div class="row"><strong id="counter"></strong><span id="stamp"></span><a id="movieFile">Open MP4</a></div>
<p id="camera"></p><p id="scene"></p></section>
<section><div class="row"><h2 id="title"></h2><strong id="status"></strong></div><p id="outcome"></p>
<table><thead><tr><th>Metric</th><th>Truth</th><th>Dimple</th><th>Δ</th></tr></thead><tbody id="metrics"></tbody></table>
<p id="source"></p></section></div><footer>All clips are synthetic. Δ is Dimple minus simulation. A launch passes within 3 mph of ball speed and 1.5° of both angles. The Arc Lab file contains the original simulated strike and flight. Whiffs have no shot to export.</footer></main>
<script>(${viewer.toString()})(${payload})</script></html>`;
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  if (process.argv.length !== 4)
    throw Error("Supply events.jsonl and the rendered video directory");
  const [, , path, folder] = process.argv;
  writeFileSync(join(folder, "index.html"), review(path, folder), {
    flag: "wx",
    mode: 0o600,
  });
}
