import test from "node:test";
import assert from "node:assert/strict";
import { sessionBridge, strokeRecord } from "./session.js";
import { carrySideYards, pinScore, rangeStroke } from "./rangeSession.js";
import { bag, simulate } from "./physics.js";
const pin={ yd:150, x:0, z:150, radius:13 };
const preset={ club: bag[0][0],speed:bag[0][1],power:100 };

test("range stores launch, dispersion and flight in consistent units", () => {
  const {shot, mark, state} = rangeStroke("one",pin,0,preset,null,4);
  assert.equal(shot.stroke,5);
  assert.equal(shot.source,"preset");
  assert.equal(shot.target,150);
  assert.equal(state.scores.length,0);
  assert.ok(Math.abs(mark.z*0.9144-shot.carry)<1e-6);
  assert.equal(shot.onGreen,mark.hit);
  assert.equal(shot.trace.at(-1)[0],shot.time);
  assert.ok(shot.trace.some(([t])=>t===shot.hang));
  assert.ok(shot.total>shot.carry);
  assert.equal(shot.launch.spin,bag[0][3]);
});
test("captured launch uses the original shot ID and direction",()=>{
  const captured={id:"swing",club:"7 iron",speed:110,loft:18,direction:6,spin:3800,axis:0};
  const {shot,mark}=rangeStroke("ignored",pin,0,preset,captured,0);
  assert.equal(shot.source,"capture");
  assert.equal(shot.id,captured.id);
  assert.equal(shot.club,captured.club);
  assert.equal(shot.launch.speed,captured.speed);
  assert.ok(mark.x>0);
  assert.equal(shot.power,undefined);
});
test("course includes wind, penalty and hole context without importing CSV metadata",()=>{
  const value=strokeRecord("id","csv","Launch data",{number:4,strokes:2,pos:[5,3],aim:1,wind:15,bearing:2},
    {speed:98,loft:16,direction:0,spin:3000,axis:5,player:"private"},{penalty:true,lie:"water"},
    {putts:null,picked:false,remaining:100});
  assert.equal(value.wind,15);assert.equal(value.hole,4);assert.equal(value.stroke,3);
  assert.equal(value.penalty,true);assert.ok(!JSON.stringify(value).includes("private"));
});
test("bridge locks in-flight requests, returns camera response and releases on error",async()=>{
  const seen=[];
  const bridge=sessionBridge({postMessage:async body=>{
    seen.push(JSON.parse(body));
    if (seen.length===2) throw Error("No space");
    return {id:"id"};
  }});
  const first=bridge.send("record",{number:9});
  await assert.rejects(bridge.send("record",{}));
  assert.deepEqual(await first,{id:"id"});
  assert.equal(seen[0].state.number,9);
  await assert.rejects(bridge.send("shot",{},{}),/No space/);
  assert.equal(bridge.saving,false);
  assert.equal(sessionBridge(null).active,false);
});
test("only the saved stroke is sampled to fit the native trace limit", async () => {
  const state = {number: 1, strokes: 0, pos: [0, 0], aim: 0, wind: 50, bearing: Math.PI};
  const launch = {
    speed: 230, loft: 11.5, direction: 0, spin: 16000, axis: 0, wind: state.wind,
    bearing: state.bearing, aero: [0.12, 0, 0, 3, 0.25],
  };
  const flat = {height: () => 0, surface: () => "fairway"};
  const flight = simulate(flat, state.pos, state.aim, launch);
  const shot = strokeRecord("long", "capture", "Driver", state, launch, flight,
    {putts: null, picked: false, remaining: 10});
  assert.ok(shot.trace.length > 3000);
  const landing = shot.trace.find(([t]) => t === shot.hang);
  const before = JSON.stringify(shot);
  const bridge = sessionBridge({postMessage: body => JSON.parse(body)});
  const saved = (await bridge.send("shot", state, shot)).shot;
  // This landing falls between the regular sample indices.
  assert.equal(saved.trace.length, 3000);
  assert.deepEqual(saved.trace[0], shot.trace[0]);
  assert.deepEqual(saved.trace.at(-1), shot.trace.at(-1));
  assert.deepEqual(saved.trace.find(([t]) => t === shot.hang), landing);
  assert.deepEqual(playback(saved, saved.hang).frame, landing);
  assert.ok(saved.trace.every(([t], i) => !i || saved.trace[i - 1][0] < t));
  assert.deepEqual({...saved, trace: shot.trace}, shot);
  assert.equal(JSON.stringify(shot), before);
  assert.equal(shot.trace, flight.trace);

  // A shot at the exact limit keeps every sample.
  const exact = {...shot, trace: [...shot.trace.slice(0, 2998), landing, shot.trace.at(-1)]};
  assert.equal(exact.trace.length, 3000);
  assert.deepEqual((await bridge.send("shot", state, exact)).shot, exact);
});

test("range HUD and speech use the same aim at first landing", () => {
  const capture = {id:"swing",club:"7 iron",speed:110,loft:18,direction:0,spin:3800,axis:0};
  for (const aim of [-8, 8]) {
    const {shot,mark} = rangeStroke("ignored",null,aim,preset,capture,0);
    assert.ok(Math.abs(mark.x)>1);
    assert.ok(Math.abs(carrySideYards(shot)) < 0.05);
    assert.ok(carrySideYards({...shot, first:[shot.first[0],shot.first[1]+2]}) > 2);
  }
});

test("striped range measures side relative to center and keeps carry",()=>{
  const {shot,mark}=rangeStroke("one",null,-2,preset,null,0);
  assert.equal(shot.target,0);
  assert.equal(mark.hit,null);
  assert.ok(mark.x < 0);
  assert.equal(mark.carry, shot.carry/0.9144);
  assert.equal(shot.remaining, Math.abs(mark.x)*0.9144);
});

test("pin best uses only hits on the selected green and keeps the first tie", () => {
  const hit = {target: 150, hit: true, miss: 4};
  const marks = [hit, {...hit}, {target: 150, hit: false, miss: 1},
    {target: 100, hit: true, miss: 0}, {target: 75, hit: false, miss: 12}];
  assert.equal(pinScore(marks, 150).count, 3);
  assert.equal(pinScore(marks, 150).best, hit);
  assert.equal(pinScore(marks, 100).best.miss, 0);
  assert.equal(pinScore(marks, 75).best, null);
  assert.deepEqual(pinScore(marks, 300), {count: 0, best: null});
});

test("pin scoring uses first contact even if roll crosses the green edge", () => {
  const iron = {club: "6 iron", speed: 115, power: 100};
  const play = z => rangeStroke("pin", {yd: z, x: 0, z, radius: 13}, 0, iron, null, 0).shot;
  // The shared flight carries 173.7 yd. Select circles that separate first contact from rest.
  const hold = play(185);
  assert.equal(hold.onGreen, true);
  assert.equal(hold.land, "green");
  assert.equal(hold.lie, "green");
  const through = play(163);
  assert.equal(through.onGreen, true);
  assert.equal(through.land, "green");
  assert.equal(through.lie, "fairway");
  const short = play(189);
  assert.equal(short.onGreen, false);
  assert.equal(short.land, "fairway");
  assert.equal(short.lie, "green");
  const practice = rangeStroke("range", null, 0, iron, null, 0).shot;
  assert.equal(practice.land, "fairway");
  assert.equal(practice.onGreen, null);
  assert.equal(hold.carry, practice.carry);
});

import { courseCamera, gameNotice, playback, rangeCamera, swingInput } from "./playback.js";

test("every live camera pauses scoring during aim edits", async (t) => {
  const calls = [];
  globalThis.window = {
    webkit: {messageHandlers: {swingWatch: {postMessage: (command) => calls.push(command)}}}
  };
  t.after(() => { delete globalThis.window; });
  await gameNotice("landed"); // preview
  assert.deepEqual(calls, []);
  window.swingScopeAuto = true;
  await gameNotice("inspect");
  await gameNotice("return");
  await gameNotice("landed");
  assert.deepEqual(calls, ["inspect", "return", "landed"]);
  window.swingScopePortrait = true;
  await gameNotice("inspect");
  await gameNotice("return");
  await gameNotice("landed");
  assert.deepEqual(calls, ["inspect", "return", "landed", "inspect", "return", "landed"]);
});

test("the ball and tracer use first contact and actual trajectory times", () => {
  const capture = {id:"real",club:"Iron",speed:102,loft:22,direction:6,spin:5800,axis:8};
  for (const target of [pin,null]) {
    const {shot} = rangeStroke("ignored",target,0,preset,capture,0);
    assert.equal(shot.source, "capture");
    assert.equal(shot.launch.speed, 102);
    const {frame} = playback(shot,shot.hang);
    assert.deepEqual(frame.slice(1,3),shot.first);
    assert.equal(Math.hypot(frame[1],frame[2]),shot.carry);
    for(const p of shot.trace) {
      const sample = playback(shot,p[0]);
      assert.deepEqual(sample.frame,p);
    }
    assert.deepEqual(playback(shot,shot.time+10).frame.slice(1,3),shot.end);
    const [a,b] = shot.trace;
    assert.equal(playback(shot,b[0]/2).frame[1],(a[1]+b[1])/2);
  }
});

test("one camera request per ready ball and no fallback after a no-read", async () => {
  let calls = 0, resolve;
  const shots = [];
  const arm = swingInput(true, { postMessage: () => {
    calls++;
    return new Promise(r=> {resolve=r});
  }}, () => true, shot => shots.push(shot), assert.fail);
  const first = arm();
  await arm();
  assert.equal(calls,1);
  resolve(null);
  await first;
  assert.deepEqual(shots,[]);
  const next = arm();
  resolve({id:"real"});
  await next;
  assert.deepEqual(shots,[{id:"real"}]);
});

test("capture waits for an in-progress checkpoint", async () => {
  let ready = true;
  const shots = [];
  const arm = swingInput(true, {postMessage: async () => {
    ready = false;
    setTimeout(() => { ready = true; }, 10);
    return {id:"after-save"};
  }}, () => ready, shot => shots.push(shot.id), assert.fail);
  await arm();
  assert.deepEqual(shots, ["after-save"]);
});

import { replayClock } from "./replay.js";

test("saved playback follows archived samples through landing, pause, rewind and restart", () => {
  const original = rangeStroke("first", pin, -3, preset, null, 0).shot;
  const json = JSON.stringify(original);
  const saved = JSON.parse(json);
  const clock = replayClock(saved.time);
  clock.play(1000);
  clock.pause(1100);
  assert.equal(clock.time(2000), 0.1);
  clock.seek(saved.hang);
  assert.deepEqual(playback(saved, clock.time(3000)).frame.slice(1, 3), saved.first);
  const landing = rangeCamera(clock.time(3000), saved);
  clock.play(3000);
  assert.deepEqual(rangeCamera(clock.time(3100), saved), landing);
  clock.seek(0.2);
  assert.ok(rangeCamera(clock.time(3200), saved).advance < landing.advance);
  clock.seek(100);
  assert.deepEqual(playback(saved, clock.time(3300)).frame.slice(1, 3), saved.end);
  clock.play(3400);
  assert.equal(clock.time(3400), 0);
  assert.equal(JSON.stringify(saved), json);
});

test("course camera pans before the airborne chase and follows short chips too", () => {
  assert.deepEqual(courseCamera(0, 5), {focus: 0, chase: 0});
  const pan = courseCamera(0.5, 5);
  assert.ok(pan.focus > 0 && pan.focus < 1);
  assert.equal(pan.chase, 0);
  for (const hang of [0.7, 2.1, 6.5]) {
    const mid = courseCamera(hang / 2, hang);
    assert.equal(mid.focus, 1);
    assert.ok(mid.chase > 0);
    assert.deepEqual(courseCamera(hang, hang), {focus: 1, chase: 1});
    assert.deepEqual(courseCamera(hang + 1, hang), {focus: 1, chase: 1});
  }
});

test("range camera rises and travels during flight with stable landing offsets", () => {
  for (const shot of [{carry: 8, peak: 1, hang: 0.8}, {carry: 280, peak: 36, hang: 7}]) {
    const at = fraction => rangeCamera(shot.hang * fraction, shot);
    assert.equal(at(0).focus, 0);
    assert.equal(at(0).lift, 0);
    assert.equal(at(0.1).advance, 0);
    assert.ok(at(0.1).lift > 0);
    assert.equal(at(0.5).focus, 1);
    assert.ok(at(0.5).advance > 0 && at(0.5).advance < at(1).advance);
    assert.equal(at(0.5).lead, 0.24);
    assert.equal(at(1).lead, 0);
    assert.deepEqual(at(1.5), at(1));
    assert.ok(at(1).lift <= shot.carry / 3 + 1e-6);
  }
});

import { clubKey, plotFlight, plotMarks, practicePoint } from "./shotMap.js";

test("club keys distinguish the whole bag and preserve untagged shots", () => {
  const clubs = ["Driver", "SW", "GW", "LW", "PW"];
  for (const n of [3,4,5,7,9]) clubs.push(n + " wood");
  for (let n=2; n<=9; n++) clubs.push(n + " iron");
  for (let n=2; n<=7; n++) clubs.push(n + " hybrid");
  for (let n=44; n<=64; n+=2) {
    const type = n<=48 ? "PW" : n<=52 ? "GW" : n<=56 ? "SW" : "LW";
    clubs.push(type + " " + n + "°");
  }
  for (const key of ["label", "color"]) {
    const values = new Set(clubs.map(club => clubKey(club)[key]));
    assert.equal(values.size, clubs.length);
    assert.ok(!values.has(clubKey("Recorded swing")[key]));
  }
  assert.equal(clubKey("SW 56°").label, "56°");
  assert.equal(clubKey("7 iron").label, "7i");
});

test("range dots show rest, pin dots show first impact, both use the captured club", () => {
  const swing = {club:"SW 56°", speed:82, loft:27, direction:3, spin:6700, axis:5};
  for (const target of [null, pin]) {
    const {shot, mark} = rangeStroke("club", target, 0, preset, swing, 0);
    assert.equal(mark.club, swing.club);
    assert.notDeepEqual(shot.first, shot.end);
    assert.deepEqual(mark.end, target ? shot.first : shot.end);
    const [x,y] = practicePoint(mark.end);
    assert.ok(x > 100 && y < 340);
  }
});

test("overhead route follows the interpolated head, including seeks and roll", () => {
  const {shot} = rangeStroke("curve", null, 3, preset, null, 0);
  const lines = [], dots = [], arrows = [];
  const g = {
    canvas: {width:200, height:360},
    beginPath(){}, save(){}, restore(){}, stroke(){}, fill(){}, closePath(){},
    lineTo(x,y){ lines.push([x,y]); }, arc(x,y){ dots.push([x,y]); },
    translate(x,y){ arrows.push([x,y]); }, rotate(){}, moveTo(){},
  };
  for (const t of [shot.time, .016, shot.hang, 0]) {
    const sample = playback(shot,t);
    lines.length = dots.length = 0;
    plotFlight(g, shot, sample, practicePoint, 3);
    const tip = practicePoint(sample.frame.slice(1,3));
    assert.deepEqual(lines.at(-1), tip);
    assert.deepEqual(dots.at(-1), tip);
    assert.equal(lines.length, sample.index + 2);
    assert.equal(dots.length, t >= shot.hang ? 3 : 2);
  }
  plotMarks(g, Array.from({length:150}, () => ({end:[400, 10], club:"Driver"})), practicePoint, 3);
  assert.equal(arrows.length, 150);
  assert.ok(arrows.every(([x,y]) => x > 100 && y > 0 && y < 6));
});

test("side view opens in flight and holds through contact without moving the tee", () => {
  for (const carry of [5, 40, 280]) {
    const side = t => rangeCamera(t, {hang: 2, carry, peak: 10}).side;
    assert.equal(side(0),0);
    assert.ok(side(1)>0 && side(1)<side(2));
    assert.ok(side(2)<=24 && side(2)<=carry/4);
    assert.equal(side(2),side(3));
  }
});
test("range applies the capture profile without exporting private coefficients", () => {
  const captured = { id:"swing", speed:125, loft:15, direction:0, spin:3200, axis:8,
    aero:[0.2, 0.25, 0.05, 2, 4] };
  const {shot} = rangeStroke("ignored",null,0,preset,captured,0);
  assert.ok(Math.abs(shot.carry / 0.9144 - 192.309219) < 0.002);
  assert.equal(shot.launch.aero,undefined);
  assert.equal(shot.aero,undefined);
});

import { itinerary, lookTarget, mapTarget } from "./round.js";
import { courseProjection } from "./display.js";
import { readFileSync } from "node:fs";

test("round subsets retain full-course score slots and finish at the selected boundary", () => {
  assert.deepEqual(itinerary(null).holes, Array.from({length: 18}, (_, i) => i + 1));
  assert.equal(itinerary(null).mulligans, true);
  assert.equal(itinerary().par, 72);
  for (const first of [1, 10]) {
    const holes = Array.from({length: 9}, (_, i) => first + i);
    const round = itinerary({holes, mulligans: false});
    assert.equal(round.mulligans, false);
    assert.equal(round.holes[0], first);
    assert.equal(round.par, 36);
    const scores = Array(18).fill(null);
    for (const n of holes) {
      scores[n - 1] = 4;
      assert.equal(round.next(n, scores), n < first + 8 ? n + 1 : null);
    }
    assert.equal(scores.filter(x => x == null).length, 9);
    scores[first - 1] = null;
    assert.equal(round.next(first + 8, scores), first);
  }
  for (const holes of [[], [1, 1], [0], [19], [1.5]]) {
    assert.throws(() => itinerary({holes}), /itinerary/);
  }
});

test("the first dogleg uses real distances, independent of display scale or look direction", () => {
  const [tee, bend, flag] = JSON.parse(readFileSync(new URL("layout.json", import.meta.url))).paths[0];
  const accepted = mapTarget(tee, bend, flag);
  const direct = mapTarget(tee, flag, flag);
  const yd = d => Math.round(d / .9144);
  assert.deepEqual([yd(accepted.distance), yd(accepted.left), yd(direct.distance)], [221, 157, 359]);
  const scout = lookTarget(tee, accepted.heading + .4, accepted.distance, flag);
  assert.notEqual(scout.heading, accepted.heading);
  assert.deepEqual(accepted, mapTarget(tee, bend, flag));
  const projection = courseProjection(tee, flag);
  for (const [left, top, width] of [[60, 80, 70], [5, 12, 250], [-85, -10, 500]]) {
    const k = width / 408;
    const [x, y] = projection.point(bend);
    const dragged = projection.back(((left + x * k) - left) / k, ((top + y * k) - top) / k);
    const target = mapTarget(tee, dragged, flag);
    assert.ok(Math.abs(target.distance - accepted.distance) < 1e-7);
    assert.ok(Math.abs(target.left - accepted.left) < 1e-7);
  }
});

test("atmospheric altitude changes new shots while stored traces and headings stay fixed", () => {
  const launch = {speed:125, loft:15, direction:0, spin:3200, axis:0};
  const flat = { height: () => 0, surface: () => "fairway" };
  const state = {number:10, strokes:0, pos:[12, 13], aim:1, aimDistance:174,
    altitude:0, wind:8, bearing:1};
  const play = altitude => simulate(flat, state.pos, state.aim, {...launch, ...state, altitude});
  const sea = play(0);
  const shot = strokeRecord("recorded", "capture", "Driver", state, launch, sea, {remaining:108});
  const saved = JSON.stringify(shot);
  const mountain = play(2200);
  assert.ok(mountain.carry > sea.carry);
  assert.throws(() => play(4501), /Elevation/);
  assert.equal(shot.altitude, 0);
  assert.equal(shot.aimDistance, 174);
  assert.equal(shot.wind, 8);
  assert.equal(JSON.stringify(shot), saved);
});

test("a shot survives an extended open map and is delivered exactly once", async () => {
  let polls = 0;
  const played = [];
  const original = globalThis.setTimeout;
  globalThis.setTimeout = callback => queueMicrotask(callback);
  try {
    const arm = swingInput(true, {postMessage: async () => ({id:"waiting"})},
      () => ++polls === 1 || polls > 250, shot => played.push(shot.id), assert.fail);
    await Promise.all([arm(), arm()]);
    assert.deepEqual(played, ["waiting"]);
  } finally {
    globalThis.setTimeout = original;
  }
});
