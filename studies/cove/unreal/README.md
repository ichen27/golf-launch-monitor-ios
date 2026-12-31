# Cypress Cove in Unreal Engine 5.9

The range is a desktop graphics study. The saved map contains scenery, lighting and seven inspection cameras. The companion OpenUSD stage contains the animated camera and shot. The rendered comparison uses the native level and adds an identical ball and tracer to the two captured images afterward. There is no playable mode, collision setup, packaged game or device benchmark.

## Open the project

Extract the entire Cove directory to writable storage. Use UE 5.9 with the project’s bundled-plugin selections. The project has no version association, so choose 5.9 when prompted.

* **Saved project** — When `Content/Cove/Range.umap` is present, open `Cove.uproject`. In the Outliner, right-click **View • Address** and select **Pilot**. **View • Flight**, **View • Landing**, **View • Tee**, **View • Green**, **View • Bunker** and **View • Water** offer the other perspectives. Use Game View to hide editor widgets.
* **Portable source archive** — When the archive contains `CoveMeshes.zip` instead of the prebuilt level, leave that inner archive intact and run the proof command below. It creates the native map and assets from the supplied geometry. Open **Content → Cove → Range** afterward. Building locally keeps machine-specific texture import records out of the public archive.
* **Animated stage** — To inspect the shot directly, choose an empty level. In **Window → Virtual Production → USD Stage**, open `Cove.usda`. Select the stage actor’s generated Level Sequence and pilot **Drive → Follow**. Scrub frames 0–263 at 24 fps. Launch is at 36 and first contact is at 180. Opening the component library alone places pieces at their design origins.

## Render a proof

Use a fresh writable copy of the [Cove archive](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/main/studies/cove/media) and a checkout of the same Dimple revision. The Rust tool validates and unpacks the shared mesh buffers and converts the camera poses to Unreal units. The C++ plugin creates Unreal assets and places the cameras. The published images come from the original capture. An independent render comparison with the native plugin is still pending.

From the repository root, set `COVE` to the extracted Cove directory and `UE_ENGINE` to the installed UE 5.9 Engine directory. The following commands target Apple silicon Macs. Point `DEVELOPER_DIR` at the full Xcode installation. This setting applies only to the build command.

```sh
cargo run --locked --manifest-path rust/course/Cargo.toml --bin cove-unreal -- prepare "$COVE"
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer \
  "$UE_ENGINE/Build/BatchFiles/Mac/Build.sh" UnrealEditor Mac Development \
  -Project="$COVE/Cove.uproject" -MaxParallelActions=2 \
  -architecture=arm64 -NoPCH -NoSharedPCH -NoUnity -NoUBA -SkipDeploy -NoHotReloadFromIDE
UE_EDITOR="$UE_ENGINE/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
"$UE_EDITOR" "$COVE/Cove.uproject" -CovePass=proof \
  -NoSplash -NoSound -unattended -NoP4 -RenderOffscreen -NoLiveCoding \
  -ExecCmds="t.MaxFPS 30,r.ScreenPercentage 100,r.AntiAliasingMethod 1"
```

The full editor target writes `Plugins/CoveCapture/Binaries/Mac/UnrealEditor.modules` alongside the plugin library. A module-only build can omit this file and leave the editor unable to find the plugin. The Apple silicon build with Xcode 27.1 produced the library and a manifest matching the installed UE 5.9 build.

Only an unattended launch with `-CovePass=proof` or `-CovePass=drive` starts capture. Close the interactive editor for this project first. The first run builds the native map and saves it before adding the temporary camera and water animation. Subsequent captures load that same map. A completed proof produces `Saved/CoveFrames/proof.complete`, frames 0 and 94, and four detail views at 1920 × 1080. Inspect these after the shaders compile. Move the output directory aside before repeating the proof or requesting all 264 clean frames and four details with `-CovePass=drive`. Check `drive.complete` before compositing the shot.

The study ran on a Mac mini with Apple M4, Metal SM6 and Unreal Editor 5.9.0. It used FXAA, manual exposure with physical camera exposure off, 0.62 EV bias, saturation 0.89, contrast 0.93, and no motion blur or bloom. The native **Links** material blends a course painting, ryegrass detail and sand combing. **Orchard** uses vertex colors and a fill term. **Pond** and **Atlantic** use shot-timed wave normals and sky reflections. The sky uses a panorama, the movable sun casts dynamic shadows and exponential height fog softens distant terrain.

## Edit a piece

For an editable subset, use another fresh project copy and build the plugin as above. Use the import command in place of preparation, then load the selected pieces in the editor.

```sh
cargo run --locked --manifest-path rust/course/Cargo.toml --bin cove-unreal -- import "$COVE" --only Tee --only Green_02
"$UE_EDITOR" "$COVE/Cove.uproject" -CovePass=import -unattended -NoSound -NoP4 -NoLiveCoding
```

Open **Content → Cove → Pieces** after the editor exits. Repeat `--only NAME` for each component to include, or omit it to include all groups. Each placement gets a separate actor by default. Add `--mesh-root /Game/StudyMeshes` to share meshes across repeated placements in a new asset folder. This import pass leaves out lighting and cameras and saves no frames.

The 19 terrain actors correspond to the tee, fairway, rough, five greens and eleven sand traps. The shared boundary vertices must agree to prevent cracks. Classification uses triangle centers, so painted collars and lips can extend across a geometric editing boundary. A single mesh and an instanced component serve each repeated prop. There are 33 geometry groups plus the sky and the ball in the design review.

For source edits, work on a copy of the OpenUSD stage. Adjust placements under `/Cove/Course` or edit shared geometry in `Components.usdc`. Use an override layer to change one target under `/Cove/Course/ground_0001`. The stage is Z-up in centimeters. USD X, Y and Z correspond to east, north and height. Unreal swaps the two horizontal axes. The four detail cameras live under `/Cove/Inspect`. The stage's preview materials do not contain the native Unreal shaders. Changes to the stage are independent of a saved level.

To rebuild from an edited stage, use a fresh project copy without a saved level. Move any `CoveMeshes.zip` and `CoveNative` aside first. With OpenUSD’s `usdcat` on `PATH`, run the following from the repository root, then repeat the preparation and proof above.

```sh
cargo run --locked --manifest-path rust/course/Cargo.toml --bin cove-unreal -- pack "$COVE/Cove.usda" "$COVE"
```

The [historical package](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/cec19469e8f970729d14cfdd648ba89f1b41f364/studies/cove/media/Cove.zip) has SHA-256 `b5c3877a79f14874adc783b656477f829b2136f874b1640e2d8de65109d9ab93`. Keep it separate for reproduction of the original capture workflow.

## Sources

[Dimple’s course source](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/10fc881/Unity) supplies the contour fields, camera basis, stock driver trajectory and Coastal Kit inputs. The sky is adapted from [Kloofendal 48d Partly Cloudy (Pure Sky)](https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky) by Greg Zaal and Jarod Guest, [CC0 via Poly Haven](https://polyhaven.com/license). See the [asset notices](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/CoastalKit/SOURCES.txt) for other sources. Engine software is installed separately.
