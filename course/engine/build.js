import "./unity-build.js";
import "./build-native.js";
import { build } from "esbuild";
import { mkdir, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
const output = await build({
  entryPoints: [fileURLToPath(new URL("./workbench.js", import.meta.url))],
  bundle: true,
  write: false,
  minify: true,
  format: "iife",
  globalName: "DimpleEngine",
  target: "es2022",
});
const js = output.outputFiles[0].text;
const dir = new URL("../../examples/engine/", import.meta.url);
await mkdir(dir, { recursive: true });
await writeFile(new URL("engine.js", dir), js);
const html =
  '<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Dimple · Physics Lab</title><style>html,body{background:#0e1415;margin:0}</style><main></main><script>' +
  js +
  '\nDimpleEngine.mount(document.querySelector("main"))</script></html>\n';
await writeFile(
  new URL("../../iOS/Fixtures/PhysicsLab.html", import.meta.url),
  html,
);
