// A reproducible, separate range of shared-engine events for scene development.
// Output contains reference values. Only the pose plan belongs on a render host.
import { once } from "node:events";
import { event } from "../course/engine/generate.js";

for (const [split, count] of [["train", 144], ["dev", 36], ["test", 36]]) {
  let accepted = 0;
  for (let index = 713856; accepted < count; index++) {
    const shot = event(split, index);
    if (shot.path.at(-1)[0] < 2.01) continue;
    if (!process.stdout.write(JSON.stringify(shot) + "\n")) {
      await once(process.stdout, "drain");
    }
    accepted++;
  }
}
