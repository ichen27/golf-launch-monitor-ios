import { bag, preset, shapes, solve, experiment } from "./model.js";
import {
  controls,
  diagnosticLabels,
  swingTrace,
  localFromCenter,
} from "./mechanics.js";
import { weatherControls, surfaces, normalize } from "./flight.js";
export { bag, preset, solve, experiment, swingTrace, localFromCenter };
const deliveryControls = [
  ["clubSpeed", "Club speed", "mph", 15, 135, 1],
  ["dynamicLoft", "Dynamic loft", "°", 4, 67, 0.5],
  ["attack", "Attack", "°", -15, 12, 0.5],
  ["face", "Face angle", "°", -20, 20, 0.5],
  ["path", "Club path", "°", -20, 20, 0.5],
  ["side", "Heel − / toe +", "mm", -32, 32, 1],
  ["height", "Low − / high +", "mm", -17, 17, 1],
].map(([key, label, unit, min, max, step]) => ({
  key,
  label,
  unit,
  min,
  max,
  step,
}));
const tabs = {
  Delivery: deliveryControls,
  Body: controls.slice(0, 6),
  Shaft: controls.slice(6, 9),
  Contact: controls.slice(9),
  Air: weatherControls.slice(0, 10),
  Ground: weatherControls.slice(10),
};
const explanation = {
  Delivery:
    "Right-handed · angles relative to target. Choose Body to generate club speed from torque.",
  Body: "A planar downswing drives the shaft. Club speed becomes an output. Delivery angles act as offsets.",
  Shaft:
    "Bending and twist affect the head through the torque-driven downswing.",
  Contact:
    "Percentages scale the stock head and ball. Depth controls sole entry before impact.",
  Air: "Wind blows toward the bearing. 0° is downrange. Station pressure overrides elevation.",
  Ground:
    "Grades rise along and across the shot. The trace shows clearance above the slope.",
};
const style = `
:host{display:block;background:#0e1415;color:#f3f6f4;font:14px/1.4 system-ui,sans-serif;--lime:#baf67d;--line:#30403f;color-scheme:dark}
*{box-sizing:border-box}
section{max-width:1330px;margin:auto;padding:16px}
header,nav,.row{display:flex;gap:6px;align-items:center;flex-wrap:wrap}
header{padding-bottom:12px;border-bottom:1px solid var(--line)}
strong{font-size:18px;margin-right:auto;letter-spacing:-.4px}small,p{color:#b0bfbd;font-size:12px}
button,select,input{background:#1a2425;color:inherit;border:1px solid #394747;padding:8px;border-radius:8px;font:inherit;accent-color:var(--lime)}
button,select{cursor:pointer}button:disabled,label:has(:disabled){opacity:.5}
button[aria-pressed=true]{background:#334431;color:var(--lime);border-color:#4b6544}
button.primary{background:var(--lime);color:#102313;font-weight:650}button:enabled:hover{border-color:var(--lime)}
main{display:grid;grid-template-columns:minmax(0,1.45fr) minmax(315px,1fr);gap:20px;padding-top:12px}
nav{gap:4px}nav button{padding:7px 8px}
label{display:grid;align-items:center;grid-template-columns:1fr auto;gap:2px;padding:4px 0}
label span{font-size:13px}input[type=number]{width:83px;padding:4px;text-align:right}
input[type=range]{grid-column:1/-1;width:100%;padding:0;margin:0;height:22px;touch-action:pan-y}
input[type=checkbox]{width:22px;height:22px}
svg{display:block;width:100%;background:#121c1d;margin:10px 0;border-radius:9px}
.metrics{display:grid;grid-template-columns:repeat(3,1fr);gap:10px 4px;padding:10px 0}
b{display:block;font-size:clamp(15px,2vw,23px);font-variant-numeric:tabular-nums;letter-spacing:-.45px}
.metrics div:first-child b{color:var(--lime)}
details{border-top:1px solid var(--line);padding:10px 0}
summary{cursor:pointer;color:var(--lime)}
dl{display:grid;grid-template-columns:1fr auto;font-size:13px}
dd{font-variant-numeric:tabular-nums;text-align:right} dt,dd{margin:0;padding:4px;border-bottom:1px solid var(--line)}
output{display:block;color:#ffc47b;max-width:70ch;margin-top:8px}
#ref{color:#80c9ff} [hidden]{display:none!important}
@media(max-width:950px){section{padding:9px}main{gap:10px;grid-template-columns:minmax(0,1fr) minmax(305px,1fr)}nav button{font-size:12px;padding:7px 5px}header{padding-bottom:5px}small{font-size:11px}label{padding:2px 0}header strong{font-size:15px}}
@media(max-width:660px){main{grid-template-columns:1fr}.metrics{gap:3px}svg{max-height:170px}section{padding:10px}p{margin:6px 0}}
`;
const options = (names) =>
  names.map((name) => "<option>" + name + "</option>").join("");
const fmt = (x, n = 1) => x.toFixed(n);
function graph(r, pin, top) {
  const coords = (r) => r.path.map((q) => [q[1], top ? -q[2] : q[3]]);
  const points = coords(r),
    baseline = pin ? coords(pin) : [];
  const all = [...points, ...baseline];
  const span = (i, minimum) => {
    const v = all.map((a) => a[i]),
      min = Math.min(...v);
    return [min, Math.max(minimum, Math.max(...v) - min)];
  };
  const [x, w] = span(0, 1),
    [y, h] = span(1, top ? 5 : 2);
  const xy = (q) => [24 + (492 * (q[0] - x)) / w, 171 - (137 * (q[1] - y)) / h];
  const trace = (path, index, color) => {
    const [cx, cy] = xy(path[index]);
    return (
      '<polyline fill="none" stroke="' +
      color +
      '" stroke-width="2.7" points="' +
      path.map((q) => xy(q).join(",")).join(" ") +
      '"/><circle cx="' +
      cx +
      '" cy="' +
      cy +
      '" r="5" fill="' +
      color +
      '"/>'
    );
  };
  const axis = xy([0, 0])[1];
  return (
    '<svg viewBox="0 0 540 205" aria-label="Flight profile in yards" role="img"><path stroke="#344344" d="M24 ' +
    axis +
    'H516 M147 34V171M270 34V171M393 34V171"/><g fill="#aabebb" font-size="12"><text x="24" y="20">' +
    (top ? "Overhead · right ↓" : "Side · clearance") +
    " · " +
    fmt(h / 0.9144) +
    ' yd span</text><text x="516" y="193" text-anchor="end">' +
    fmt((x + w) / 0.9144) +
    " yd downrange</text></g>" +
    (pin ? trace(baseline, pin.first, "#80c9ff") : "") +
    trace(points, r.first, "#baf67d") +
    "</svg>"
  );
}

export function mount(host, { config, onApply, onClose, onFit } = {}) {
  const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
  root.innerHTML = `<style>${style}</style><section>
 <header><strong>Physics Lab</strong><select aria-label="Club" id="club">${options(Object.keys(bag))}</select>
 <select aria-label="Shot" id="shape">${options([...shapes, "Custom"])}</select><button id="reset">Reset</button>
 <button id="share">Export test</button><button class="primary" id="apply">Compare in Unity</button><button id="close" aria-label="Close">Done</button></header>
 <output role="status"></output>
 <main><article><div class="row"><button id="side">Side</button><button id="top">Top</button><button id="pin">Pin shot</button><small id="ref"></small></div>
 <div id="chart"></div><div class="metrics"></div>
 <details id="motion" hidden><summary>Scrub the downswing</summary>
 <label><span id="clock"></span><input id="sample" aria-label="Swing time" type="range" min="0" value="0" step="1"></label>
 <div id="trace"></div><dl id="rates"></dl></details>
 <details><summary>Inspect swing and impact</summary><dl id="impact"></dl></details>
 <details><summary>Inspect flight and ground contacts</summary><dl id="ground"></dl></details>
 <small>Experimental · regulation ball · synthetic shot. Model parameters are approximate.</small></article>
 <aside><nav>${Object.keys(tabs)
   .map((name) => "<button>" + name + "</button>")
   .join("")}</nav>
 <p></p><div id="fields"></div></aside></main></section>`;
  const $ = (s) => root.querySelector(s);
  const initial = config ? structuredClone(config) : preset();
  let state = structuredClone(initial),
    tab = "Delivery",
    top = false,
    pinned,
    result;
  const set = (s, val) => {
    $(s).textContent = val;
  };
  const pressed = (el, yes) => el.setAttribute("aria-pressed", yes);
  const info = (obj, labels = {}) =>
    Object.entries(obj)
      .filter(([, v]) => Number.isFinite(v))
      .map(
        ([key, v]) =>
          "<dt>" +
          (labels[key] ?? key) +
          "</dt><dd>" +
          (v !== 0 && Math.abs(v) < 0.001 ? v.toExponential(2) : +fmt(v, 3)) +
          "</dd>",
      )
      .join("");
  function redraw() {
    pressed($("#side"), !top);
    pressed($("#top"), top);
    $("#chart").innerHTML = result ? graph(result, pinned, top) : "";
    set("#pin", pinned ? "Unpin" : "Pin shot");
    set(
      "#ref",
      pinned && result
        ? "Pinned " +
            fmt(pinned.carry) +
            " yd · Δ " +
            fmt(result.carry - pinned.carry) +
            " yd"
        : "",
    );
  }
  // Use the same integrator states for inspection and delivery.
  let samples = [];
  function inspectSwing() {
    if (!samples.length) return;
    const s = samples[Number($("#sample").value)];
    set("#clock", fmt(s.t * 1000) + " ms from the top · swing plane");
    const xy = ([x, y]) => [194 + 89 * x, 115 + 89 * y].join(",");
    const angles = s.angles;
    const path = samples
      .filter((_, i) => i % 4 === 0)
      .map((s) => xy(s.head))
      .join(" ");
    $("#trace").innerHTML =
      '<svg viewBox="0 0 420 290" role="img" aria-label="Arm and shaft in the swing plane"><polyline fill="none" stroke="#516c71" stroke-width="2" points="' +
      path +
      '"/><polyline fill="none" stroke="#86caff" stroke-width="7" stroke-linecap="round" points="194,115 ' +
      xy(s.grip) +
      '"/><polyline fill="none" stroke="#baf67d" stroke-width="4" stroke-linecap="round" points="' +
      xy(s.grip) +
      " " +
      xy(s.head) +
      '"/><circle r="6" cx="' +
      (194 + 89 * s.head[0]) +
      '" cy="' +
      (115 + 89 * s.head[1]) +
      '" fill="white"/></svg>';
    set("#rates", "");
    const labels = ["Pelvis", "Trunk", "Arms", "Grip", "Shaft"];
    $("#rates").innerHTML = info({
      ...Object.fromEntries(
        labels.map((name, i) => [name + " (rad/s)", s.rates[i]]),
      ),
      "Shaft angle (°)": (angles[4] * 180) / Math.PI,
      "Work (J)": s.workJ,
    });
  }
  $("#sample").oninput = inspectSwing;
  function trace() {
    $("#motion").hidden = !result || !state.settings.body;
    if ($("#motion").hidden || !$("#motion").open) return;
    samples = swingTrace(
      state.delivery,
      normalize(controls, state.settings),
    ).samples;
    $("#sample").max = samples.length - 1;
    inspectSwing();
  }
  $("#motion").ontoggle = trace;
  function update() {
    set("output", "");
    try {
      normalize(deliveryControls, state.delivery);
      result = solve(state);
      normalize(deliveryControls, result.delivery);
      const r = result,
        l = r.launch,
        d = r.delivery;
      const stats = [
        ["Carry", fmt(r.carry) + " yd"],
        [
          "Offline",
          fmt(Math.abs(r.offline)) + " yd " + (r.offline < 0 ? "L" : "R"),
        ],
        ["Total", fmt(r.total) + " yd"],
        ["Ball speed", fmt(l.speed) + " mph"],
        ["Launch", fmt(l.loft) + "°"],
        ["Spin", fmt(l.spin, 0) + " rpm"],
        ["Club speed", fmt(d.clubSpeed) + " mph"],
        ["Direction", fmt(l.direction) + "°"],
        ["Spin axis", fmt(l.axis) + "°"],
      ];
      $(".metrics").innerHTML = stats
        .map(
          ([key, x]) => "<div><small>" + key + "</small><b>" + x + "</b></div>",
        )
        .join("");
      $("#impact").innerHTML = info(
        {
          "Delivered loft (°)": d.dynamicLoft,
          "Attack (°)": d.attack,
          "Face (°)": d.face,
          "Path (°)": d.path,
          ...r.diagnostics,
        },
        diagnosticLabels,
      );
      $("#ground").innerHTML =
        info({
          "Density (kg/m³)": r.air.density,
          "Pressure (hPa)": r.air.pressure,
          "Peak clearance (m)": r.peak,
          "Landing (s)": r.hang,
          "Pure roll (s)": r.rollStart,
          "Rest (s)": r.rest,
          "Final elevation (m)": r.elevation,
        }) +
        r.contacts
          .map((c, i) =>
            info({
              ["Contact " + (i + 1) + " (s)"]: c.time,
              "Normal (N·s)": c.normalNs,
              "Shear (N·s)": c.shearNs,
              "Turf loss impulse (N·s)": c.ploughNs,
              "Loss (J)": c.lostJ,
              "Spin (rpm)": c.spinRpm,
            }),
          )
          .join("");
    } catch (e) {
      result = null;
      set("output", e.message);
      for (const s of [".metrics", "#impact", "#ground"]) set(s, "");
    }
    for (const s of ["#apply", "#share", "#pin"]) $(s).disabled = !result;
    trace();
    redraw();
  }
  function fields() {
    for (const button of root.querySelectorAll("nav button"))
      pressed(button, button.textContent === tab);
    $("#club").value = state.delivery.club;
    const o = state.settings;
    set(
      "p",
      explanation[tab] +
        (tab === "Delivery" && state.settings.body
          ? " Torque mode sets speed."
          : ""),
    );
    const section = $("#fields");
    section.replaceChildren();
    const target = tab === "Delivery" ? state.delivery : o;
    if (tab === "Air" && onFit) {
      const fit = document.createElement("button");
      fit.textContent = "Try historical drag and lift";
      section.append(fit);
      fit.onclick = async () => {
        fit.disabled = true;
        try {
          const { drag, lift } = await onFit();
          if (state.settings !== o) return;
          Object.assign(o, { drag, lift });
          fields();
          update();
        } catch {
          set(
            "output",
            "Historical fit unavailable. Check your private connection.",
          );
        } finally {
          fit.disabled = false;
        }
      };
    }
    if (tab === "Ground") {
      section.innerHTML =
        "<label>Landing surface<select>" +
        options(surfaces) +
        "</select></label>";
      section.querySelector("select").value = o.surface;
      section.querySelector("select").onchange = (e) => {
        o.surface = e.target.value;
        update();
      };
    }
    const group = tab === "Shaft" ? [controls[0], ...tabs.Shaft] : tabs[tab];
    for (const { key, label, unit, min, max, step } of group) {
      const row = document.createElement("label");
      const body = key === "body";
      row.innerHTML =
        "<span>" +
        label +
        (unit ? " · " + unit : "") +
        "</span>" +
        (body
          ? '<input type="checkbox">'
          : '<input type="number" step="any" min="' +
            min +
            '" max="' +
            max +
            '"><input aria-label="' +
            label +
            '" type="range" step="' +
            step +
            '" min="' +
            min +
            '" max="' +
            max +
            '">');
      section.append(row);
      for (const el of row.querySelectorAll("input")) {
        el.dataset.key = key;
        if (body) el.checked = !!target[key];
        else el.value = +fmt(target[key], 3);
        el.disabled = !!(
          ((tab === "Body" || tab === "Shaft") && !body && !o.body) ||
          (key === "clubSpeed" && o.body) ||
          (key === "altitude" && o.pressure)
        );
        el.oninput = () => {
          if (el.value === "") return;
          let v = body ? Number(el.checked) : Number(el.value);
          if (key === "pressure" && el.type === "range" && v < 500)
            v = v < 250 ? 0 : 500;
          target[key] = v;
          if (tab === "Delivery") $("#shape").value = "Custom";
          if (body) fields();
          else {
            for (const i of row.querySelectorAll("input"))
              if (i !== el || i.type === "range") i.value = v;
            if (key === "pressure")
              for (const i of section.querySelectorAll("[data-key=altitude]"))
                i.disabled = !!v;
          }
          update();
        };
        if (el.type === "number")
          el.onchange = () => {
            el.value = target[key];
          };
      }
    }
  }
  function load(config, shape) {
    state = structuredClone(config);
    $("#shape").value = shape;
    $("#shape").dataset.previous = shape;
    fields();
    update();
  }
  function choose(club, shape) {
    const next = preset(club, shape);
    const previous = $("#shape").dataset.previous;
    const { depth, grass } = next.settings;
    next.settings = { ...state.settings };
    if (shape === "Heavy" || previous === "Heavy")
      Object.assign(next.settings, { depth, grass });
    load(next, shape);
  }
  $("#club").onchange = (e) => choose(e.target.value, "Stock");
  $("#shape").onchange = (e) => {
    if (e.target.value !== "Custom")
      choose(state.delivery.club, e.target.value);
  };
  $("#shape").lastElementChild.disabled = true;
  $("#side").onclick = () => {
    top = false;
    redraw();
  };
  $("#top").onclick = () => {
    top = true;
    redraw();
  };
  $("#pin").onclick = () => {
    pinned = pinned ? null : result;
    redraw();
  };
  $("#reset").onclick = () => load(initial, config ? "Custom" : "Stock");
  for (const b of root.querySelectorAll("nav button"))
    b.onclick = () => {
      tab = b.textContent;
      fields();
    };
  $("#close").hidden = !onClose;
  $("#close").onclick = onClose ?? null;
  $("#apply").hidden = !onApply;
  $("#apply").onclick = async () => {
    const snapshot = structuredClone(state);
    $("section").inert = true;
    try {
      await onApply(snapshot, result);
    } catch (e) {
      set("output", e.message);
    } finally {
      $("section").inert = false;
    }
  };
  $("#share").onclick = () => {
    const json = JSON.stringify(experiment(state, result));
    const native = globalThis.webkit?.messageHandlers?.shareEngine;
    if (native) return native.postMessage(json);
    const a = document.createElement("a");
    a.href = URL.createObjectURL(
      new Blob([json], { type: "application/json" }),
    );
    a.download = "physics-test.json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 30000);
  };
  load(initial, config ? "Custom" : "Stock");
}
