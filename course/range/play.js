import { ballRadius, poleHeight, poleDiameter, flagHeight, flagWidth, markerDiameter } from "../scale.js";
import { player, present } from "../display.js";
import { mountLab } from "./lab.js";
import { createTracer } from "../tracer.js";
import { legend, plotFlight, plotMarks, practicePoint } from "../shotMap.js";
import { height } from "./terrain.js";
import { mountReplay } from "../replay.js";
import { sessionBridge } from "../session.js";
import { carrySideYards, pinScore, rangeCheckpoint, rangeStroke } from "../rangeSession.js";
import { yard } from "../physics.js";
import { rangeTreeStops } from "../obstacles.js";
const bridge = sessionBridge(window.webkit?.messageHandlers?.swingScope);
import * as T from "three";
import { teeCamera } from "./terrain.js";
import { sky, treeImage } from "../scene.js";
import { frameBall, playback, rangeCamera, swingInput, gameNotice } from "../playback.js";
const archived = window.swingScopeReplay;
const automatic = bridge.active && window.swingScopeAuto;
const portrait = automatic && window.swingScopePortrait;
if (portrait) document.body.classList.add("portrait");

const $ = (id) => document.getElementById(id);
const { pins, trees, shots, heights, spots, woods } = JSON.parse(
  $("model").textContent,
);
const rangeStops = rangeTreeStops(woods);
const pinStops = rangeTreeStops(trees);
const clubs = [...new Set(shots.map((s) => s.club))];
const radiusYards = ballRadius / yard, poleYards = poleHeight / yard;
const point = (x, y, z) => new T.Vector3(x, y, -z);
let range = true,
  pin,
  shot,
  aim = 0,
  history = [],
  flying = false;
const targetImage = $("chartImage").src;
const toWorld = ([, forward, right, y]) => point(right / yard, y / yard, forward / yard);
async function webScene() {
  const scene = new T.Scene(),
    camera = new T.PerspectiveCamera(56, 1, 0.06, 5500);
  const renderer = new T.WebGLRenderer({ canvas: $("world"), antialias: true });
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  scene.fog = new T.FogExp2(0xffd7ad, 0.00225);
  const dome = sky(scene);
  // Look down the negative Z axis towards the sea and late sun.
  dome.material.fragmentShader = dome.material.fragmentShader.replace(
    "normalize(wp-cameraPosition)",
    "normalize((wp-cameraPosition)*vec3(-1.,1.,-1.))",
  );
  function object(geometry, material, x, y, z) {
    const mesh = new T.Mesh(geometry, material);
    mesh.position.copy(point(x, y, z));
    scene.add(mesh);
    return mesh;
  }
  const flat = (color) => new T.MeshBasicMaterial({ color });
  const plane = (w, h, m, y, z) => {
    const o = object(new T.PlaneGeometry(w, h), m, 0, y, z);
    o.rotation.x = -Math.PI / 2;
    return o;
  };
  await Promise.all([
    $("lanes").decode(),
    $("striped").decode(),
    $("field").decode(),
  ]);

  const tex = new T.Texture($("field"));
  tex.colorSpace = T.SRGBColorSpace;
  tex.anisotropy = Math.min(8, renderer.capabilities.getMaxAnisotropy());
  tex.needsUpdate = true;
  const turf = new T.MeshBasicMaterial({ map: tex });
  turf.onBeforeCompile = (shader) => {
    shader.fragmentShader = shader.fragmentShader.replace(
      "#include <map_fragment>",
      `
      #include <map_fragment>
      vec2 grid=floor(vMapUv*vec2(12400.,22320.));
      vec3 p=fract(vec3(grid.xyx)*.1031);
      p+=dot(p,p.yzx+33.33);
      float n=fract((p.x+p.y)*p.z)-.5;
      diffuseColor.rgb*=1.+n*.25*smoothstep(.0,.055,gl_FragCoord.w);
    `,
    );
  };
  const field = plane(200, 360, turf, 0, 160);
  const level = field.geometry;
  const banks = new T.PlaneGeometry(200, 360, 100, 180);
  heights.forEach((height, i) => banks.attributes.position.setZ(i, height));
  banks.computeVertexNormals();
  // Keep the original turf colors on the level lane. Light the banks from the sunset.
  const shade = [];
  for (let i = 0; i < heights.length; i++) {
    const normal = banks.attributes.normal;
    const light = 1 + 0.85 * normal.getX(i) + 1.1 * normal.getY(i);
    const tone = T.MathUtils.clamp(light, 0.42, 1.34);
    shade.push(tone, tone, tone);
  }
  banks.setAttribute("color", new T.Float32BufferAttribute(shade, 3));

  const surround = plane(3000, 3000, flat("#488c91"), -0.11, 120);
  const targets = new T.Group(),
    edge = new T.Group();
  scene.add(targets, edge);
  const foliage = [0, 1, 2, 3].map(
    (i) =>
      new T.SpriteMaterial({
        map: treeImage(i + 16),
        alphaTest: 0.45,
        transparent: false,
      }),
  );
  trees.forEach(({ x, z, h, w }, i) => {
    const tree = new T.Sprite(foliage[i % 4]);
    tree.position.copy(point(x, h * 0.47, z));
    tree.scale.set(w * 3, h, 1);
    targets.add(tree);
  });
  woods.forEach(({ x, y, z, h, w }, i) => {
    const tree = new T.Sprite(foliage[i % 4]);
    tree.position.copy(point(x, y + h * 0.47, z));
    tree.scale.set(w * 3, h, 1);
    edge.add(tree);
  });
  const pole = new T.CylinderGeometry(poleDiameter / (2 * yard), poleDiameter / (2 * yard), poleYards, 8);
  const cloth = new T.PlaneGeometry(flagWidth / yard, flagHeight / yard);
  function flag(group, { x, y = 0, z, color = "#ff512e" }) {
    const paint = flat(color);
    paint.side = T.DoubleSide;
    group.add(
      object(pole, flat("#fffeed"), x, y + poleYards / 2, z),
      object(cloth, paint, x + flagWidth / (2 * yard), y + poleYards - flagHeight / (2 * yard), z),
    );
  }
  for (const spot of spots) flag(edge, spot);
  for (const pin of pins) flag(targets, pin);
  const markerRadius = markerDiameter / (2 * yard);
  for (const x of [-1.6, 1.6])
    object(new T.SphereGeometry(markerRadius, 16, 10), flat("#24549c"), x, markerRadius, .12);
  scene.add(new T.HemisphereLight(0xfff9e8, 0x798253, 1.65));
  const sun = new T.DirectionalLight(0xffeed8, 2.1);
  sun.position.set(90, 75, -105);
  scene.add(sun);
  const ball = object(
    new T.SphereGeometry(radiusYards, 28, 20),
    new T.MeshStandardMaterial(),
    0,
    radiusYards,
    0,
  );
  const shadow = object(
    new T.CircleGeometry(radiusYards * 1.2, 24),
    flat("#345423"),
    0,
    0.003,
    0,
  );
  shadow.rotation.x = -Math.PI / 2;
  shadow.material.transparent = true;
  const line = new T.Line(
    new T.BufferGeometry(),
    new T.LineBasicMaterial({ color: "#fffeca" }),
  );
  scene.add(line);

  const tracer = createTracer(scene, ball, toWorld);
  return {scene, camera, renderer, tex, surround, field, banks, level, turf,
    edge, targets, ball, shadow, line, tracer};
}
const {scene, camera, renderer, tex, surround, field, banks, level, turf,
  edge, targets, ball, shadow, line, tracer} = player ? {} : await webScene();
if (player) document.documentElement.classList.add("unity");
let display;
function drawPlayer(flight, sample, preview = false) {
  display = {flight, sample, preview};
  present({mode: range ? 0 : 1, pin: pin.yd, aim: angle(), preview,
    downrange: flight?.first[0], lateral: flight?.first[1]},
    $("view"), $("chart"), flight, sample);
}
const marks = $("marks").getContext("2d");
const route = $("route").getContext("2d");
const mapPoint = p => practicePoint(p).map(v => v * 3);
function clearMap(g) {
  g.clearRect(0, 0, g.canvas.width, g.canvas.height);
}
const distance = document.createElement("output");
distance.id = "flightDistance";
distance.hidden = true;
$("view").append(distance);
function angle() {
  return (range ? 0 : Math.atan2(pin.x, pin.z)) + (aim * Math.PI) / 180;
}
function world(z, y) {
  return point(Math.sin(angle()) * z, y, Math.cos(angle()) * z);
}
function draw() {
  const a = point(pin.x, poleYards, pin.z).project(camera);
  $("pin").style.left = 50 + a.x * 50 + "%";
  $("pin").style.top = "calc(" + (50 - a.y * 50) + "% - 18px)";
  renderer.render(scene, camera);
}
function tee(preview) {
  if (player) {
    distance.hidden = true;
    drawPlayer(preview, preview && playback(preview, preview.time), !!preview);
    return;
  }
  camera.position.copy(
    range ? point(0, teeCamera.height, -teeCamera.back) : world(-20, 5.4),
  );
  camera.lookAt(range ? point(0, 6, teeCamera.look) : world(24, 2));
  camera.updateMatrixWorld();
  ball.position.copy(point(0, radiusYards, 0));
  tracer(null);
  shadow.position.set(0, .003, 0);
  shadow.scale.setScalar(1);
  shadow.material.opacity = 1;
  distance.hidden = true;
  line.geometry.dispose();
  line.geometry = new T.BufferGeometry().setFromPoints([
    world(0.2, 0.018),
    world(range ? (automatic ? 300 : shot.carry) : pin.yd, 0.018),
  ]);
  line.visible = !range || aim !== 0;
  if (preview) {
    tracer(preview, playback(preview, preview.time));
  }
  draw();
}
function chart(current) {
  const x = 100 + pin.x,
    y = 340 - pin.z;
  $("chart").classList.toggle("played", history.length > 0);
  $("overlay").innerHTML =
    '<path d="M100 340L' +
    x +
    " " +
    y +
    '" fill="none" stroke="#fff" stroke-width="1" stroke-dasharray="3 2"/><circle cx="100" cy="340" r="3.6" fill="white" stroke="#17332e" stroke-width="1.6"/>';
  if (range)
    $("overlay").innerHTML =
      '<circle cx="100" cy="340" r="3.2" fill="white" stroke="#15332b" stroke-width="1"/>';
  if (player && range) {
    const carry = automatic ? 300 : shot.carry;
    const x = 100 + Math.sin(angle()) * carry, y = 340 - Math.cos(angle()) * carry;
    $("overlay").innerHTML += `<path d="M100 340L${x} ${y}" stroke="white" stroke-dasharray="2 3"/>
      <circle cx="${x}" cy="${y}" r="3" fill="#c2fa76" stroke="#091f20"/>`;
    for (let yd = 50; yd <= 300; yd += 50)
      $("overlay").innerHTML += `<text x="6" y="${344-yd}" text-anchor="start" fill="white"
        stroke="#091f20" stroke-width="3" paint-order="stroke" font-size="11">${yd}</text>`;
  }
  clearMap(marks);
  plotMarks(marks, history, mapPoint, 12);
  legend($("clubKey"), history, current);
  $("count").textContent = history.length;
  $("score").textContent = history.length
    ? Math.round((100 * history.filter((p) => p.hit).length) / history.length) +
      "%"
    : "—";
  if (range)
    $("score").textContent = history.length
      ? (history.reduce((t, p) => t + p.carry, 0) / history.length).toFixed(1) +
        " yd"
      : "—";
  if (closest) {
    const { count, best } = pinScore(history, pin.yd);
    $("count").textContent = count;
    $("stats").classList.toggle("empty", count === 0);
    $("score").textContent = best ? (best.miss * 3).toFixed(1) + " ft" : "—";
  }
  $("reset").disabled = !history.length || flying;
}
function update() {
  $("result").hidden = true;
  $("pin").style.visibility = "visible";
  $("power").max = $("club").value === "Driver" ? 130 : 110;
  shot = shots.find(
    (s) => s.club === $("club").value && s.power === +$("power").value,
  );
  $("level").textContent = shot.power + "%";
  $("aim").textContent = (aim > 0 ? "+" : "") + aim + "°";
  $("left").disabled = aim <= -8;
  $("right").disabled = aim >= 8;
  tee();
  chart();
}
// The native map is drawn in the chart's actual bounds. Keep the same
// projection and hit testing when opening the larger target picker.
function showMap(open) {
  document.body.classList.toggle("mapOpen", open);
  $("chart").inert = !open;
  $("choosePin").setAttribute("aria-expanded", String(open));
  $("expandMap").setAttribute("aria-expanded", String(open));
  resize();
}
window.dimpleOpenMap = $("expandMap").onclick = $("choosePin").onclick = async () => {
  if (flying || archived || bridge.saving || !await gameNotice("inspect")) return;
  if (flying || bridge.saving) {
    await gameNotice("return");
    return;
  }
  showMap(true);
};
$("closeMap").onclick = async () => {
  if (bridge.saving) return;
  showMap(false);
  await gameNotice("return");
  arm();
};

async function saveSelection() {
  if (!bridge.active) return;
  try {
    await bridge.send("checkpoint", rangeCheckpoint(range ? null : pin, aim, stored.length));
    if (document.body.classList.contains("mapOpen")) {
      showMap(false);
      await gameNotice("return");
    }
    arm();
  } catch (error) {
    $("result").textContent = "Unable to save target. " + error.message;
    $("result").hidden = false;
  }
}

function select(p) {
  $("targetYards").textContent = p.yd + " yd";
  $("choosePin").setAttribute("aria-label", "Choose target, " + p.yd + " yards");
  pin = p;
  clearMap(route);
  aim = 0;
  $("yd").textContent = p.yd;
  document.body.style.setProperty("--pin", p.color);
  [...$("chart").querySelectorAll("button")].forEach((b, i) =>
    b.setAttribute("aria-pressed", pins[i] === pin),
  );
  // Recommend a stock club while leaving power and aim under player control.
  const nearest = shots
    .filter((s) => s.power === 100)
    .reduce((a, b) =>
      Math.abs(a.carry - p.yd) < Math.abs(b.carry - p.yd) ? a : b,
    );
  $("club").value = nearest.club;
  $("power").value = 100;
  update();
}
for (const p of pins) {
  const b = document.createElement("button");
  b.style.left = 50 + p.x / 2 + "%";
  b.style.top = (340 - p.z) / 3.6 + "%";
  b.style.setProperty("--c", p.color);
  // Label outward across the center pair. Keep the far-right pin inside the map.
  b.classList.toggle("label-right", p.x >= 0 && p.x < 40);
  const label = document.createElement("span");
  label.textContent = p.yd;
  b.append(label);
  b.setAttribute("aria-label", p.yd + " yards");
  b.onclick = async () => {
    if (flying || bridge.saving) return;
    select(p);
    if (closest) await saveSelection();
  };
  $("chart").append(b);
}
for (const club of clubs) $("club").add(new Option(club, club));
$("club").onchange = $("power").oninput = update;
$("left").onclick = () => {
  aim--;
  update();
};
$("right").onclick = () => {
  aim++;
  update();
};
$("reset").onclick = () => {
  stored = stored.filter(p => (p.target === 0) !== range);
  history = [];
  clearMap(route);
  update();
};
function lock(state) {
  document.body.classList.toggle("flying", state);
  flying = state;
  if (state && document.body.classList.contains("mapOpen")) showMap(false);
  for (const control of document.querySelectorAll("button,input,select"))
    control.disabled = state;
  $("hit").textContent = state ? "In flight…" : "Hit shot";
  $("pin").style.visibility = state ? "hidden" : "visible";
}
async function swing(record, sensed = null) {
  if (flying || bridge.saving) return;
  update();
  let event;
  if (bridge.active) {
    lock(true);
    try {
      const count = stored.length;
      const id = crypto.randomUUID();
      const target = range ? null : pin;
      const capture = sensed ?? (record
        ? await bridge.send("record", rangeCheckpoint(target, aim, count))
        : null);
      if (record && !capture) { lock(false); update(); return; }
      event = rangeStroke(id, target, aim, shot, capture, count, target ? pinStops : rangeStops);
      await bridge.send("shot", event.state, event.shot);
    } catch (error) {
      lock(false);
      update();
      // An automatic watch has already returned. Retry only on explicit
      // recovery so a rejected measurement cannot score on a different turn.
      $("result").textContent = "Unable to save shot. " + error.message;
      $("result").hidden = false;
      return;
    }
  }
  update();
  lock(true);
  if (!event) {
    event = rangeStroke("preview", range ? null : pin, aim, shot, null, history.length,
      range ? rangeStops : pinStops);
  }
  showFlight(event.shot, () => finishSwing(event));
}
function showFlight(flight, finish) {
  const origin = camera?.position.clone();
  const direction = camera?.getWorldDirection(new T.Vector3());
  const look = origin?.clone().addScaledVector(direction, 32);
  clearMap(route);
  chart(flight.club);
  const landing = point(flight.first[1] / yard, radiusYards, flight.first[0] / yard);
  if (!player) line.visible = false;
  distance.hidden = false;
  function render(seconds) {
    const sample = playback(flight, seconds);
    const pos = toWorld(sample.frame);
    if (player) {
      drawPlayer(flight, sample);
      clearMap(route);
      plotFlight(route, flight, sample, mapPoint, 12);
      distance.textContent = Math.hypot(pos.x, pos.z).toFixed(1) + " yd";
      return sample.done;
    }
    ball.position.copy(pos);
    const t = sample.frame[0];
    const view = rangeCamera(t, flight);
    camera.position.copy(origin).add(world(view.advance / yard, view.lift / yard));
    // A small lateral sweep reveals the arc even on a perfectly straight shot.
    camera.position.x += Math.cos(angle()) * view.side / yard;
    camera.position.z += Math.sin(angle()) * view.side / yard;
    // Carry the landing camera along the roll without jumping back to the tee.
    if (t > flight.hang) {
      camera.position.x += pos.x - landing.x;
      camera.position.z += pos.z - landing.z;
    }
    const target = pos.clone().lerp(landing, view.lead);
    frameBall(camera, look.clone().lerp(target, view.focus), pos);
    tracer(flight, sample);
    const ground = range ? height(pos.x, -pos.z) : 0;
    const gap = Math.max(0, pos.y - ground);
    shadow.position.set(pos.x, ground + .003, pos.z);
    shadow.scale.setScalar(1 + Math.min(4, gap * .3));
    shadow.material.opacity = .64 / (1 + gap * .075);
    clearMap(route);
    plotFlight(route, flight, sample, mapPoint, 12);
    draw();
    distance.textContent = Math.hypot(pos.x, pos.z).toFixed(1) + " yd";
    return sample.done;
  }
  if (archived) return mountReplay(flight, render);
  const start = performance.now();
  function frame(now) {
    if (render((now - start) / 1000)) finish();
    else requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}
function finishSwing(event) {
  const flight = event.shot;
  const carry = flight.carry / yard;
  const mark = event.mark;
  const side = carrySideYards(flight);
  const previous = closest ? pinScore(history, pin.yd).best : null;
  if (closest) mark.target = pin.yd;
  history.push(mark);
  clearMap(route);
  plotFlight(route, flight, playback(flight, flight.time), mapPoint, 12, false);
  stored.push({...mark, target: flight.target});
  chart();
  setTimeout(() => {
    lock(false);
    update();
    // Hide the moving yardage and unlock the map before the native result
    // strip changes the viewport and makes shot inspection available.
    gameNotice("landed");
    const rows = range
      ? [
          carry.toFixed(1) + " yd carry",
          (flight.total / yard).toFixed(1) + " yd total",
          Math.abs(side) < 0.05 ? "Center" :
            Math.abs(side).toFixed(1) + (side < 0 ? " yd left" : " yd right"),
          Math.round(flight.launch.speed) + " mph ball speed",
        ]
      : [
          !mark.hit ? "Off green" : closest && (!previous || mark.miss < previous.miss)
            ? "New best" : "On green",
          closest ? (mark.miss * 3).toFixed(1) + " ft to pin" : mark.miss.toFixed(1) + " yd to pin",
          carry.toFixed(1) + " yd carry",
          (flight.total / yard).toFixed(1) + " yd total",
        ];
    // Swift already shows speed and carry below the scene during auto play.
    const summary = document.body.classList.contains("upright")
      ? (range ? [rows[1], rows[2]] : [rows[0], rows[1], rows[3]])
      : rows;
    $("result").replaceChildren(...summary.map((text, index) => {
      const row = document.createElement(index === 0 ? "b" : "span");
      // The leading number is set large, with its unit as a caption beside it.
      const [, value, unit] = (index === 0 && text.match(/^([\d.]+) (.+)$/)) || [];
      if (unit) {
        const caption = document.createElement("small");
        caption.textContent = " " + unit;
        row.append(value, caption);
      } else row.textContent = text;
      return row;
    }));
    $("result").hidden = false;
    $("pin").style.visibility = "hidden";
    arm();
  }, 750);
}
function resize() {
  if (player) {
    if (display) drawPlayer(display.flight, display.sample, display.preview);
    return;
  }
  const w = $("view").clientWidth,
    h = $("view").clientHeight;
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  renderer.setSize(w, h, false);
  draw();
}
function switchMode() {
  range = $("mode").value === "range";
  document.body.classList.toggle("range", range);
  if (!player) {
    tex.image = range ? $("lanes") : $("field");
    tex.needsUpdate = true;
    $("chartImage").src = range ? $("striped").src : targetImage;
    surround.material.color.set(range ? "#3c7045" : "#488c91");
    surround.position.y = range ? -2.1 : -0.11;
    field.geometry = range ? banks : level;
    turf.vertexColors = range;
    turf.needsUpdate = true;
    edge.visible = range;
    targets.visible = !range;
  }
  history = stored.filter(p => (p.target === 0) === range);
  $("metric").textContent = range ? "Avg carry" : closest ? "Best" : "On green";
  $("legend").innerHTML = range
    ? "25 yd lines <i></i> Center"
    : "Tap a target <i></i> Yards";
  if (player && range) $("legend").textContent = "Tap to aim · ±8°";
  select(pins[4]);
  if (range) {
    $("club").value = "7 iron";
    update();
  }
}
if (player) $("chart").addEventListener("click", event => {
  if (!range || flying || archived || bridge.saving) return;
  const r = $("chart").getBoundingClientRect();
  const right = (event.clientX - r.left) * 200 / r.width - 100;
  const forward = 340 - (event.clientY - r.top) * 360 / r.height;
  if (forward > 1) {
    aim = Math.max(-8, Math.min(8, Math.round(Math.atan2(right, forward) * 180 / Math.PI)));
    update();
    saveSelection();
  }
});
$("hit").onclick = () => swing(false);
if (bridge.active) {
  const capture = document.createElement("button");
  capture.textContent = "Record swing";
  capture.id = "capture";
  capture.onclick = () => swing(true);
  $("view").append(capture);
  $("reset").hidden = true;
}
const session = window.swingScopeSession;
let stored = session?.marks ?? [];
const closest = archived ? archived.target > 0 : bridge.active && window.swingScopeMode === "closest-to-pin";
if (archived) $("mode").value = closest ? "pins" : "range";
if (bridge.active) {
  document.body.classList.add("embedded");
  if (automatic && player) {
    document.body.classList.add("upright");
    showMap(false);
  }
  $("mode").value = closest ? "pins" : "range";
  $("mode").hidden = true;
  const title = document.createElement("strong");
  title.textContent = closest ? "Closest to the Pin" : "Driving range";
  $("mode").after(title);
  if (closest) {
    $("count").previousElementSibling.textContent = "Attempts";
    const rule = document.createElement("small");
    rule.textContent = "First landing on green counts";
    $("capture").after(rule);
    rule.id = "rule";
  }
}
$("mode").onchange = switchMode;
switchMode();
if (session || closest && window.swingScopeOptions) {
  const selectedTarget = session?.state.target ?? window.swingScopeOptions?.targetYards;
  if (!range) select(pins.find(p => p.yd === selectedTarget) ?? pins[4]);
  aim = range && selectedTarget ? 0 : session?.state.offset ?? 0;
  update();
}
resize();
let redrawReplay;
const layout = new ResizeObserver(() => {
  resize();
  redrawReplay?.();
});
layout.observe($("view"));
if (player) {
  layout.observe($("chart"));
  // WebKit can report the safe area after the first frame. The floating map
  // then moves horizontally without resizing the full-bleed camera or map.
  if (bridge.active) {
    const inset = document.createElement("div");
    inset.style.cssText = "position:fixed;visibility:hidden;width:env(safe-area-inset-right);height:1px";
    document.body.append(inset);
    layout.observe(inset);
  }
}
if (archived) {
  if (closest) select(pins.find(p => p.yd === archived.target));
  const heading = closest ? Math.atan2(pin.x, pin.z) : 0;
  aim = (archived.aim - heading) * 180 / Math.PI;
  tee();
  lock(true);
  $("legend").textContent = closest ? archived.target + " yd flag" : "Driving range";
  redrawReplay = showFlight(archived);
}

const arm = swingInput(automatic, window.webkit?.messageHandlers?.swingWatch,
  () => !flying && !bridge.saving && !document.body.classList.contains("mapOpen"), capture => swing(false, capture),
  error => { $("result").textContent = error.message; $("result").hidden = false; });
if (automatic) {
  document.body.classList.add("automatic");
  arm();
}

if (!bridge.active && !archived && (window.swingScopeLab || location.hash === "#lab")) {
  mountLab(tee, (flight, done) => {
    lock(true);
    resize();
    tee();
    showFlight(flight, () => {
      setTimeout(() => {
        lock(false);
        resize();
        done();
      }, 650);
    });
  });
}
