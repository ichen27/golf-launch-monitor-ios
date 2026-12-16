import { contact, controls, presets as examples, profiles, stock } from "./impact.js";
import { mechanics } from "../engine/mechanics.js";
import { preset } from "../engine/model.js";
import { simulate, yard, foot } from "../physics.js";

const level = { height: () => 0, surface: () => "fairway" };
const signed = n => Math.abs(n) < .05 ? "0.0°" : (n > 0 ? "+" : "") + n.toFixed(1) + "°";
const offset = (n, low, high) => n ? Math.abs(n) + " " + (n < 0 ? low : high) : "";
const $ = id => document.getElementById(id);

// Shot Lab labels use the short club names from the game. Draw, fade,
// hook, slice and chip use the same deliveries as the Physics Lab controls.
function sharedPreset(name, club, label = club) {
  const { clubSpeed, dynamicLoft, ...delivery } = preset(club, name).delivery;
  return { ...delivery, club: label, speed: clubSpeed, loft: dynamicLoft };
}
export const presets = {
  ...examples,
  Draw: sharedPreset("Draw", "7 Iron", "7 iron"),
  Fade: sharedPreset("Fade", "7 Iron", "7 iron"),
  Hook: sharedPreset("Hook", "Driver"),
  Slice: sharedPreset("Slice", "Driver"),
  Chip: sharedPreset("Chip", "Sand wedge", "SW"),
};

export function labLaunch({ speed, loft, ...delivery }) {
  // The sliders give angles at face center. Mechanics applies wood curvature once.
  return mechanics({ ...delivery, clubSpeed: speed, dynamicLoft: loft }).launch;
}

export function labShot(input) {
  const launch = labLaunch(input);
  return { ...simulate(level, [0, 0], 0, launch), launch };
}

// The lab has no session bridge. Only the physics, tee and animation are shared.
export function mountLab(preview, play) {
  document.body.classList.add("lab");
  const panel = document.createElement("section");
  panel.id = "labPanel";
  panel.innerHTML = `
    <div class="labChoices">
      <select id="labClub" aria-label="Test club"></select>
      <select id="labPreset" aria-label="Shot preset"></select>
    </div>
    <div id="labSliders"></div>
    <div id="labActions"><button id="labReset">Reset</button>
      <button id="labPlay">Play shot</button></div>`;
  document.querySelector("main").append(panel);
  $("view").insertAdjacentHTML("beforeend", `
    <div id="labTotals" class="labGlass"></div>
    <div id="labError" role="alert" hidden></div>
    <div id="labStrike" class="labGlass">
      <div><b>Impact</b><button id="labCenter">Center</button></div>
      <svg id="labFace" role="group" aria-label="Drag impact from heel to toe or low to high" tabindex="0" viewBox="0 0 180 92">
        <defs>
          <linearGradient id="steel" x2="0" y2="1">
            <stop stop-color="#e0e9e7"/><stop offset="0.52" stop-color="#92afaf"/><stop offset="1" stop-color="#517577"/>
          </linearGradient>
          <pattern id="grooves" width="180" height="7" patternUnits="userSpaceOnUse">
            <path d="M21 3H159" stroke="#263f44" stroke-width="1.4"/>
          </pattern>
        </defs>
        <path id="head" fill="url(#steel)" stroke="#f2fcff" stroke-width="2"
          d="M4 47Q4 7 83 3Q170 -2 176 40Q180 83 103 89Q13 92 4 47Z"/>
        <ellipse cx="90" cy="46" rx="78" ry="38" fill="url(#grooves)"/>
        <path d="M90 5V87 M12 46H168" stroke="white" stroke-dasharray="3 3"/>
        <circle id="labContact" cx="90" cy="46" r="9" fill="#ff8a1f" stroke="#0f0c0a" stroke-width="3"/>
      </svg>
      <div class="labEnds"><span>Heel</span><span>Toe</span></div>
      <output id="labPoint"></output>
    </div>
    <div id="labNumbers" class="labGlass"></div>`);
  for (const club of Object.keys(profiles)) $("labClub").add(new Option(club));
  for (const name of Object.keys(presets)) $("labPreset").add(new Option(name));
  const custom = new Option("Custom");
  custom.disabled = true;
  $("labPreset").add(custom);
  let input, flight, pending;
  const sliders = {};
  const rows = (values) => values.map(([name, value]) =>
    `<span><small>${name}</small><b>${value}</b></span>`).join("");
  function refresh() {
    for (const [key, slider] of Object.entries(sliders)) {
      slider.value = input[key];
      const value = input[key];
      const hint = key === "face" ? (value > 0 ? "open" : "closed")
        : key === "path" ? (value > 0 ? "in to out" : "out to in")
        : key === "attack" ? (value > 0 ? "up" : "down") : "";
      slider.previousElementSibling.textContent = key === "speed" ? value + " mph"
        : signed(value) + (value && hint ? " " + hint : "");
    }
    $("labContact").setAttribute("cx", 90 + input.side * 69 / 32);
    $("labContact").setAttribute("cy", 46 - input.height * 32 / 17);
    const spot = [offset(input.side, "heel", "toe"), offset(input.height, "low", "high")];
    $("labPoint").textContent = spot.filter(Boolean).join(" · ") + (spot.some(Boolean) ? " mm" : "Drag to move");
    try {
      flight = labShot(input);
      const { launch } = flight;
      const side = flight.first[1] / yard;
      $("labTotals").innerHTML = rows([
        ["Carry", (flight.carry/yard).toFixed(1) + " yd"],
        ["Lateral", Math.abs(side) < .05 ? "Center" : Math.abs(side).toFixed(1) + (side < 0 ? " yd L" : " yd R")],
        ["Peak", Math.round(flight.peak/foot) + " ft"],
        ["Total", (flight.total/yard).toFixed(1) + " yd"],
      ]);
      $("labNumbers").innerHTML = rows([
        ["Face to path", signed(input.face - input.path)],
        ["Ball speed", launch.speed.toFixed(1) + " mph"],
        ["Launch", launch.loft.toFixed(1) + "°"],
        ["Start", signed(launch.direction)],
        ["Spin", Math.round(launch.spin) + " rpm"],
        ["Axis", signed(launch.axis)],
      ]);
      $("labError").hidden = true;
    } catch (error) {
      flight = null;
      $("labError").textContent = error.message;
      $("labError").hidden = false;
    }
    $("labTotals").hidden = $("labNumbers").hidden = !flight;
    $("labPlay").disabled = !flight;
    cancelAnimationFrame(pending);
    pending = requestAnimationFrame(() => preview(flight));
  }
  function adjust(values) {
    input = { ...input, ...values };
    $("labPreset").value = "Custom";
    refresh();
  }
  function load(values, name = "Custom") {
    input = { ...values };
    $("labClub").value = input.club;
    $("labPreset").value = name;
    refresh();
  }
  for (const [key, [title, min, max, step]] of Object.entries(controls)) {
    const label = document.createElement("label");
    label.innerHTML = `${title}<output></output><input type="range" aria-label="${title}" min="${min}" max="${max}" step="${step}">`;
    const slider = label.querySelector("input");
    sliders[key] = slider;
    slider.oninput = () => adjust({ [key]: slider.valueAsNumber });
    $("labSliders").append(label);
  }
  const face = $("labFace");
  function move(e) {
    const rect = face.getBoundingClientRect();
    adjust(contact(((e.clientX - rect.left) / rect.width - .5) * 180/69,
      (.5 - (e.clientY - rect.top) / rect.height) * 92/32));
  }
  face.onpointerdown = e => {
    if (!e.isPrimary) return;
    face.setPointerCapture(e.pointerId);
    move(e);
  };
  face.onpointermove = e => { if (face.hasPointerCapture(e.pointerId)) move(e); };
  face.onkeydown = e => {
    const delta = {ArrowLeft:[-1,0], ArrowRight:[1,0], ArrowUp:[0,1], ArrowDown:[0,-1]}[e.key];
    if (!delta) return;
    e.preventDefault();
    adjust(contact((input.side + delta[0])/32, (input.height + delta[1])/17));
  };
  $("labCenter").onclick = () => adjust({ side: 0, height: 0 });
  $("labClub").onchange = e => load(stock(e.target.value));
  $("labPreset").onchange = e => load(presets[e.target.value], e.target.value);
  $("labReset").onclick = () => load(stock(input.club));
  $("labPlay").onclick = () => {
    if (!flight) return;
    cancelAnimationFrame(pending);
    play({ ...flight, club: input.club }, refresh);
  };
  load(presets.Straight, "Straight");
  window.webkit?.messageHandlers?.replayReady?.postMessage("ready");
}
