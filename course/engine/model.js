import { mechanics, controls } from "./mechanics.js";
import { flight, weatherControls, normalize, surfaces } from "./flight.js";
import { profiles } from "../range/impact.js";
import { trainingBag, trainingVersion } from "./trainingBag.js";

const alias = {
  PW: "Pitching wedge",
  GW: "Gap wedge",
  SW: "Sand wedge",
  LW: "Lob wedge",
};
export const bag = Object.fromEntries(
  Object.entries(profiles).map(([name, [, clubSpeed, dynamicLoft, attack]]) => {
    const club =
      alias[name] ?? name.replace(" iron", " Iron").replace(" wood", " Wood");
    return [
      club,
      {
        club,
        clubSpeed,
        dynamicLoft,
        attack,
        path: 0,
        face: 0,
        side: 0,
        height: 0,
      },
    ];
  }),
);
export const shapes = [
  "Stock",
  "Draw",
  "Fade",
  "Hook",
  "Slice",
  "Low punch",
  "High",
  "Toe",
  "Heel",
  "Heavy",
  "Partial",
  "Chip",
];
export function preset(club = "7 Iron", shape = "Stock") {
  if (!Object.hasOwn(bag, club) || !shapes.includes(shape))
    throw Error("Unknown preset");
  const d = { ...bag[club] };
  const variations = {
    Draw: { path: 4, face: 1 },
    Fade: { path: -4, face: -1 },
    Hook: { path: 7, face: -1.5 },
    Slice: { path: -7, face: 1.5 },
    "Low punch": { dynamicLoft: Math.max(9, d.dynamicLoft - 10), attack: -5 },
    High: { dynamicLoft: d.dynamicLoft + 8 },
    Toe: { side: 14, height: 4 },
    Heel: { side: -14, height: -4 },
    Partial: { clubSpeed: d.clubSpeed * 0.6 },
    Chip: {
      ...bag["Sand wedge"],
      chip: true,
      clubSpeed: 34,
      dynamicLoft: 33,
      attack: -4,
    },
  };
  return {
    delivery: { ...d, ...variations[shape] },
    settings: {
      ...normalize(controls),
      ...normalize(weatherControls),
      surface: "Fairway",
      ...(shape === "Heavy" ? { depth: 7, grass: 6 } : {}),
    },
  };
}
export function solve({ delivery, settings = {}, trainingProfile, teeMM }) {
  const training = trainingProfile !== undefined;
  if (training && trainingProfile !== trainingVersion)
    throw Error("Unknown scene training profile");
  if (training && (!Number.isInteger(teeMM) || teeMM < 0 || teeMM > 102 ||
      (settings.grade ?? 0) !== 0 || (settings.crossGrade ?? 0) !== 0))
    throw RangeError("Training requires level ground and 0–102 mm clearance");
  const impact = mechanics(
    delivery, normalize(controls, settings), training ? trainingBag : undefined,
  );
  // The terrain API measures elevation from launch. EngineSwing adds the
  // tee-aware origin once, so export displacement, including a negative
  // landing ordinate. Never shift the whole flight upward after integration.
  const gap = training ? teeMM / 1000 : 0;
  const terrain = gap ? {
    height: () => -gap, surface: () => settings.surface ?? "Fairway",
  } : undefined;
  const result = flight(impact.launch, settings, terrain);
  if (gap) {
    for (const row of result.path) row[3] -= gap;
    result.peak -= gap;
  }
  return { ...impact, ...result };
}
export function packFlight(
  launch,
  options,
  f = flight(launch, options),
  delivery,
) {
  const {
    wind,
    bearing,
    drag,
    lift,
    decay,
    temperature,
    humidity,
    shear,
    pressure,
    altitude,
  } = normalize(weatherControls, options);
  const atmosphere = {
    temperatureC: temperature,
    humidityPct: humidity,
    shearExponent: shear,
    ...(pressure ? { pressureHpa: pressure } : { altitudeM: altitude }),
  };
  const { speed, loft, direction, spin, axis } = launch;
  return {
    profile: "Dimple engine v1",
    input: {
      speed,
      loft,
      direction,
      spin,
      axis,
      wind,
      bearing,
      drag,
      lift,
      decay,
      gravity: 9.80665,
      surface: options.surface ?? surfaces[0],
      engine: "Dimple",
    },
    atmosphere,
    ...(delivery ? { delivery } : {}),
    first: f.first,
    apex: f.apex,
    path: f.path,
  };
}
export function experiment(config, r = solve(config), reference) {
  const { delivery, settings } = config;
  const control = packFlight(r.launch, settings, r, r.delivery);
  const test = {
    schema: "arc-lab/test-v1",
    name: delivery.club + " · Engine · " + r.carry.toFixed(1) + " yd",
    source: "Dimple engine v1",
    notes:
      "Experimental terrain. Heights show clearance above grade. No score.",
    experiment: { version: 1, delivery, settings },
    current: control,
  };
  if (reference) {
    const hybrid = { ...r.launch, spin: reference.spin, axis: reference.axis };
    test.pinned = control;
    test.current = packFlight(hybrid, settings);
    test.trackman = packFlight(reference, settings);
    test.reference = { ...reference, method: "delivery" };
  }
  return test;
}
