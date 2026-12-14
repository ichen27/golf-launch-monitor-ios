import { build } from "esbuild";
import { readFileSync as read, writeFileSync as write } from "node:fs";
import { pins, shots } from "./model.js";
import { landscape } from "./terrain.js";
import { stripes } from "./field.js";
import { paint } from "./paint.js";
import { fonts } from "../fonts.js";
const { ground, map, trees } = paint();
const terrain = landscape();
const data = JSON.stringify(
  { pins, trees, shots: shots(), ...terrain },
  (_, x) => (typeof x === "number" ? +x.toFixed(5) : x),
);
const out = "../Unity/Assets/Resources/";
const striped = stripes(true, terrain),
  lanes = stripes(false, terrain);
write(out + "Lanes.png", lanes);
write(out + "Range.png", striped);
write(out + "Cove.json", data);
write(out + "Chart.png", map);
write(out + "Field.png", ground);
const result = await build({
  entryPoints: ["range/play.js"],
  bundle: true,
  minify: true,
  write: false,
  format: "esm",
  target: "es2022",
  legalComments: "inline",
});
const html = read("range/index.html", "utf8")
  .replace("/*CSS*/", () => fonts + read("interface.css", "utf8") + read("range/style.css", "utf8") + read("replay.css", "utf8") + read("range/lab.css", "utf8"))
  .replace("/*GAME*/", () =>
    result.outputFiles[0].text.replaceAll("</script", "<\\/script"),
  )
  .replace("__LANES__", () => lanes.toString("base64"))
  .replace("__RANGE__", () => striped.toString("base64"))
  .replace("__MODEL__", () => data)
  .replace("__FIELD__", () => ground.toString("base64"))
  .replace("__CHART__", () => map.toString("base64"))
  .replace("__LICENSE__", () => read("node_modules/three/LICENSE", "utf8"));
write("../examples/range/range.html", html);
