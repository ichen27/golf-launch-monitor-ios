// Opt-in scene simulation only. These are illustrative delivery and head
// priors, not measured equipment or a calibration of a golfer. Keep separate
// from the original Physics Lab bag and the shared-v2 measurement benchmark.
// Static lofts mirror the historical Rust picker profiles in rust/lead/src/venue/omni_stage/equipment.rs.
// Speeds are mph, angles degrees, head masses kg and moments kg m².
export const trainingVersion = "picker-39-v1";

const designs = {
  driver: { depth: 0.040, inertia: [320, 290, 450], groove: 0.18, faceStiffness: 7e6 },
  wood:   { depth: 0.030, inertia: [280, 215, 355], groove: 0.22, faceStiffness: 9e6 },
  hybrid: { depth: 0.019, inertia: [260, 155, 310], groove: 0.36, faceStiffness: 11e6 },
  iron:   { depth: 0.008, inertia: [270, 90, 250],  groove: 0.55, faceStiffness: 16e6 },
  wedge:  { depth: 0.006, inertia: [290, 95, 270],  groove: 0.75, faceStiffness: 16e6 },
};
const entries = [];
function add(club, family, loft, speed, dynamicLoft, attack, mass) {
  const design = designs[family];
  const head = Object.freeze({
    ...design, club, mass,
    inertia: Object.freeze(design.inertia.map((i) => i * 1e-6)),
    wood: ["driver", "wood", "hybrid"].includes(family),
  });
  entries.push([club, Object.freeze({ family, loft, speed, dynamicLoft, attack, head })]);
}

// Exact selection names and order from ClubBag.groups. Keep nominal wedges
// separate from explicit lofts even where the reference geometry coincides.
function wedge(label, loft) {
  add(label, "wedge", loft, 80 - 0.42 * (loft - 44), loft - 10, -5, 0.291);
}
for (const [name, loft] of Object.entries({ PW: 44, GW: 49, SW: 56, LW: 60 }))
  wedge(name, loft);
for (let loft = 44; loft <= 64; loft += 2) {
  const kind = loft <= 48 ? "PW" : loft <= 52 ? "GW" : loft <= 56 ? "SW" : "LW";
  wedge(kind + " " + loft + "°", loft);
}
for (const [i, loft] of [17, 19, 20, 23, 26.5, 30, 34, 39].entries()) {
  const n = i + 2;
  add(n + " iron", "iron", loft, 99 - 2.5 * n, loft - 2 - i * 0.6, -2.3 - i * 0.4, 0.217 + 0.007 * n);
}
for (const [i, loft] of [17.5, 20, 22.5, 25.5, 29, 33, 37, 41].entries()) {
  const n = i + 2;
  add(n + " hybrid", "hybrid", loft, 98 - 2 * n, loft - 1 - i * 0.55, -1.5 - i * 0.35, 0.225 + 0.004 * n);
}
add("Driver", "driver", 10.5, 106, 15, 3, 0.203);
for (let n = 3; n <= 9; n++) {
  const loft = 15 + 1.5 * (n - 3);
  add(n + " wood", "wood", loft, 103 - 1.7 * n, loft + 1, -0.4 * (n - 3), 0.207 + 0.003 * n);
}

export const trainingBag = Object.freeze(Object.fromEntries(entries));
