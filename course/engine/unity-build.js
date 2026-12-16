import { build } from "esbuild";
import { fileURLToPath } from "node:url";

await build({
  entryPoints: [fileURLToPath(new URL("./unity.js", import.meta.url))],
  outfile: fileURLToPath(new URL("../../Unity/Assets/Resources/DimplePhysics.txt", import.meta.url)),
  bundle: true,
  minify: true,
  format: "iife",
  globalName: "UnityPhysics",
  target: "es2022",
});
