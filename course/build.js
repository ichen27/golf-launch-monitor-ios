import { build } from "esbuild";
import fs from "node:fs";
import { gzipSync } from "node:zlib";
import { fonts } from "./fonts.js";
const read = (file) => fs.readFileSync(file, "utf8");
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
    gzipSync(read("layout.json"), { mtime: 0 }).toString("base64"),
  )
  .replace("__LICENSE__", () => read("node_modules/three/LICENSE"));
fs.writeFileSync("../examples/pebble/index.html", html);
