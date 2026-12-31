# Cypress Cove in Unreal Engine 5.9

The range is a desktop graphics study. The saved map contains scenery, lighting and seven inspection cameras. The companion OpenUSD stage contains the animated camera and shot. The rendered comparison uses the native level and adds an identical ball and tracer to the two captured images afterward. There is no playable mode, collision setup, packaged game or device benchmark.

## Open the project

Extract the entire Cove directory to writable storage. Use UE 5.9 with the project’s bundled-plugin selections. The project has no version association, so choose 5.9 when prompted.

* **Saved project** — When `Content/Cove/Range.umap` is present, open `Cove.uproject`. In the Outliner, right-click **View • Address** and select **Pilot**. **View • Flight**, **View • Landing**, **View • Tee**, **View • Green**, **View • Bunker** and **View • Water** offer the other perspectives. Use Game View to hide editor widgets.
* **Portable source archive** — When the archive contains `CoveMeshes.zip` instead of the prebuilt level, leave that inner archive intact and run the proof command below. It creates the native map and assets from the supplied geometry. Open **Content → Cove → Range** afterward. Building locally keeps machine-specific texture import records out of the public archive.
* **Animated stage** — To inspect the shot directly, choose an empty level. In **Window → Virtual Production → USD Stage**, open `Cove.usda`. Select the stage actor’s generated Level Sequence and pilot **Drive → Follow**. Scrub frames 0–263 at 24 fps. Launch is at 36 and first contact is at 180. Opening the component library alone places pieces at their design origins.

## Render a proof

Use an installed editor executable and a separate copy of the project. Close the editor for that copy first. The command below assumes a POSIX shell in the extracted Cove directory. Set `UE_EDITOR` to the full path of the UnrealEditor executable, including the executable inside the app bundle on macOS.

```sh
COVE_PASS=proof "$UE_EDITOR" "$PWD/Cove.uproject" \
  -NoSplash -NoSound -unattended -NoP4 -RenderOffscreen -NoLiveCoding \
  -ExecutePythonScript="$PWD/Capture/render_cove.py" \
  -ExecCmds="t.MaxFPS 30,r.ScreenPercentage 100,r.AntiAliasingMethod 1"
```

Wait for `Saved/CoveFrames/proof.complete`. Check frame 0, frame 94 and the four detail views at 1920 × 1080. If shaders are still compiling, allow the editor to finish compiling before repeating the proof. Move the entire output directory aside before each run. Set `COVE_PASS=drive` for all 264 clean frames and four details. Verify `drive.complete` and preview the result before compositing the shot. The script does not save its capture target or dynamic water materials into the level.

The study ran on a Mac mini with Apple M4, Metal SM6 and Unreal Editor 5.9.0. It used FXAA, manual exposure with physical camera exposure off, 0.62 EV bias, saturation 0.89, contrast 0.93, and no motion blur or bloom. The native **Links** material blends a course painting, ryegrass detail and sand combing. **Orchard** uses vertex colors and a fill term. **Pond** and **Atlantic** use shot-timed wave normals and sky reflections. The sky uses a panorama, the movable sun casts dynamic shadows and exponential height fog softens distant terrain.

## Edit a piece

The 19 terrain actors correspond to the tee, fairway, rough, five greens and eleven sand traps. The shared boundary vertices must agree to prevent cracks. Classification uses triangle centers, so painted collars and lips can extend across a geometric editing boundary. A single mesh and an instanced component serve each repeated prop. There are 33 geometry groups plus the sky and the ball in the design review.

For source edits, work on a copy of the OpenUSD stage. Adjust placements under `/Cove/Course` or edit shared geometry in `Components.usdc`. Use an override layer to change one target under `/Cove/Course/ground_0001`. The stage is Z-up in centimeters. USD X, Y and Z correspond to east, north and height. Unreal swaps the two horizontal axes. The four detail cameras live under `/Cove/Inspect`. The stage's preview materials do not contain the native Unreal shaders. Changes to the stage are independent of a saved level.

To rebuild from an edited stage, create a fresh copy without the generated Content directory. From its root, run `python Capture/native_geometry.py Cove.usda .` with Python 3.13, NumPy and usd-core installed. Then run the proof command. Keep an original copy of the saved map so a rebuild cannot replace local edits.

## Sources

[Dimple’s course source](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/10fc881/Unity) supplies the contour fields, camera basis, stock driver trajectory and Coastal Kit inputs. The sky is adapted from [Kloofendal 48d Partly Cloudy (Pure Sky)](https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky) by Greg Zaal and Jarod Guest, [CC0 via Poly Haven](https://polyhaven.com/license). See the [asset notices](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/CoastalKit/SOURCES.txt) for other sources. Engine software is installed separately.
