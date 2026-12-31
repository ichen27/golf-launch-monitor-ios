import { test } from "node:test";
import { courseProjection, pathTo } from "./display.js";
import { courseCameraTravel, playback } from "./playback.js";
import assert from "node:assert/strict";
import { practicePoint } from "./shotMap.js";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { runInNewContext } from "node:vm";
import * as scale from "./scale.js";
import { angle, dist, inside, move, makeCourse, bag, blue, pars, simulate } from "./physics.js";

const read = (name) => readFileSync(new URL(name, import.meta.url));
const resource = (name) => read("../Unity/Assets/Resources/" + name);
const player = JSON.parse(resource("Pebble.json"));
const layout = JSON.parse(read("layout.json"));
const grid = gunzipSync(read("height.gz"));
const course = makeCourse(
  layout,
  new Uint16Array(grid.buffer, grid.byteOffset, grid.length / 2),
);
const pair = ({ x, y }) => [x, y];

test("Unity preserves the terrain samples, surface order, holes and clubs", () => {
  assert.deepEqual(resource("PebbleDEM.bytes"), read("height.gz"));
  assert.equal(player.width, course.w);
  assert.equal(player.height, course.h);
  assert.deepEqual(
    player.holes.map((h) => h.route.map(pair)),
    layout.paths,
  );
  assert.deepEqual(
    player.holes.map((h) => h.yards),
    blue,
  );
  assert.deepEqual(
    player.holes.map((h) => h.par),
    pars,
  );
  assert.deepEqual(
    player.clubs.map((c) => [c.name, c.speed, c.loft, c.spin]),
    bag,
  );
  assert.deepEqual(
    player.areas.map((a) => [a.type, a.rings.map((r) => r.points.map(pair))]),
    Object.entries(layout.layers)
      .flatMap(([type, areas]) => areas.map((rings) => [type, rings]))
      .reverse(),
  );
});

test("Pebble's imported blue tees, current scorecard and direct flag distances stay distinct", () => {
  // Pebble Beach's 2024 and 2026 editions share a URL. See docs/PEBBLE.md.
  const blue2026 = [
    378, 509, 397, 333, 189, 498, 107, 416, 483,
    444, 370, 202, 401, 559, 392, 400, 182, 541,
  ];
  const imported = player.holes.map(h => h.yards);
  const par = player.holes.map(h => h.par);
  const sum = (items) => items.reduce((a, b) => a + b, 0);
  assert.deepEqual(par, [4, 5, 4, 4, 3, 5, 3, 4, 4, 4, 4, 3, 4, 5, 4, 4, 3, 5]);
  assert.equal(sum(par), 72);
  assert.equal(sum(blue2026), 6801);
  assert.equal(sum(imported), 6802);
  assert.deepEqual(imported, blue2026.map((v, i) => i === 14 ? 393 : v));

  // Frozen geometry check, to 0.01 yd. Doglegs such as 14 and 18 give
  // substantially different answers if a measurement follows the route.
  const direct = player.holes.map(({ route }) =>
    Number((dist(pair(route[0]), pair(route.at(-1))) / scale.yard).toFixed(2)),
  );
  assert.deepEqual(direct, [
    359.18, 508.98, 382.84, 332.82, 189, 497.99, 106.46, 410.07, 480.26,
    440.37, 365.49, 201.74, 400.99, 516.05, 392.88, 394.27, 178.34, 503.27,
  ]);
});

test("Unity player fixtures match current browser trajectories for all 234 tee shots", () => {
  for (const [i, path] of layout.paths.entries()) {
    const heading = angle(path[0], path.at(-1));
    for (const [j, club] of player.clubs.entries()) {
      const shot = simulate(course, path[0], heading, {
        ...club,
        axis: 0,
        direction: 0,
      });
      assert.ok(Math.abs(shot.trace[0][3] - course.height(path[0]) - scale.ballRadius) < 1e-7);
      assert.ok(
        Math.abs(shot.carry - player.holes[i].carries[j]) < 1e-5,
        `Hole ${i + 1} ${club.name}`,
      );
    }
  }
});

function contours(name, width, height, scale) {
  const bytes = gunzipSync(resource("Links" + name + ".bytes"));
  assert.equal(bytes.length, width * height * scale * scale * 4);
  return (x, y, channel) => {
    const col = Math.floor(x * scale);
    const row = Math.floor(y * scale);
    return (bytes[4 * (col + row * width * scale) + channel] - 128) / 32;
  };
}

test("equipment and unit conversions match the reviewed dimensions in docs/GOLF-SCALE.md", () => {
  // Independent references catch a coordinated change in both renderers.
  const reference = {
    yard: .9144, foot: .3048, ballDiameter: .04267, cupRadius: .054,
    markerDiameter: .127, poleHeight: 2.286, poleDiameter: .0127, flagWidth: .508, flagHeight: .3556,
  };
  const unity = ["GolfFlight", "PebbleCourse"].map(name =>
    read("../Unity/Assets/" + name + ".cs").toString()).join("\n");
  for (const [name, metres] of Object.entries(reference)) {
    assert.equal(scale[name], metres, name);
    const field = name[0].toUpperCase() + name.slice(1);
    const value = unity.match(new RegExp(`\\b${field}\\s*=\\s*([0-9.]+)f`));
    assert.equal(Number(value?.[1]), metres, "Unity " + field);
  }
  assert.equal(scale.ballRadius, reference.ballDiameter / 2);
  const native = read("../iOS/Core/Calibration.swift").toString();
  const physics = read("../rust/lead/src/launch.rs").toString();
  assert.equal(Number(native.match(/let radius = ([\d.]+)/)[1]), scale.ballRadius);
  assert.equal(Number(physics.match(/^pub const RADIUS: f64 = ([\d.]+)/m)[1]), scale.ballRadius);
});

test("the imported ball is regulation size on all three axes", () => {
  const kit = "../Unity/Assets/CoastalKit/Generated/";
  const prefab = read(kit + "Prefabs/Pearl Ball.prefab").toString();
  const mesh = read(kit + "Meshes/Pearl Ball Shell.asset").toString();
  const transforms = [...prefab.matchAll(/m_LocalScale: \{([^}]+)\}/g)];
  const extent = mesh.split("m_LocalAABB:")[1].match(/m_Extent: \{([^}]+)\}/)[1];
  // Shell and parent. Unity's build check also measures the instantiated renderer.
  assert.equal(transforms.length, 2);
  for (const axis of "xyz") {
    const component = v => Number(v.match(new RegExp(axis + ": ([0-9.]+)"))[1]);
    const factor = transforms.reduce((s, [, vector]) => s * component(vector), 1);
    assert.ok(Math.abs(factor * scale.yard - scale.ballDiameter) < 1e-7, axis);
    const mm = 2000 * component(extent) * factor * scale.yard;
    assert.ok(Math.abs(mm - 42.67) < .25, `Ball shell on ${axis} measures ${mm} mm`);
  }
});

function* sources(directory, extension) {
  for (const entry of readdirSync(directory, {withFileTypes: true})) {
    if (entry.name === "node_modules" || entry.name.startsWith(".")) continue;
    const url = new URL(entry.name + (entry.isDirectory() ? "/" : ""), directory);
    if (entry.isDirectory()) yield* sources(url, extension);
    else if (entry.isFile() && entry.name.endsWith(extension) && !entry.name.endsWith(".test.js"))
      yield [url, readFileSync(url, "utf8")];
  }
}

test("ball sizing belongs to placement, never to a camera or playback script", () => {
  // Include new game modes automatically. Allow only the shared placement assignment.
  const assets = new URL("../Unity/Assets/", import.meta.url);
  for (const [url, text] of sources(assets, ".cs")) {
    let source = text;
    if (url.href === new URL("GolfFlight.cs", assets).href) {
      const placement = /ball\.localScale\s*=\s*Vector3\.one\s*\*\s*\(BallDiameter\s*\/\s*metresPerUnit\);/;
      assert.match(source, placement);
      source = source.replace(placement, "");
    }
    assert.doesNotMatch(source, /\bball\s*\.\s*(?:transform\s*\.\s*)?localScale\s*[-+*/]?=(?!=)/i, url.pathname);
  }
  for (const [url, source] of sources(new URL("./", import.meta.url), ".js"))
    assert.doesNotMatch(source, /\bball\s*\.\s*scale\b/i, url.pathname);
  for (const [scene, unit] of [["PebbleWorld", "1"], ["CoveRange", "PebbleCourse.Yard"], ["Tour/TourWorld", "Yard"]]) {
    const source = read("../Unity/Assets/" + scene + ".cs").toString();
    const call = source.match(/GolfScale\.PlaceBall\(ball,\s*[^,]+,\s*([\w.]+)\)/);
    assert.equal(call?.[1], unit, scene + " ball units");
  }
  assert.match(read("scene.js").toString(), /SphereGeometry\(ballRadius\s*,/);
  const range = read("range/play.js").toString();
  assert.match(range, /radiusYards\s*=\s*ballRadius\s*\/\s*yard\b/);
  assert.match(range, /SphereGeometry\(radiusYards\s*,/);
});

test("course and practice overlays match the native map and preserve yardage", () => {
  const canvas = (file, id) => {
    const tag = read(file).toString().match(new RegExp(`<canvas [^>]*id="${id}"[^>]*>`))[0];
    return ["width", "height"].map(attr => Number(tag.match(new RegExp(attr + '="([0-9]+)"'))[1]));
  };
  assert.deepEqual(canvas("shell.html", "map"), [408, 700]);
  for (const id of ["marks", "route"])
    assert.deepEqual(canvas("range/index.html", id), [600, 1080]);
  assert.match(read("style.css").toString(), /#map\s*\{[^}]*aspect-ratio:\s*408\s*\/\s*700/);
  assert.match(read("range/style.css").toString(), /#chart\s*\{[^}]*aspect-ratio:\s*5\s*\/\s*9/);
  const native = read("../Unity/Assets/Tour/LinksMap.cs").toString();
  assert.match(native, /embeddedCourse\s*\?\s*408\s*:\s*practice\s*\?\s*500\s*:\s*450/);
  assert.match(native, /embeddedCourse\s*\?\s*700\s*:\s*900/);
  assert.match(native, /camera\.aspect\s*=\s*\(float\)width\s*\/\s*pixelsHigh\s*;/);
  assert.match(read("../Unity/Assets/GolfTurf.cs").toString(), /embeddedCourse:\s*display != null/);
  const origin = practicePoint([0, 0]);
  assert.deepEqual(origin, [100, 340]);
  for (const delta of [[20, 0], [0, 20], [12, -16]]) {
    const pixel = practicePoint(delta.map(v => v * scale.yard));
    assert.ok(Math.abs(dist(origin, pixel) - 20) < 1e-7);
  }
});

test("mapped fairways, greens and bunkers preserve real-world dimensions", () => {
  const { paths, layers } = layout;
  function area(ring) {
    return Math.abs(ring.reduce((sum, [x, y], i) => {
      const [a, b] = ring[(i + 1) % ring.length];
      return sum + x * b - y * a;
    }, 0)) / 2;
  }
  const greens = paths.map(path => layers.green.find(([ring]) => inside(path.at(-1), ring)));
  const squareFeet = greens.map(([outer, ...holes]) =>
    (area(outer) - holes.reduce((sum, ring) => sum + area(ring), 0)) / scale.foot ** 2);
  // Published approximate dimensions and measurement conventions in docs/GOLF-SCALE.md.
  const mean = squareFeet.reduce((sum, size) => sum + size, 0) / greens.length;
  assert.ok(Math.abs(mean - 3500) < 350);
  const pin = paths[17].at(-1);
  const nearby = layers.bunker.filter(([ring]) => ring.some(p => dist(p, pin) < 30));
  const span = Math.max(...nearby.map(([ring]) =>
    Math.max(...ring.map(p => Math.max(...ring.map(q => dist(p, q))))))) / scale.yard;
  assert.ok(Math.abs(span - 140) < 7);

  // Cross-sections perpendicular to the route, 250 yd from each par 4 and 5 tee.
  const cut = contours("Course", player.width, player.height, 1);
  const widths = [];
  for (const [i, path] of paths.entries()) {
    if (pars[i] === 3) continue;
    let remaining = 250 * scale.yard, j = 1;
    while (dist(path[j - 1], path[j]) < remaining) {
      remaining -= dist(path[j - 1], path[j]);
      j++;
    }
    const bearing = angle(path[j - 1], path[j]);
    const centre = move(path[j - 1], bearing, remaining);
    const [ring] = layers.fairway.find(([r]) => inside(centre, r));
    function width(onFairway) {
      let yards = 0;
      for (const side of [-1, 1]) {
        for (let k = 0; k < 1000; k++) {
          const p = move(centre, bearing + side * Math.PI / 2, k * scale.yard / 10);
          if (!onFairway(p)) break;
          yards += .1;
        }
      }
      return yards;
    }
    const model = width(p => inside(p, ring));
    const rendered = width(([x, y]) => cut(x, y, 2) < 0);
    assert.ok(Math.abs(model - rendered) < 2, `Hole ${i + 1}: ${model} vs ${rendered}`);
    widths.push(model);
  }
  assert.equal(widths.length, 14);
  assert.ok(Math.abs(widths.reduce((a, b) => a + b) / widths.length - 43) < 5);
});

test("Tour contours use the same course coordinates as the lie model", () => {
  const cut = contours("Course", player.width, player.height, 1);
  // Every mapped boundary must be near zero in its signed-distance channel.
  // Allow two one-metre cells for rasterization around acute corners.
  for (const [channel, type] of ["green", "bunker", "fairway", "tee"].entries()) {
    for (const [index, polygon] of layout.layers[type].entries()) {
      for (const [x, y] of polygon.flat()) {
        if (x < 0 || y < 0 || x >= player.width || y >= player.height) continue;
        const offset = cut(x, y, channel);
        assert.ok(Math.abs(offset) <= 2, `${type} ${index} at (${x}, ${y}) is ${offset} m from its contour`);
      }
    }
  }
  for (const hole of player.holes) {
    const tee = hole.route[0],
      pin = hole.route.at(-1);
    assert.ok(cut(tee.x, tee.y, 3) < 0);
    assert.ok(cut(pin.x, pin.y, 0) < 0);
  }
  let samples = 0;
  for (let y = 0.5; y < player.height; y += 5) {
    for (let x = 0.5; x < player.width; x += 5) {
      const bed = cut(x, y, 1);
      if (Math.abs(bed) > 0.75 && bed < 3 && course.height([x, y]) > 2) {
        assert.equal(bed < 0, course.surface([x, y]) === "bunker");
        samples++;
      }
    }
  }
  assert.ok(samples > 250);
});

test("Tour practice cuts keep every target, pond and ocean on the correct side", () => {
  const { pins, spots } = JSON.parse(resource("Cove.json"));
  const range = contours("Range", 200, 360, 2);
  const drill = contours("Pins", 200, 360, 2);
  for (const p of pins) {
    assert.ok(drill(100 + p.x, 340 - p.z, 0) < -3);
    assert.ok(drill(100 + p.x, 340 - p.z, 3) > 0);
    assert.ok(drill(100 + p.x + p.radius + 1, 340 - p.z, 0) > 0);
  }
  for (const p of spots) assert.ok(range(100 + p.x, 340 - p.z, 0) < -3);
  assert.ok(range(113, 307, 1) < -1);
  assert.ok(range(139, 280, 3) < 0);
  assert.ok(drill(195, 255, 3) < 0);
  for (const field of [range, drill]) assert.ok(field(100, 340, 3) > 3);
});

test("the seven range lies retain their green, sand, fairway and shore contours", () => {
  const range = contours("Range", 200, 360, 2);
  // Ball centres from the seven close-ups, in range yards. Sample the half-yard
  // cell containing each ball, allowing for the offset to the cell centre.
  function lie(x, z) {
    const at = channel => range(100 + x, 340 - z, channel);
    assert.ok(at(1) > 0 && at(3) > 0, `sand or water at (${x}, ${z})`);
    return { green: at(0), fairway: at(2) };
  }
  const putting = lie(-18, 48), surround = lie(-10.8, 48);
  assert.ok(putting.green < 0);
  assert.ok(surround.green > 0 && surround.green < 1.3);
  const fairway = lie(20, 265), secondary = lie(39.95, 265), rough = lie(42.6, 265);
  assert.ok([fairway, secondary, rough].every(p => p.green > 1.3));
  assert.ok(fairway.fairway < 0);
  assert.ok(secondary.fairway > 0 && secondary.fairway < 1.65);
  assert.ok(rough.fairway > 1.65 && rough.fairway < 127 / 32);
  // The original signed channels saturate before these two lies diverge.
  for (const x of [48.4, 58.5])
    assert.deepEqual(lie(x, 265), { green: 127 / 32, fairway: 127 / 32 });
});

test("the range mesh has room for deep rough and fescue beyond the signed field", () => {
  const range = contours("Range", 200, 360, 2);
  // Independent reference for the outer lies. Search all maintained cells,
  // including those on other rows where the fairway bends toward the ball.
  let deep = Infinity, fescue = Infinity;
  for (let y = .25; y < 360; y += .5) {
    for (let x = .25; x < 200; x += .5) {
      if (Math.min(range(x, y, 0), range(x, y, 2)) > 0) continue;
      const dz = 340 - y - 265;
      deep = Math.min(deep, Math.hypot(x - 100 - 48.4, dz));
      fescue = Math.min(fescue, Math.hypot(x - 100 - 58.5, dz));
    }
  }
  assert.ok(Math.abs(deep - 9.5) < .5);
  assert.ok(Math.abs(fescue - 17.5) < .5);
  const terrain = read("../Unity/Assets/Tour/LinksTerrain.cs").toString();
  const [, limit] = terrain.match(/\blimit\s*=\s*([\d.]+)f/);
  assert.ok(Number(limit) > fescue);
  assert.match(terrain, /ground\.SetUVs\(1, cover\);\s+ground\.SetUVs\(2, cuts\);/);
});

test("native overhead markers and tap coordinates match the Unity camera on all holes", () => {
  for (const {route} of player.holes) {
    const tee = pair(route[0]), pin = pair(route.at(-1));
    const {point, back} = courseProjection(tee, pin);
    const span = Math.max(154, Math.hypot(pin[0]-tee[0], pin[1]-tee[1]) * 1.25);
    const h = angle(tee, pin);
    for (const direction of [h, h + Math.PI / 2]) {
      const pixels = dist(point(tee), point(move(tee, direction, 20)));
      assert.ok(Math.abs(pixels - 20 * 700 / span) < 1e-7);
    }
    for (const {x, y} of route) {
      const [px, py] = point([x, y]);
      const [east, south] = back(px, py);
      assert.ok(Math.hypot(east-x, south-y) < 1e-7);
      const dx = x - (tee[0]+pin[0])/2, dy = y - (tee[1]+pin[1])/2;
      assert.ok(Math.abs(px/408 - (.5 + (700/408)*(dy*Math.cos(h)-dx*Math.sin(h))/span)) < 1e-7);
      assert.ok(Math.abs(py/700 - (.5 - (dx*Math.cos(h)+dy*Math.sin(h))/span)) < 1e-7);
    }
    assert.ok(point(pin)[1] < point(tee)[1]);
  }
});

test("native tracer follows the saved clock on long flights, seeks and roll", () => {
  const trace = Array.from({length: 2001}, (_, i) => [i/100, i, -i, i/2]);
  const flight = {time: 20, trace};
  for (const t of [0, 12.123, 20, 4.567, 0]) {
    const sample = playback(flight, t);
    const path = pathTo(flight, sample);
    assert.ok(path.length <= 600);
    assert.deepEqual(path.slice(-3), sample.frame.slice(1));
    for (let i = 0; i < path.length; i += 3) assert.ok(path[i] <= t*100+1e-6);
  }
  assert.deepEqual(pathTo(null, null), []);
});

test("course camera gives the ball a head start and trails the curved path through seeks", () => {
  const shot = {hang: 6, time: 8, trace: [
    [0, 500, 300, 10], [1, 560, 298, 21], [3, 650, 310, 32],
    [6, 710, 330, 12], [8, 721, 334, 11],
  ]};
  const at = t => courseCameraTravel(shot, t);
  assert.deepEqual(at(.7), [0, 0, 0]);
  assert.ok(at(1)[0] > 0 && at(1)[0] < 12);
  assert.deepEqual(at(4), [150, 10, 22]);
  assert.deepEqual(at(6), at(8));
  assert.ok(at(8)[0] < 210);
  assert.deepEqual(at(3), [105, 4, 16.5]);
  assert.deepEqual(at(0), [0, 0, 0]);
});

test("short chips shorten the camera delay and never track ahead of the ball", () => {
  for (const hang of [0, .3, .9, 2, 3.6, 7]) {
    const shot = {hang, time: 8, trace: [[0, 0, 0, 0], [8, 80, 0, 0]]};
    let last = 0;
    for (let i = 0; i <= 100; i++) {
      const t = hang * i / 100;
      const [x] = courseCameraTravel(shot, t);
      assert.ok(x >= last && x <= t * 10);
      if (hang && i === 50) assert.ok(x > 0 && x < t * 10);
      last = x;
    }
  }
});

test("Dimple and Arc Lab build their players without a Unity splash screen", () => {
  const build = read("../Unity/Assets/Editor/CoveBuild.cs").toString();
  assert.match(build, /PlayerSettings\.SplashScreen\.show = false;/);
  assert.match(build, /PlayerSettings\.SplashScreen\.showUnityLogo = false;/);
});

test("Arc Lab uses the existing range in a dedicated Web player with level, host-supplied positions", () => {
  const source = (file) => read("../Unity/Assets/" + file + ".cs").toString();
  const replay = source("ArcReplay");
  assert.match(replay, /^#if UNITY_WEBGL && !UNITY_EDITOR/);
  assert.match(source("ArcGolfer"), /^#if UNITY_WEBGL && !UNITY_EDITOR/);
  assert.match(source("CoveRange"), /#if UNITY_WEBGL && !UNITY_EDITOR\s+PrepareArcReplay\(\);\s+#else\s+Switch\(Mode\.Pebble\)/);
  assert.match(source("Editor/CoveBuild"), /Build\(BuildTarget\.WebGL, "Builds\/range"\)/);
  assert.match(source("Tour/LinksTerrain"), /if \(layout == LinksStyle\.Layout\.Range && ReplayPlane\)\s+return 0;/);
  assert.match(replay, /gameObject\.name = "ArcReplay"/);
  assert.match(replay, /public void ShowFrame\(string json\)/);
  assert.match(replay, /new Vector3\(xyz\[i \+ 1\], xyz\[i \+ 2\], xyz\[i\]\) \/ PebbleCourse\.Yard/);
  assert.match(replay, /GolfScale\.PlaceBall\(pinnedBall, Vector3\.zero, PebbleCourse\.Yard\)/);
  assert.match(replay, /shell\.position = ReplayPoint\(path, path\.Length - 3\)/);
  assert.doesNotMatch(replay, /\.localScale\s*=|ground\.At\(|\.Simulate\(/);
});

test("Arc Lab's course camera uses the Dimple mesh and never advances or saves a round", () => {
  const source = file => read("../Unity/Assets/" + file + ".cs").toString();
  const replay = source("ArcReplay");
  assert.match(replay, /\[Preserve\]\s+public void ShowCourse\(string json\)/);
  assert.match(replay, /round\.number = view\.hole - 1;\s+BuildHole\(\)/);
  assert.match(replay, /CameraGround\(view\.east, view\.south\) \+ Vector3\.up \* view\.height/);
  assert.match(replay, /Quaternion\.Euler\(-view\.pitch, view\.yaw, 0\)/);
  assert.match(replay, /eye\.orthographicSize = height \* Mathf\.Tan\(view\.fov \* Mathf\.Deg2Rad \* \.5f\)/);
  assert.match(replay, /ReturnToRange\(\);\s+eye\.enabled = true/);
  assert.doesNotMatch(replay, /PlayerPrefs|\b(?:Switch|StartHole|Ready|Save)\(/);
  const terrain = source("Tour/LinksTerrain");
  assert.match(terrain, /new Vector3\(east, Mathf\.Max\(floor, water\), -south\)/);
  assert.match(terrain, /cuts\.LoadRawTextureData\(field\)/);
});

test("the Web player sends the projected flag top and signed tee-relative measurements", () => {
  const replay = read("../Unity/Assets/ArcReplay.cs").toString();
  assert.match(replay, /if \(view\.framePin && !eye\.orthographic\)/);
  assert.match(replay, /if \(forward > 0\)\s+view\.pitch = Mathf\.Clamp/);
  assert.match(replay, /metres = PebbleCourse\.Yard;[\s\S]*targetFoot = surface\.At\(point\.x, point\.z\);\s+teeFoot = surface\.At\(0, 0\)/);
  assert.match(replay, /targetFoot = flag\.position;\s+teeFoot = fairways\.At\(Hole\.Tee\)/);
  assert.match(replay, /var delta = \(targetFoot - teeFoot\) \* metres/);
  assert.match(replay, /targetFoot \+ Vector3\.up \* \(GolfScale\.PoleHeight \/ metres\)/);
  assert.match(replay, /WorldToViewportPoint\(top\)/);
  assert.match(replay, /ArcPinView\(screen\.x, 1 - screen\.y, screen\.z \* metres,\s+new Vector2\(delta\.x, delta\.z\)\.magnitude, delta\.y, view\.pitch\)/);

  // Execute the actual Unity browser bridge. Preserve signed depth and
  // off-screen coordinates so the host can hide a flag behind the eye.
  const library = {}, events = [];
  const Module = { canvas: { dispatchEvent: event => events.push(event) } };
  const bridge = read("../Unity/Assets/Plugins/WebGL/ArcPinView.jslib").toString();
  runInNewContext(bridge, {
    LibraryManager: { library }, mergeInto: Object.assign, Module,
    CustomEvent: class {
      constructor(type, { detail }) {
        this.type = type;
        this.detail = { ...detail };
      }
    },
  });
  for (const [x, y, depth, horizontal, rise, pitch] of [
    [.25, .75, 38, 150 * scale.yard, -6, -15],
    [1.2, -.15, -3, 513, 9, 22],
  ]) {
    library.ArcPinView(x, y, depth, horizontal, rise, pitch);
    assert.equal(events.length, 1);
    const event = events.shift();
    assert.equal(event.type, "arc-pin-view");
    assert.deepEqual(event.detail, { x, y, depth, horizontal, rise, pitch });
  }
  Module.canvas = null;
  library.ArcPinView(.5, .5, 10, 150, 1, 0);
  assert.equal(events.length, 0);
});

test("the Web explorer draws distant trees on the same mesh and keeps native levels of detail", () => {
  const world = read("../Unity/Assets/PebbleWorld.cs").toString().replace(/\/\/[^\n]*/g, "");
  const grove = read("../Unity/Assets/CoveGrove.cs").toString();
  assert.equal(player.trees.length, 1744);
  assert.match(world, /#if UNITY_WEBGL && !UNITY_EDITOR\s+var trees = coast\.trees;\s+#else/);
  assert.match(world, /#if UNITY_WEBGL && !UNITY_EDITOR\s+i \+= gap < 65 \? 1 : gap < 180 \? 3 : gap < 360 \? 7 : 14;\s+#else\s+i \+= gap < 65 \? 1 : gap < 180 \? 4 : 20/);
  assert.match(grove, /course \? map\.CameraGround\(tree\.x, -tree\.z\) : map\.At/);
  assert.match(grove, /#if UNITY_WEBGL && !UNITY_EDITOR\s+if \(course && DistanceToPlay\(tree, true\) > 160f \* 160f\)/);
  assert.match(grove, /DistantTree\(wood, leaves, foot, h, w, phase\);\s+continue;/);
  assert.match(grove, /if \(foot\.y <= map\.water\)\s+continue;/);
});

test("explorer shading follows the camera and stops before the level replay", () => {
  const shader = file => read("../Unity/Assets/" + file + ".shader").toString();
  const replay = read("../Unity/Assets/ArcReplay.cs").toString();
  const land = shader("Tour/Links");
  assert.match(replay, /ReturnToRange\(\)\s*\{[^}]*SetGlobalFloat\("_ArcHeight", 0\);\s+Shader\.SetGlobalFloat\("_ArcPractice", 0\)/);
  assert.match(land, /bool explorer=_ArcHeight>0/);
  assert.match(land, /footprint=length\(fwidth\(p\)\)/);
  assert.match(land, /mowOrigin=explorer \? p : delta/);
  assert.match(shader("CoastalKit/Grove"), /if\(_ArcHeight>0\)[\s\S]*mist=unity_OrthoParams\.w>\.5 \? 0/);
});

test("the range pond carries a mesh tag through the bank and never selects the ocean horizon", () => {
  const terrain = read("../Unity/Assets/Tour/LinksTerrain.cs").toString();
  const water = read("../Unity/Assets/CoastalKit/Finish.shader").toString();
  const range = contours("Range", 200, 360, 2);
  const [, threshold] = terrain.match(/bool pond = layout == LinksStyle.Layout.Range && cut.w < ([.\d]+)f/);
  assert.match(terrain, /depths\[i\] = new Vector2\(edge, pond \? 1 : 0\)/);
  assert.match(water, /if\(_Coast>1\.5 && i.uv.y>\.5\)[\s\S]*?return float4\(lerp\(water,sky,reflection\),1\);[\s\S]*?float foam=/);
  assert.doesNotMatch(water, /abs\(i.world.y\+9\)/);
  const tagged = (x,y) => range(x,y,3) < Number(threshold);
  assert.ok(tagged(139,280));
  assert.ok(!tagged(100,340));
  for (let x=.25; x<200; x+=.5) assert.ok(!tagged(x,.25) && !tagged(x,359.75));
  for (let y=.25; y<360; y+=.5) assert.ok(!tagged(.25,y) && !tagged(199.75,y));
});

test("flight softens the fairway and the camera recovers the full cut at landing", () => {
  const shader = read("../Unity/Assets/Tour/Links.shader").toString();
  const frames = JSON.parse(read("../examples/range/turf/capture/frames.json"));
  const [,low,high] = shader.match(/flight=shotView \? smoothstep\(([\d.]+),([\d.]+),_WorldSpaceCameraPos.y-i.world.y\)/).map(Number);
  const [,reduction] = shader.match(/1-([\d.]+)\*flight\)\*mowing/).map(Number);
  assert.equal(reduction, .25);
  assert.ok(low < high && low > 0);
  // At rest and contact the ball is on the ground. At the apex, even the
  // highest point on this downhill stretch is below the tee.
  for (const f of [0,180,210,240]) assert.ok(frames[f].eye[1] - frames[f].ball[1] + .03 < low);
  assert.ok(frames[94].eye[1] > high);
  assert.match(shader, /shotView=!overhead && !explorer/);
  assert.match(shader, /if\(dist<13 && !overhead\)\s*\{[^}]*SAMPLE_TEXTURE2D_GRAD\(_Grass,[^}]*smoothstep\(3,13,dist\)/);
  assert.match(shader, /fill=putting\*contact\*\(1-bed\)\*\(1-lip\)/);
});

test("native planting protects tees on both practice fields and all mapped holes and keeps the seeded draw order", () => {
  const turf = read("../Unity/Assets/GolfTurf.cs").toString();
  const planting = read("../Unity/Assets/Tour/LinksPlanting.cs").toString();
  const [,radius] = turf.match(/\.magnitude - ([.\d]+)f;/).map(Number);
  const [,margin] = turf.match(/InverseLerp\(([\d.]+)f, 1.5f, clearance\)/).map(Number);
  const [,scaleX,scaleZ] = turf.match(/new Vector2\(([\d.]+)f \* x, ([\d.]+)f \* z\).magnitude/).map(Number);
  // No tall roots may reach the marker line even with the full blade spread.
  const minX = Math.sqrt((radius+margin)**2 - (.5*scaleZ)**2) / scaleX;
  assert.ok(minX - .086 > 1.6 + scale.markerDiameter / (2*scale.yard));
  assert.ok(minX < 5.9, "outer rough must remain reachable");
  assert.match(turf, /if \(edge\)\s+growth = TeeRough\(x \/ yard, z \/ yard, surface \/ yard, patch, map.Course\)/);
  const tuft = planting.slice(planting.indexOf("internal void Tuft("));
  const blade = tuft.slice(0,tuft.indexOf("herbs.Tri("));
  assert.equal(blade.match(/\bR\(/g).length, 5);
  assert.match(blade, /if \(!emit\)\s*continue;/);
  assert.doesNotMatch(blade.slice(blade.indexOf("if (!emit)")), /\bR\(/);
});

test("near turf is world anchored, filtered and independent of the overhead map", () => {
  const shader = read("../Unity/Assets/Tour/Links.shader").toString();
  const ryegrass = read("../Unity/Assets/CoastalKit/Generated/Textures/Ryegrass.png.meta").toString();
  assert.match(ryegrass, /enableMipMap: 1/);
  assert.match(ryegrass, /aniso: 8/);
  assert.match(shader, /SAMPLE_TEXTURE2D\(_FairwayCut,sampler_FairwayCut,cutUV\)/);
  const uv = shader.match(/float2 napUV=([^;]+);/)[1];
  assert.match(uv, /p\.x/);
  assert.match(uv, /p\.y/);
  assert.doesNotMatch(uv, /_GolfBall|_WorldSpaceCameraPos|_Time|toBall|focus|medium|footprint/);
  assert.match(uv, /float2\(rawTufts,rawMottling\)/);
  assert.match(shader, /if\(shotView && _GolfBall\.w>0\)/);
  assert.match(shader, /ddx\(napUV\)[^;]*ddy\(napUV\);\s*UNITY_BRANCH if\(!overhead && visible>0\)\s*\{\s*float nap=SAMPLE_TEXTURE2D_GRAD/);

  // Read back the actual camera fade. It must cover both the embedded camera
  // and the wider 235-yard replay, but stop before the distant horizon.
  const [,near,far] = shader.match(/focus=1-smoothstep\(([0-9.]+),([0-9.]+),dist\*yardsPerUnit\)/).map(Number);
  assert.ok(near >= 8.6 && far > near && far <= 50);
  const t = Math.max(0, Math.min(1, (22.34 - near) / (far - near)));
  assert.ok(1 - t * t * (3 - 2 * t) > 0.7);
});

test("practice exploration keeps physical relief separate from the flat replay", () => {
  const source = file => read("../Unity/Assets/" + file + ".cs").toString();
  const replay = source("ArcReplay");
  assert.match(source("GolfTurf"), /practiceGround\.ReplayPlane = true/);
  assert.match(source("CoveRange"), /if \(map\.ReplayPlane\)/);
  assert.match(replay, /explorerGround = new LinksTerrain\(LinksStyle\.Layout\.Range, null, model\)/);
  assert.match(replay, /pinGround = new LinksTerrain\(LinksStyle\.Layout\.Pins\)/);
  assert.match(replay, /view\.map == "range" \|\| view\.map == "pins"/);
  assert.match(replay, /!string\.IsNullOrEmpty\(view\.map\) && view\.map != "pebble"/);
  assert.match(replay, /index >= \(pins \? model\.pins\.Length : model\.spots\.Length\)/);
  assert.match(replay, /view\.east \/ PebbleCourse\.Yard - 100/);
  assert.match(replay, /view\.south \/ PebbleCourse\.Yard - 340/);
  assert.match(replay, /height \/= PebbleCourse\.Yard/);
  assert.match(replay, /\(pins \? pinGround : explorerGround\)\.CameraGround\(east, south\)/);
  assert.match(source("Editor/CoveBuild"), /ArcPracticeChart\.Write\("Builds\/range\/Build"\)/);
  const water = read("../Unity/Assets/CoastalKit/Finish.shader").toString();
  assert.ok(water.includes("grid=float2(100+p.x,340-p.y)"));
  assert.ok(water.includes("float2(200,360)-grid"));
  assert.match(source("ArcPracticeChart"), /pixels\[\(height - row - 1\) \* width \+ col\]/);
});

test("the practice charts project all 15 targets onto their real greens at half a yard per pixel", () => {
  const { pins, spots } = JSON.parse(resource("Cove.json"));
  assert.deepEqual(spots.map(p => Math.round(Math.hypot(p.x, p.z))), [52, 102, 151, 226, 307]);
  assert.deepEqual(pins.map(p => p.yd), [50, 75, 100, 125, 150, 175, 200, 225, 250, 300]);
  const path = "../Unity/Builds/range/Build/";
  const built = existsSync(new URL(path + "range.wasm", import.meta.url));
  const nav = built ? JSON.parse(read(path + "practice-v1")) : null;
  if (built) assert.deepEqual(Object.keys(nav).sort(), ["pins", "range"]);
  for (const [name, targets, field] of [["range", spots, "Range"], ["pins", pins, "Pins"]]) {
    const cut = contours(field, 200, 360, 2);
    const map = nav?.[name];
    if (built) {
      assert.deepEqual(Object.keys(map).sort(), ["height", "holes", "width"]);
      assert.ok(Math.abs(map.width - 200 * scale.yard) < .0001);
      assert.ok(Math.abs(map.height - 360 * scale.yard) < .0001);
      assert.equal(map.holes.length, targets.length);
      const png = read(path + name + ".png");
      assert.equal(png.toString("ascii", 1, 4), "PNG");
      assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [400, 720]);
    }
    for (const [i, p] of targets.entries()) {
      const yards = p.yd ?? Math.round(Math.hypot(p.x, p.z));
      const tee = [100 * scale.yard, 340 * scale.yard];
      const pin = [(100 + p.x) * scale.yard, (340 - p.z) * scale.yard];
      assert.equal(Math.round(dist(tee, pin) / scale.yard), yards);
      const hole = map?.holes[i];
      if (built) {
        assert.deepEqual(Object.keys(hole).sort(), ["route", "yards"]);
        assert.equal(hole.yards, yards);
        assert.equal(hole.route.length, 2);
        assert.ok(dist(pair(hole.route[0]), tee) < .0001);
        assert.ok(dist(pair(hole.route[1]), pin) < .0001);
      }
      const [east, south] = built ? pair(hole.route[1]) : pin;
      assert.ok(cut(east / scale.yard, south / scale.yard, 0) < -3);
    }
  }
});

test("Arc Lab chart and all 18 routes share one north-up metric grid", () => {
  const build = read("../Unity/Assets/Editor/CoveBuild.cs").toString();
  const chart = read("../Unity/Assets/Editor/ArcChart.cs").toString();
  assert.match(build, /Navigation>\(File\.ReadAllText\("Assets\/Resources\/Pebble\.json"\)\)/);
  assert.match(chart, /w = course\.width \/ 2, h = course\.height \/ 2/);
  assert.match(chart, /new Vector2\(col \* 2 \+ 1, row \* 2 \+ 1\)/);
  assert.match(chart, /pixels\[\(h - 1 - row\) \* w \+ col\]/);
  // The sea mesh continues beyond the measured ground to draw the horizon.
  // The Web shader must stop breaking waves at the current map limits.
  const water = read("../Unity/Assets/CoastalKit/Finish.shader").toString();
  assert.ok(water.includes(`float2(${player.width},${player.height})-grid`));
  // CI has the source data. With a local Web build, also verify the actual exports.
  const path = "../Unity/Builds/range/Build/";
  if (!existsSync(new URL(path + "range.wasm", import.meta.url))) return;
  const nav = JSON.parse(read(path + "pebble-v1"));
  const png = read(path + "pebble.png");
  assert.deepEqual(Object.keys(nav).sort(), ["height", "holes", "width"]);
  assert.deepEqual([nav.width, nav.height], [course.w, course.h]);
  assert.equal(png.toString("ascii", 1, 4), "PNG");
  assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [course.w / 2, course.h / 2]);
  assert.equal(nav.holes.length, 18);
  for (const [i, hole] of nav.holes.entries()) {
    assert.deepEqual(Object.keys(hole).sort(), ["par", "route", "yards"]);
    assert.deepEqual([hole.par, hole.yards], [pars[i], blue[i]]);
    assert.equal(hole.route.length, layout.paths[i].length);
    for (const [j, point] of hole.route.entries())
      assert.ok(dist(pair(point), layout.paths[i][j]) < .001, "Route coordinate drift at hole " + (i + 1));
  }
});

test("Arc Lab's static finish has a human-scale ground contact and valid geometry, Web builds only", () => {
  const bake = read("../Unity/Assets/Editor/FinishBuild.cs").toString();
  assert.match(bake, /report.summary.platform != BuildTarget.WebGL/);
  assert.match(bake, /Vector3.one \/ PebbleCourse.Yard/);
  const data = read("../Unity/Assets/Editor/Finish.bytes");
  assert.equal(data.toString("ascii", 0, 4), "ARC1");
  let offset = 4, low = Infinity, high = -Infinity, total = 0;
  while (offset < data.length) {
    const vertices = data.readUInt16LE(offset + 4);
    const indices = data.readUInt32LE(offset + 6);
    assert.ok(vertices > 2 && indices > 2 && indices % 3 === 0);
    offset += 10;
    for (let i = 0; i < vertices; i++, offset += 9) {
      const y = data.readInt16LE(offset + 2) / 10000;
      low = Math.min(low, y);
      high = Math.max(high, y);
    }
    for (let i = 0; i < indices; i++, offset += 2) assert.ok(data.readUInt16LE(offset) < vertices);
    total += indices / 3;
  }
  assert.equal(offset, data.length);
  assert.ok(total > 10000);
  assert.equal(low, 0);
  assert.ok(Math.abs(high - 2.0905) < 0.001);
});

test("The Woods player keeps the two hands, the full shoe pair and deformable shirt in metres", () => {
  const data = read("../Unity/Assets/Editor/Player.bytes");
  assert.equal(data.toString("ascii", 0, 4), "ARC2");
  let i = 4;
  const parts = new Set();
  while (i < data.length) {
    const length = data[i++];
    const name = data.toString("ascii", i, i + length);
    assert.ok(length && !parts.has(name));
    parts.add(name);
    i += length;
    const end = i + 4 + data.readUInt32LE(i);
    i += 4;
    let batches = 0;
    while (i < end) {
      const count = data.readUInt16LE(i + 4);
      const size = data.readUInt32LE(i + 6);
      i += 10;
      assert.ok(count > 2 && size > 2 && size % 3 === 0);
      if (name === "Shirt") assert.equal(count, 19 * 56);
      for (let k = 0; k < count; k++, i += 9) {
        for (let axis = 0; axis < 3; axis++) assert.ok(Math.abs(data.readInt16LE(i + axis * 2)) < 12000);
      }
      for (let j = 0; j < size; j++, i += 2) assert.ok(data.readUInt16LE(i) < count);
      batches++;
    }
    assert.equal(i, end);
    assert.ok(batches > 0);
    if (name === "Shirt") assert.equal(batches, 1);
  }
  assert.equal(i, data.length);
  const limbs = ["Arm", "Forearm", "Hand", "Shoe", "Thigh", "Shin"];
  assert.deepEqual(parts, new Set(["Belt", "Shirt", "Head",
    ...limbs.flatMap(name => ["Lead" + name, "Trail" + name])]));
  const replay = read("../Unity/Assets/ArcReplay.cs").toString();
  assert.match(replay, /ArcGolfer.Apply\(frame.pose, frame.chip\)/);
});
