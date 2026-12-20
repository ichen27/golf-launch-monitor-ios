import { build } from "esbuild";
import { fileURLToPath } from "node:url";

await build({
  entryPoints: [fileURLToPath(new URL("./native.js", import.meta.url))],
  outfile: fileURLToPath(
    new URL("../../iOS/Fixtures/NativePhysics.js", import.meta.url),
  ),
  bundle: true,
  minify: true,
  format: "iife",
  globalName: "NativePhysics",
  target: "es2022",
});
