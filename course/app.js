import { itinerary, lookTarget, mapTarget } from "./round.js";
import { mapGestures } from "./mapGestures.js";
import { player, present, courseProjection } from "./display.js";
import { legend, plotFlight, plotMarks } from "./shotMap.js";
import { mountReplay } from "./replay.js";
import { courseCamera, courseCameraTravel, playback, swingInput, gameNotice } from "./playback.js";
import { sessionBridge, strokeRecord } from "./session.js";
import { readShots } from "./records.js";
import {
  makeCourse,
  simulate,
  bag,
  autoPutts,
  pars,
  blue,
  move,
  dist,
  angle,
  rad,
  yard,
  foot,
} from "./physics.js";
import { createScene } from "./scene.js";
import { courseTreeStops } from "./obstacles.js";
const $ = (id) => document.getElementById(id);
const bridge = sessionBridge(window.webkit?.messageHandlers?.swingScope);
const archived = window.swingScopeReplay;
const automatic = bridge.active && window.swingScopeAuto;
const portrait = automatic && window.swingScopePortrait;
const options = window.swingScopeOptions;
const round = itinerary(options);
const altitude = options?.altitudeMeters ?? 0;
let complete = false;
let draft = null;
let opening = false;
let justCaptured = false;
if (portrait) document.body.classList.add("portrait");
const arm = swingInput(automatic, window.webkit?.messageHandlers?.swingWatch,
  () => !complete && !draft && !playing && !result && !bridge.saving && !$("load") && !$("modal").open && !document.body.inert,
  ({id, club, ...data}) => play({...data, wind, bearing}, "capture", id, club),
  error => show("Camera paused", "<p>Return to setup to check the camera.</p>"));
if (automatic) {
  document.body.classList.add("automatic");
  $("modal").addEventListener("close", () => arm());
}
function checkpoint(pending = null) {
  return {scores, number, pos, strokes, aim, aimDistance: aimDist, wind, bearing, altitude, pending};
}
async function send(action, state, shot) {
  document.body.inert = true;
  try {
    return await bridge.send(action, state, shot);
  } catch (error) {
    show("Session save failed", "<p>Return to Sessions and reopen this round before playing another shot.</p>");
    $("panel").querySelector("p").textContent += " " + error.message;
    document.body.classList.add("save-failed");
    return false;
  } finally {
    document.body.inert = document.body.classList.contains("save-failed");
  }
}
let records;
const yd = (d) => Math.round(d / yard);
const signed = (n) => (n > 0 ? "+" + n : n < 0 ? String(n) : "E");
async function unpack(id) {
  const bytes = Uint8Array.from(atob($(id).textContent), (s) =>
    s.charCodeAt(0),
  );
  return new Response(
    new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip")),
  ).arrayBuffer();
}
let c,
  scene,
  path,
  pos,
  target,
  aim,
  defaultAim,
  number,
  strokes,
  wind = options?.windMPH ?? 0,
  bearing,
  high = false,
  result,
  playing = false,
  startTime,
  shotData,
  frame,
  aimDist;
let scores = Array(18).fill(null);
const map = $("map"),
  g = map.getContext("2d"),
  overlay = $("overlay"),
  o = overlay.getContext("2d");
const baseMap = document.createElement("canvas");
baseMap.width = map.width;
baseMap.height = map.height;
let mapPoint;
let marks = window.swingScopeSession?.marks ?? [];
const flat = { height: () => 0, surface: () => "fairway" };
function inputs() {
  let [, speed, loft, spin] = bag[+$("club").value],
    power = +$("power").value / 100;
  let factor = { bunker: 0.65, rough: 0.91 }[c.surface(pos)] ?? 1;
  return {
    speed: speed * power * factor,
    loft,
    spin: spin * Math.min(power, 1),
    axis: 0,
    direction: 0,
    wind,
    altitude,
    bearing,
  };
}
function roundScore() {
  return scores.reduce((s, x, i) => s + (x === null ? 0 : x - pars[i]), 0);
}
function hole(n) {
  if (playing || complete || !round.holes.includes(n)) return;
  number = n;
  path = c.paths[n - 1];
  target = path.at(-1);
  pos = path[0];
  strokes = 0;
  result = null;
  high = false;
  ready();
}
function aimWaypoint() {
  let distance = dist(pos, target);
  let waypoint = target;
  if (distance > 235) {
    waypoint =
      path
        .slice(1)
        .find((p) => dist(pos, p) > 115 && dist(p, target) < distance - 25) ??
      target;
  }
  return waypoint;
}
function suggest() {
  const distance = dist(pos, target), waypoint = aimWaypoint();
  aim = defaultAim = angle(pos, waypoint);
  aimDist = dist(pos, waypoint);
  bearing ??= aim + (options?.windDegrees ?? 0) * rad;
  let desired = yd(distance) + (c.height(target) - c.height(pos)) * 0.9;
  let max = strokes === 0 ? 0 : 1;
  if (c.surface(pos) === "bunker") max = 9;
  let best = 1e9;
  for (let i = max; i < bag.length; i++) {
    $("club").value = i;
    $("power").value = 100;
    let shot = simulate(flat, [0, 0], 0, { ...inputs(), wind: 0 });
    let diff = yd(shot.total) - desired;
    let cost = Math.abs(diff) + (diff < -5 ? 5 : 0);
    if (cost < best) {
      best = cost;
      max = i;
    }
  }
  $("club").value = max;
  if (desired < 65) {
    let a = 5,
      b = 100;
    for (let i = 0; i < 8; i++) {
      $("power").value = Math.round((a + b) / 2);
      if (
        yd(simulate(flat, [0, 0], 0, { ...inputs(), wind: 0 }).total) < desired
      )
        a = (a + b) / 2;
      else b = (a + b) / 2;
    }
  }
}
function saveRound() {
  if (bridge.active) {
    send("checkpoint", checkpoint()).then(ok => { if (ok) arm(); });
    return;
  }
  try {
    localStorage.setItem(
      "swingscope.pebble.1",
      JSON.stringify({ scores, number, pos, strokes, marks }),
    );
  } catch {
    /* Private browsing may disable storage. */
  }
}
function resume() {
  if (bridge.active) {
    const snapshot = window.swingScopeSession;
    if (!snapshot) return hole(round.holes[0]);
    const state = snapshot.state;
    ({scores, number, pos, strokes, wind, bearing} = state);
    path = c.paths[number - 1];
    target = path.at(-1);
    ready(false);
    aim = state.aim;
    aimDist = state.aimDistance ?? aimDist;
    if (snapshot.shot) {
      result = snapshot.shot;
      shotData = {...result.launch,wind,bearing};
      $("controls").hidden = true;
      startTime = -1e6;
      finish();
    } else update();
    return;
  }
  try {
    const r = JSON.parse(localStorage.getItem("swingscope.pebble.1"));
    if (
      r &&
      Array.isArray(r.scores) &&
      r.scores.length === 18 &&
      r.scores.every(
        (x) => x === null || (Number.isInteger(x) && x > 0 && x < 20),
      ) &&
      Number.isInteger(r.number) &&
      r.number >= 1 &&
      r.number <= 18 &&
      Number.isInteger(r.strokes) &&
      r.strokes >= 0 &&
      r.strokes < 10 &&
      Array.isArray(r.pos) &&
      r.pos.length === 2 &&
      r.pos.every(Number.isFinite) &&
      !["out", "water"].includes(c.surface(r.pos))
    ) {
      if (Array.isArray(r.marks)) {
        marks = r.marks.filter(m => Number.isInteger(m?.hole) && typeof m.club === "string"
          && Array.isArray(m.end) && m.end.length === 2 && m.end.every(Number.isFinite));
      }
      scores = r.scores;
      number = r.number;
      path = c.paths[number - 1];
      target = path.at(-1);
      strokes = r.strokes;
      pos = r.pos;
      ready();
      return;
    }
  } catch {
    /* Start a fresh preview when no usable round exists. */
  }
  hole(7);
}
function ready(save = true) {
  $("view").setAttribute("aria-pressed", "false");
  frame = null;
  high = false;
  result = null;
  shotData = null;
  $("result").hidden = true;
  $("controls").hidden = false;
  $("num").textContent = String(number).padStart(2, "0");
  $("par").textContent =
    "Par " +
    pars[number - 1] +
    "  ·  " +
    blue[number - 1] +
    " yd  ·  " +
    signed(roundScore());
  suggest();
  update();
  if (save) saveRound();
}
function update() {
  let current = result && !playing ? result.end : pos;
  let remaining = dist(current, target);
  $("shot").textContent =
    result && !playing
      ? result.lie[0].toUpperCase() + result.lie.slice(1)
      : "Shot " + (strokes + 1) + " · " + (strokes ? c.surface(pos) : "tee");
  $("distance").innerHTML =
    remaining < 10
      ? Math.round(remaining / foot) + " <small>ft</small>"
      : yd(remaining) + " <small>yd</small>";
  let drop = Math.round((c.height(target) - c.height(current)) / foot);
  $("delta").textContent =
    (drop < 0 ? "↓ " : drop > 0 ? "↑ " : "") +
    Math.abs(drop) +
    " ft  ·  to pin";
  let offset = (aim - defaultAim) / rad;
  $("line").textContent = (offset > 0 ? "+" : "") + offset.toFixed(1) + "°";
  $("powerText").textContent = $("power").value + "%";
  $("wind").textContent = wind ? wind + " mph" : "Calm";
  $("arrow").style.transform =
    "rotate(" + (bearing - aim + Math.PI / 2) + "rad)";
  $("arrow").hidden = !wind;
  $("capture").hidden = automatic || !bridge.active || playing || !!result;
  $("replay").disabled = !result || playing;
  $("view").disabled = playing || !!result || automatic;
  for (let id of ["holes", "breeze", "help"]) $(id).disabled = playing;
  $("breeze").disabled = portrait || playing || !!result;
  $("openMap").disabled = complete || playing || !!result || !!draft;
  $("back").hidden = !round.mulligans;
  if (bridge.active) $("holes").disabled = playing || !!result;
  paintMap();
}
function mapTransform() {
  if (player) return courseProjection(path[0], target);
  const start = path[0],
    h = angle(start, target),
    v = Math.cos(h),
    u = Math.sin(h);
  let project = (p) => [
    (p[1] - start[1]) * v - (p[0] - start[0]) * u,
    (p[0] - start[0]) * v + (p[1] - start[1]) * u,
  ];
  let xs = path.map((p) => project(p)[0]),
    lo = Math.min(...xs),
    hi = Math.max(...xs);
  let s = Math.min(556 / dist(start, target), 315 / (hi - lo + 48)),
    cx = 204 - (s * (hi + lo)) / 2,
    cy = 350 + (s * dist(start, target)) / 2;
  return {
    point: (p) => {
      let [x, z] = project(p);
      return [cx + s * x, cy - s * z];
    },
    back: (x, y) =>
      move(move(start, h, (cy - y) / s), h + Math.PI / 2, (x - cx) / s),
  };
}
function paintMap() {
  let { point, back } = mapTransform();
  g.clearRect(0, 0, 408, 700);
  g.save();
  g.beginPath();
  g.roundRect(2, 2, 404, 696, 22);
  g.clip();
  if (!player) {
    g.fillStyle = "#365a42";
    g.fillRect(0, 0, 408, 700);
    g.fillStyle = "#23607b";
    for (let y = 0; y < 700; y += 3)
      for (let x = 0; x < 408; x += 3)
        if (c.height(back(x, y)) < 1.05) g.fillRect(x, y, 3, 3);
    for (let [type, polys] of Object.entries(c.layers)) {
      g.fillStyle = {
        fairway: "#72a457",
        tee: "#99c966",
        green: "#b4df77",
        bunker: "#f4daa7",
      }[type];
      for (let r of polys) {
        g.beginPath();
        for (let ring of r) {
          g.moveTo(...point(ring[0]));
          for (let p of ring) g.lineTo(...point(p));
          g.closePath();
        }
        g.fill("evenodd");
      }
    }
  }
  let line = (lst, color, w) => {
    g.strokeStyle = color;
    g.lineWidth = w;
    g.beginPath();
    for (let p of lst) g.lineTo(...point(p));
    g.stroke();
  };
  let dot = (p, color, size) => {
    g.fillStyle = color;
    g.beginPath();
    g.arc(...point(p), size, 0, Math.PI * 2);
    g.fill();
  };
  g.setLineDash([9, 9]);
  line(path, "#ffffff88", 3);
  g.setLineDash([]);
  if (!result) {
    const aimPoint = move(pos, aim, aimDist);
    const marker = draft?.point ?? aimPoint;
    line([pos, marker], "#0f1b2280", 6);
    line([pos, marker], "white", 3);
    if (draft) {
      g.setLineDash([8, 8]);
      line([marker, target], "#ffffffed", 3);
      g.setLineDash([]);
      dot(aimPoint, "#1b1c1c", 9);
      dot(aimPoint, "#ff9048", 6);
      dot(marker, "white", 22);
      dot(marker, "#142825cc", 19);
      dot(marker, "white", 5);
      $("toPoint").textContent = yd(draft.distance) + " yd";
      $("toPin").textContent = yd(draft.left) + " yd";
    } else {
      dot(marker, "white", 7);
    }
  }
  dot(target, "white", 14);
  dot(target, "#ff512b", 10);
  dot(pos, "#153333", 10);
  dot(pos, "white", 7);
  const previous = marks.filter(m => m.hole === number);
  plotMarks(g, previous, point, 11);
  legend($("clubKey"), previous, result?.club);
  g.restore();
  if (result) {
    mapPoint = point;
    baseMap.getContext("2d").clearRect(0, 0, 408, 700);
    baseMap.getContext("2d").drawImage(map, 0, 0);
    if (!playing) plotFlight(g, result, playback(result, result.time), point, 11);
  }
  $("maptext").textContent = result ? "Hole " + number : "Aim · " + yd(aimDist) + " yd";
}

const canInspect = () => !playing && !result && !complete && !archived &&
  !bridge.saving && !$("modal").open && !$("load") && !document.body.inert;
const fitMap = mapGestures(map, (x, y) => {
  if (!draft || !canInspect()) return;
  const p = mapTransform().back(Math.max(0, Math.min(map.width, x)), Math.max(0, Math.min(map.height, y)));
  if (dist(pos, p) < .25) return;
  draft = mapTarget(pos, p, target);
  paintMap();
});

async function inspect() {
  if (!canInspect() || opening) return false;
  if (!draft) {
    opening = true;
    const allowed = await gameNotice("inspect");
    opening = false;
    if (!allowed) return false;
    if (!canInspect()) {
      await gameNotice("return");
      return false;
    }
    draft = lookTarget(pos, aim, aimDist, target);
  }
  return true;
}

async function openMap() {
  if (!await inspect()) return;
  $("mapTitle").textContent = "Hole " + number + " · " + yd(dist(pos, target)) + " yd to pin";
  $("scout").hidden = true;
  $("plan").hidden = false;
  document.body.classList.add("mapOpen");
  $("openMap").setAttribute("aria-expanded", "true");
  paintMap();
  $("cancelMap").focus({preventScroll: true});
}

async function exitInspection(commit) {
  if (!draft || !canInspect()) return;
  if (commit) {
    aim = draft.heading;
    aimDist = draft.distance;
  }
  draft = null;
  fitMap();
  $("scout").hidden = true;
  $("plan").hidden = true;
  document.body.classList.remove("mapOpen");
  $("openMap").setAttribute("aria-expanded", "false");
  update();
  if (commit && bridge.active && !await send("checkpoint", checkpoint())) return;
  await gameNotice("return");
  arm();
}

window.dimpleOpenMap = $("openMap").onclick = openMap;
$("fitMap").onclick = fitMap;
$("pinAim").onclick = () => {
  if (!draft) return;
  fitMap();
  draft = mapTarget(pos, target, target);
  paintMap();
};
$("lookHere").onclick = $("applyAim").onclick = () => exitInspection(true);
$("recenter").onclick = $("cancelMap").onclick = () => exitInspection(false);

// Scouting never modifies the measured launch or the saved heading.
let drag;
$("world").onpointerdown = e => {
  if (!canInspect() || !e.isPrimary) return;
  e.target.setPointerCapture(e.pointerId);
  drag = {x: e.clientX, heading: draft?.heading ?? aim};
};
$("world").onpointermove = async e => {
  if (!drag || !e.isPrimary || Math.abs(e.clientX - drag.x) < 3) return;
  const start = drag;
  const delta = (e.clientX - start.x) / innerWidth;
  if (!await inspect()) return;
  $("scout").hidden = false;
  draft = lookTarget(pos, start.heading - delta * Math.PI / 2, aimDist, target);
  paintMap();
};
$("world").onpointerup = $("world").onpointercancel = () => { drag = null; };
function setAim(h) {
  if (!canInspect() || draft) return;
  aim = defaultAim + Math.atan2(Math.sin(h - defaultAim), Math.cos(h - defaultAim));
  update();
}
async function play(data, source="preset", captureID, capturedClub) {
  if (draft || complete || playing || bridge.saving || (automatic && data && source !== "capture")) return;
  justCaptured = !!data && source === "capture";
  if (data) {
    const flight = simulate(c, pos, aim, {...data, altitude});
    const club = source === "preset" ? bag[+$("club").value][0] : capturedClub || "Launch data";
    flight.club = club;
    if (bridge.active) {
      const id = captureID || crypto.randomUUID();
      const state = checkpoint(id);
      const shot = strokeRecord(id, source, club, state, data, flight, score(flight));
      shot.evening = evening;
      if (source === "preset") shot.power = +$("power").value;
      if (!await send("shot", state, shot)) return;
    }
    // Draw only after the save completes so the previous clock cannot reveal the landing.
    shotData = data;
    result = flight;
  }
  if (!result) return;
  high = false;
  playing = true;
  document.body.classList.add("flying");
  startTime = performance.now();
  $("controls").hidden = true;
  $("result").hidden = true;
  $("view").setAttribute("aria-pressed", "false");
  update();
}
function score(result) {
  // Resuming a pending shot must honor its original penalty and auto-putts.
  if (typeof result.picked === "boolean") {
    const { remaining, picked, putts = null } = result;
    const count = result.stroke + Number(result.penalty);
    return { remaining, putts, count, done: putts !== null || picked, picked };
  }
  let remaining = dist(result.end, target);
  let putts =
    result.lie === "green" && remaining < 36 ? autoPutts(remaining) : null;
  let count = strokes + 1 + Number(result.penalty);
  let picked = count >= pars[number - 1] + 5 && putts === null;
  return { remaining, putts, count, done: putts !== null || picked, picked };
}
function finish() {
  playing = false;
  document.body.classList.remove("flying");
  update();
  const { remaining, putts, count, done, picked } = score(result);
  let note = result.penalty
    ? "Penalty +1 · Rehit"
    : result.lie + " · " + yd(remaining) + " yd left";
  if (done)
    note = picked
      ? "Picked up · " + count + " strokes"
      : (putts
          ? Math.round(remaining / foot) +
            " ft · " +
            putts +
            " auto-putt" +
            (putts === 1 ? "" : "s")
          : "In the cup") +
        " · " +
        (count + putts) +
        " strokes";
  $("land").hidden = portrait && !done && !result.penalty;
  $("land").textContent = note[0].toUpperCase() + note.slice(1);
  $("metrics").innerHTML = [
    ["Carry", yd(result.carry), "yd"],
    ["Total", yd(result.total), "yd"],
    ["Apex", Math.round(result.peak / foot), "ft"],
    ["Speed", Math.round(shotData.speed), "mph"],
  ]
    .map(
      ([name, value, u]) =>
        '<div><span class="sub">' +
        name +
        "</span><b>" +
        value +
        " <small>" +
        u +
        "</small></b></div>",
    )
    .join("");
  $("spin").textContent = [
    shotData.loft.toFixed(1) + "° launch",
    shotData.direction.toFixed(1) + "° start",
    Math.round(shotData.spin) + " rpm",
    shotData.axis.toFixed(1) + "° axis",
  ].join("  ·  ");
  $("next").textContent = done
    ? !round.next(number, scores)
      ? "Scorecard"
      : "Next hole"
    : result.penalty
      ? "Rehit"
      : "Next shot";
  $("result").hidden = false;
  if (justCaptured) {
    justCaptured = false;
    gameNotice("landed");
  }
}
async function advance() {
  if (complete || !result || playing || bridge.saving) return;
  marks.push({hole: number, club: result.club, end: result.end});
  const { putts, count, done } = score(result);
  if (done) {
    scores[number - 1] = count + (putts ?? 0);
    const next = round.next(number, scores);
    if (next != null) return hole(next);
    if (bridge.active) {
      if (!await send("complete", checkpoint())) return;
      complete = true;
      $("result").hidden = true;
      $("holes").disabled = false;
      $("replay").disabled = true;
      $("land").textContent = "Round complete";
    } else hole(1);
    scorecard();
  } else {
    if (!result.penalty) pos = result.end;
    strokes = count;
    ready();
  }
}
function show(title, html) {
  $("panel").innerHTML = "<h2>" + title + "</h2>" + html;
  if (!$("modal").open) $("modal").showModal();
}
function scorecard() {
  show(
    complete ? "Round complete" : "Pebble Beach",
    "<p>Blue tees · Par " + round.par + " · " + round.yards.toLocaleString("en-US") + " yd<br>" +
      scores.filter((x) => x !== null).length +
      " holes played · " +
      signed(roundScore()) +
      ' to par</p><div class="score">' +
      round.holes
        .map(
          n =>
            '<button data-hole="' +
            n +
            '" class="' +
            (n === number ? "active" : "") +
            '">' +
            n +
            "<small>Par " +
            pars[n - 1] +
            "</small><small>" +
            blue[n - 1] +
            " yd</small><b>" +
            (scores[n - 1] ?? "–") +
            "</b></button>",
        )
        .join("") +
      '</div>' + (portrait || complete || !round.mulligans ? "" :
        '<p>Choose a hole to restart it. Completed scores are replaced when you finish that hole again.</p><button id="new" class="hot">New round from 1</button>'),
  );
  if (portrait || complete || !round.mulligans) {
    $("panel").querySelectorAll("[data-hole]").forEach(b => b.disabled = true);
    return;
  }
  $("panel")
    .querySelectorAll("[data-hole]")
    .forEach(
      (b) =>
        (b.onclick = () => {
          $("modal").close();
          hole(+b.dataset.hole);
        }),
    );
  if (bridge.active) {
    $("new").replaceWith("Finish the round in the round menu to start a new session.");
    return;
  }
  $("new").onclick = () => {
    marks = [];
    scores.fill(null);
    $("modal").close();
    hole(1);
  };
}
function addImport() {
  const form = $("custom");
  const box = document.createElement("div");
  box.innerHTML =
    '<p><label>Load local CSV<input id="csv" type="file" accept=".csv,text/csv"></label></p><p id="info"></p><select id="record" aria-label="Select launch reading" hidden></select>';
  form.prepend(box);
  function options() {
    $("record").replaceChildren(new Option("Choose reading…", ""));
    if (!records) return;
    $("info").textContent =
      records.kind +
      " · " +
      records.shots.length +
      " readings · " +
      records.skipped +
      " skipped";
    for (let [i, x] of records.shots.entries())
      $("record").add(
        new Option(
          "#" +
            x.index +
            " · " +
            x.speed +
            " mph · " +
            x.loft +
            "° · " +
            x.spin +
            " rpm",
          String(i),
        ),
      );
    $("record").hidden = false;
  }
  options();
  $("record").onchange = () => {
    let selected = records.shots[$("record").value];
    if (selected)
      for (let k of ["speed", "loft", "direction", "spin", "axis"])
        form.elements[k].value = selected[k];
  };
  $("csv").onchange = async (e) => {
    let file = e.target.files[0];
    if (!file) return;
    try {
      if (file.size > 5e6) throw Error("Select a CSV under 5 MB.");
      records = readShots(await file.text());
      options();
    } catch (err) {
      records = null;
      $("record").hidden = true;
      $("info").textContent = err.message;
    }
  };
}
function edit(weather = false) {
  const data = inputs();
  const fields = weather
    ? [
        ["wind", "Speed · mph", 0, 50],
        ["heading", "Blowing toward · °", -180, 180],
      ]
    : [
        ["speed", "Ball speed · mph", 1, 230],
        ["loft", "Launch · °", 0.1, 89.9],
        ["direction", "Direction · °", -89, 89],
        ["spin", "Spin · rpm", 0, 16000],
        ["axis", "Spin axis · °", -180, 180],
      ];
  data.heading =
    Math.atan2(Math.sin(bearing - aim), Math.cos(bearing - aim)) / rad;
  show(
    weather ? "Wind" : "Enter launch data",
    "<p>" +
      (weather
        ? "0° is a tailwind. +90° blows right. Wind stays fixed on the course."
        : "Enter one shot or load a Dimple CSV locally. Positive direction and spin axis move right. Speed is used as entered, without a lie penalty.") +
      '</p><form id="custom"><div class="fields">' +
      fields
        .map(
          ([id, label, min, max]) =>
            "<label>" +
            label +
            '<input type="number" name="' +
            id +
            '" required min="' +
            min +
            '" max="' +
            max +
            '" step="any" value="' +
            +data[id].toFixed(2) +
            '"></label>',
        )
        .join("") +
      '</div><button class="hot">' +
      (weather ? "Set wind" : "Play reading") +
      "</button></form>",
  );
  if (!weather) addImport();
  $("custom").onsubmit = (e) => {
    e.preventDefault();
    for (let [k, v] of new FormData(e.target)) data[k] = Number(v);
    $("modal").close();
    if (weather) {
      wind = data.wind;
      bearing = aim + data.heading * rad;
      update();
    } else play(data, $("record")?.value ? "csv" : "manual");
  };
}
$("help").onclick = () => {
  const instructions = automatic
    ? window.swingScopeDemo
      ? "This example plays a recorded synthetic swing. Choose Next example to repeat it."
      : "Wait for Ready, then swing. Keep the phone fixed. Use Camera setup in the round menu to realign the ball and ground arrow."
    : "Select a club and power, then choose Hit shot or press Space. Use Shot data for manual entry, V for an aerial view and R to replay.";
  show(
    "How to play",
    `<p>${instructions}</p>
    <p>Drag the course to look around. Open the map and drag a point to preview both distances. Choose Aim here to change your shot direction. Tap the hole number for the scorecard.</p>
    <p>The tracer follows the simulated ball. The camera turns toward the ball, then follows it through flight and roll. Accept the shot to continue.</p>
    <p>Fixed putting on the target green awards 1 putt under 10 ft, 2 through 65 ft and 3 beyond. Water and off-map shots cost one extra stroke and a rehit. Pick up after five over par. ${round.mulligans ? "Mulligans are free." : "Mulligans are off."}</p>
    <p>Independent Dimple preview. Terrain and routes are approximate. Tree trunks can stop shots. Foliage and rocks are decorative. Flight and roll are estimates. No affiliation with Pebble Beach or Trackman.</p>
    <p>USGS 3DEP · <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">© OpenStreetMap contributors, ODbL</a> · Three.js (MIT)</p>`,
  );
};
$("holes").onclick = async () => {
  if (!portrait || complete || await gameNotice("inspect")) scorecard();
};
$("modal").addEventListener("close", () => {
  if (portrait && !draft) gameNotice("return");
});
$("breeze").onclick = () => edit(true);
$("launch").onclick = () => edit();
$("left").onclick = () => setAim(aim - 0.5 * rad);
$("right").onclick = () => setAim(aim + 0.5 * rad);
$("line").onclick = () => setAim(defaultAim);
$("power").oninput = update;
$("hit").onclick = () => play(inputs());
$("capture").onclick = async () => {
  if (playing || result || bridge.saving) return;
  const captured = await send("record", checkpoint());
  if (!captured) return;
  const {id, club, ...data} = captured;
  play({...data, wind, bearing}, "capture", id, club);
};
$("back").onclick = async () => {
  if (!round.mulligans || !result || complete || playing || bridge.saving) return;
  if (bridge.active && !await send("mulligan", checkpoint())) return;
  result = null;
  frame = null;
  $("result").hidden = true;
  $("controls").hidden = false;
  update();
  arm();
};
$("next").onclick = advance;
$("replay").onclick = () => play();
$("view").onclick = () => {
  high = !high;
  $("view").setAttribute("aria-pressed", String(high));
};
const embedded = navigator.userAgent.includes("SwingScopeCourse");
document.documentElement.classList.toggle("in-app", embedded);
$("full").hidden = embedded || !document.fullscreenEnabled;
let evening = archived?.evening ?? !player;
$("light").setAttribute("aria-pressed", String(evening));
$("light").title = evening ? "Switch to daylight" : "Switch to sunset";
$("light").onclick = () => {
  evening = !evening;
  scene?.light(evening);
  $("light").setAttribute("aria-pressed", String(evening));
  $("light").title = evening ? "Switch to daylight" : "Switch to sunset";
};
$("full").onclick = () =>
  document.fullscreenElement
    ? document.exitFullscreen()
    : document.documentElement.requestFullscreen();
addEventListener("keydown", (e) => {
  if (draft) {
    if (e.code === "Escape") exitInspection(false);
    return;
  }
  if (
    complete || archived || bridge.saving || document.body.inert ||
    (!scene && !player) ||
    $("load") ||
    $("modal").open ||
    playing ||
    e.target.tagName === "SELECT"
  )
    return;
  if (e.code === "Space" && !automatic) {
    e.preventDefault();
    if (!e.repeat) result ? advance() : play(inputs());
  }
  if (e.code === "KeyR" && result) play();
  if (e.code === "KeyV") $("view").click();
  if (e.target.type !== "range" && e.code === "ArrowLeft") $("left").click();
  if (e.target.type !== "range" && e.code === "ArrowRight") $("right").click();
});
function label(text, x, y) {
  o.font = '400 17px "Fraunces Soft", ui-serif, Georgia, serif';
  let w = o.measureText(text).width + 28;
  o.fillStyle = "#18120edb";
  o.beginPath();
  o.roundRect(x - w / 2, y - 15, w, 30, 15);
  o.fill();
  o.textAlign = "center";
  o.fillStyle = "#f4ecdd";
  o.fillText(text, x, y + 5.5);
}
let lastRender = 0;
function draw(clock, savedTime) {
  if (!playing && clock - lastRender < 60) {
    requestAnimationFrame(draw);
    return;
  }
  lastRender = clock;
  const w = innerWidth,
    h = innerHeight,
    ratio = Math.min(devicePixelRatio, 2);
  if (
    overlay.width !== Math.round(w * ratio) ||
    overlay.height !== Math.round(h * ratio)
  ) {
    overlay.width = Math.round(w * ratio);
    overlay.height = Math.round(h * ratio);
    o.setTransform(ratio, 0, 0, ratio, 0, 0);
  }
  o.clearRect(0, 0, w, h);
  let sample, follow;
  if (result) {
    sample = playback(result, savedTime ?? (clock - startTime) / 1000);
    frame = sample.frame;
    follow = courseCamera(frame[0], result.hang);
    if (!archived && sample.done && playing) finish();
  }
  if (player) {
    const cameraTravel = sample ? courseCameraTravel(result, frame[0]) : undefined;
    present({mode: 2, hole: number, east: pos[0], south: pos[1],
      aim: draft?.heading ?? aim, high, evening, cameraTravel},
      $("world"), map, result, sample);
  } else scene.draw({
    pos,
    aim: draft?.heading ?? aim,
    target,
    teeLine: strokes === 0 ? defaultAim : null,
    high,
    frame, follow, sample, flight: result,
    clock: clock / 1000,
  });
  if (result && playing) {
    g.clearRect(0, 0, 408, 700);
    g.drawImage(baseMap, 0, 0);
    plotFlight(g, result, sample, mapPoint, 11);
    label(yd(dist(pos, frame.slice(1, 3))) + " yd", Math.max(80, w * 0.14), archived ? 30 : h - 55);
  } else if (!result && !player) {
    const [x, y, ok] = scene.project(target, c.height(target) + 2.65);
    if (ok && x > 42 && x < w - 42 && y > 76 && y < h) {
      o.strokeStyle = "#ffffffce";
      o.lineWidth = 1.4;
      o.beginPath();
      o.moveTo(x, y);
      o.lineTo(x, y - 38);
      o.stroke();
      label(yd(dist(pos, target)) + " yd", x, y - 50);
    }
    const [ax, ay, front] = scene.project(
      move(pos, aim, Math.min(aimDist, 45)),
      c.height(move(pos, aim, Math.min(aimDist, 45))) + 0.09,
    );
    if (front) {
      o.strokeStyle = "#f4ffdc";
      o.lineWidth = 2;
      o.beginPath();
      o.moveTo(ax - 7, ay + 5);
      o.lineTo(ax, ay - 2);
      o.lineTo(ax + 7, ay + 5);
      o.stroke();
    }
  }
  if (!archived) requestAnimationFrame(draw);
}
async function start() {
  const [json, dem] = await Promise.all([unpack("layout"), unpack("dem")]);
  const layout = JSON.parse(new TextDecoder().decode(json));
  c = makeCourse(layout, new Uint16Array(dem));
  if (player) {
    document.documentElement.classList.add("unity");
    const groves = c.paths.map(path => courseTreeStops(layout.unityTrees, path));
    c.obstacle = (from, to, a, b) => groves[number - 1](from, to, a, b);
  } else {
    scene = createScene($("world"), c);
    c.obstacle = scene.obstacle;
  }
  scene?.light(evening);
  $("club").innerHTML = bag
    .map(([name], i) => '<option value="' + i + '">' + name + "</option>")
    .join("");
  if (archived) {
    result = archived;
    ({hole: number, start: pos, aim} = result);
    strokes = result.stroke - 1;
    path = c.paths[number - 1];
    target = path.at(-1);
    defaultAim = angle(pos, aimWaypoint());
    playing = true;
    paintMap();
    $("load").remove();
    mountReplay(result, t => draw(t * 1000, t));
    return;
  }
  resume();
  // Only make shot controls interactive after the first course frame.
  requestAnimationFrame((time) => {
    lastRender = -Infinity;
    draw(time);
    requestAnimationFrame(() => {
      $("load").remove();
      $("hit").disabled = false;
      arm();
    });
  });
}
start().catch((e) => {
  $("load").textContent =
    "Could not load the course. Open in a recent browser with WebGL 2 enabled.";
  console.error(e);
});
