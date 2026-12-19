# Cove · Unreal Engine 5 capture study

This folder supplies a content-only UE5 project and an animated OpenUSD driving range. **Unreal Editor playback and rendering are unverified.** Treat any preview produced in another renderer as an art study. Record the actual engine version, hardware, rendering path and quality settings when capturing a comparison.

## Open the course

1. Extract the entire folder onto writable storage. Keep `Cove.usda`, `Components.usdc`, `Ground.jpg` and `Sky.jpg` together. Open `Cove.uproject` from an installed UE5 editor with the USD Importer and Movie Render Queue plugins. The project leaves the engine association blank so the local editor can be selected.
2. Create an **Empty Level** and save it in Content. Choose **Window → Virtual Production → USD Stage**, then **File → Open** inside the stage panel. Choose `Cove.usda`. The project has no prebuilt Unreal level. Opening `Components.usdc` alone stacks all source pieces at their design origins.
3. Inspect the course and the animated **Drive → Follow** camera. Select the USD Stage Actor and open its generated **Level Sequence** in Details. Scrub forward from frame 0. The drive starts at frame 36 (1.5 s). Pilot the Follow camera to compare the tee, apex and landing against the matching Unity frames.

## Capture and verify

* Use one Camera Cuts section covering the full drive, bound to Follow. If a persistent movie sequence is needed, save a master Level Sequence, include the stage's animated sequence as a subsequence and bind its camera. Confirm both the ball and camera advance when scrubbing the master.
* Check the shot at 1280 × 720, 24 fps, starting at 0. The `endTimeCode` at the top of `Cove.usda` is inclusive. Use one frame beyond it for an exclusive Sequencer endpoint. Keep the camera's animated lens, 36 × 20.25 mm filmback and full frame. Set motion blur to zero, use one temporal sample and lock exposure after checking daylight. Save lossless PNGs via **Window → Cinematics → Movie Render Queue**.
* Before exporting the entire movie, render a tee frame and one mid-flight frame. Inspect the flag placement, ball scale, orange tracer, water highlights and ground texture. Import behavior varies by editor version. If the sky is blank, check whether the sky light needs a cubemap and a separate visible sky material from `Sky.jpg`. If colors are missing, check the USD Preview Surface imports and vertex color settings. Check that each trace segment appears only as the ball reaches it. Record any material, lighting or animation fixes alongside the capture.
* Compare corresponding frames before encoding. A desktop cinematic capture cannot establish Dimple's iPhone performance, visual quality or feasibility.

## Source conventions

The root stage references each component independently. Edit the placement transforms under `/Cove/Course`. To change shared geometry, edit its source in `Components.usdc` on a copy. Use a separate USD layer for shot-specific overrides. The stage is Z-up, in centimetres. East, north and height correspond to USD X, Y and Z. The physical ball mesh is animated at the supplied centre positions. Orange tube sections measure 0.038 yards across and are separate from the ball. Diffuse vertex colors are linearized from sRGB and the course texture uses UVs covering 200 × 360 yards. The directional light and environment are initial lighting choices. The stage does not supply Unreal-native gameplay, collision, mobile optimization or a packaged application.

See Epic's [USD Stage guide](https://dev.epicgames.com/documentation/en-us/unreal-engine/universal-scene-description-in-unreal-engine), [USD Stage quick start](https://dev.epicgames.com/documentation/en-us/unreal-engine/usd-stage-editor-quick-start-in-unreal-engine) and [Movie Render Queue guide](https://dev.epicgames.com/documentation/en-us/unreal-engine/movie-render-pipeline-in-unreal-engine). The environment orientation follows the [OpenUSD DomeLight convention](https://openusd.org/release/api/class_usd_lux_dome_light.html).

## Inspect and adjust a single piece

The full range exposes **Tee**, **Fairway**, **Rough**, **Green_01** through **Green_05** and **Sand_01** through **Sand_11** under `/Cove/Course/ground_0001`. Pick one group in the stage panel, then edit its **Geometry** or its own **Finish** in an override layer. For example, set a different texture file on `Sand_04/Finish/Turf` to adjust just that bunker. Each piece retains the full-course UV frame. Keep the shared edges fixed when sculpting, since moving one patch independently can open gaps. Classification uses triangle centres and the range's underlying cut fields. The painted lip and collar detail can extend across those editing boundaries. Every triangle is assigned once, and adjacent pieces retain matching surface normals.

The four still cameras live under `/Cove/Inspect`. Select **tee**, **green**, **bunker** or **water** and pilot it at frame 0 for a repeatable 16:9 detail shot. Adjusting these cameras leaves **Drive → Follow** unchanged.

The pond and ocean both use specular dielectric USD Preview Surfaces. Their highlights depend on the renderer's reflection and lighting setup. The OpenGL study's moving water normals, procedural reflections, fine turf grain, sand ridges and distance haze are shader effects outside this USD material set. Rebuild and verify those effects in the editor before drawing conclusions about their Unreal appearance.

## Sources

Dimple's [course source](https://github.com/ichen27/golf-launch-monitor-ios/tree/10fc881/Unity) supplies the contour fields, camera basis, stock driver trajectory and Coastal Kit assets. The sky is adapted from [Kloofendal 48d Partly Cloudy (Pure Sky)](https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky) by Greg Zaal and Jarod Guest, [CC0 via Poly Haven](https://polyhaven.com/license). Other artwork follows the source repository terms.
