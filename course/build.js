import { build } from "esbuild";
import fs from "node:fs";
import { gzipSync } from "node:zlib";
import { fonts } from "./fonts.js";
const read = (file) => fs.readFileSync(file, "utf8");
// The embedded Unity renderer loads its own grove. Share only its anchors,
// converted from Unity X/Z to the course's east/south metres.
const layout = JSON.parse(read("layout.json"));
const { trees } = JSON.parse(read("../Unity/Assets/Resources/Pebble.json"));
layout.unityTrees = trees.map(({ x, z, h }) => [x, -z, h]);
const result = await build({
  entryPoints: ["app.js"],
  bundle: true,
  minify: true,
  write: false,
  target: "es2022",
  legalComments: "inline",
});
const html = read("shell.html")
  .replace("/*STYLE*/", () => fonts + read("interface.css") + read("style.css") + read("replay.css"))
  .replace("/*BUNDLE*/", () =>
    result.outputFiles[0].text.replaceAll("</script", "<\\/script"),
  )
  .replace("__HEIGHT__", () => fs.readFileSync("height.gz").toString("base64"))
  .replace("__LAYOUT__", () =>
    gzipSync(JSON.stringify(layout), { mtime: 0 }).toString("base64"),
  )
  .replace("__LICENSE__", () => read("node_modules/three/LICENSE"));
fs.writeFileSync("../examples/pebble/index.html", html);
