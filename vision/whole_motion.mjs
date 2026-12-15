// Use the same generic hand, face and club motion as the Arc Lab Unity bridge.
// The caller supplies its local Arc Lab checkout, with its dependencies installed.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
const replay = (name) =>
  import(pathToFileURL(join(process.argv[2], "src/replay", name + ".js")).href);
const { swingFor, swingEvents } = await replay("motion");
const { unityPose } = await replay("unity-pose");
const { delivery, shape, hz } = JSON.parse(readFileSync(0, "utf8"));
const shot = { delivery: { ...delivery, chip: shape === "Chip" } };
const swing = swingFor(shot);
const samples = Array.from({ length: 4 * hz + 1 }, (_, i) =>
  unityPose(swing, (i - 2 * hz) / hz),
);
process.stdout.write(JSON.stringify({ events: swingEvents(shot), samples }));
