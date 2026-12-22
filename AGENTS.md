# SwingScope research

Use Python 3.13 and the virtual environment commands in README.md. Flight integration and input conventions belong in flight.py. Keep camera projection and estimation in camera.py and dataset screening and date holdouts in evaluate.py. Keep the browser chart numerically consistent with the integrator. The image-based pipeline lives under vision/. Preserve the separation between pixels, camera calibration and labels. Read docs/VISION.md before running training.

Run bash ci/run.sh before opening or updating a PR. Use topic branches, review the diff and wait for current checks and required reviews before any authorized merge. Never commit private data, calibrated models or credentials.

Do not infer player identity from sessions, selected club or handedness. Report synthetic tests separately from device validation. Include no-reads in coverage and keep source measurements separate from normalized outputs.

## Full-scene Omniverse work

Read [the full-shot guide](docs/OMNI-FULL-SCENE.md) and run `python -m vision.omni_eval "$SCENES"` locally before renting a GPU. Use the coupled-7i-1 reference for the four venues. Stop if any components differ. Keep the older gravity-only export and procedural generator limited to explicit historical studies. Check each position with `python -m vision.app_rtx "$SCENES" profiles.json probe --venue Bay --views behind --check-only` using the intended venue and view, then inspect rendered probe frames before scaling. Keep guides and review composites out of detector inputs. The reference covers one club and one swing.

## iOS simulator previews

**Deprecated for current previews** — WebGL-only iOS builds, builds with an older Unity player and the historical `private/tour/source` checkout. Use these only for an explicitly requested historical comparison and label the result **Deprecated**.

Use the [SwingScope build guide](iOS/README.md#unity-graphics-in-swingscope) from the intended revision. Rebuild the simulator player if the graphics changed or its origin is uncertain. Install the regular SwingScope scheme on the selected simulator and verify the installed Unity framework UUID and scene data against the export. Check a rendered frame in the requested mode before sharing a preview. Identify the simulator and revision used.

## Launch model evaluation

Use docs/LAUNCH-BENCHMARK.md for all post-shot launch model comparisons. Reserve v1 development and test seeds from training. Select candidates on development, freeze them before test scoring and keep the held-out answer key separate from inference. Report all four panels, include no-reads, and label any change to the tracker or solver as a system comparison.

## Reusable golf graphics

Search the [Coastal Kit inventory](examples/kit/README.md) before building scenery or rendering components. Keep reusable assets in the shared Unity project with their sources, metadata and notices. Register new prefabs and reusable systems in `examples/kit/catalog.json` in the same change. Include two representative views and explain setup and limits. Refresh affected previews and run `python3 examples/kit/pack.py --update` followed by `python3 examples/kit/pack.py --check`. Commit the refreshed index with the source. Validate changes to the portable kit in an empty Unity project before distributing the package.

## Golf scale

Apply [the scale guide](docs/GOLF-SCALE.md) to every new game mode, asset, replay and camera. Use metres for physical dimensions and convert once for yard-based scenes. The regulation ball stays 42.67 mm across throughout play. Use the tracer or a screen marker for visibility. Preserve the same distance per pixel on both map axes and in tap handling.

Run `node --test course/unity.test.js` for scale changes. Use **SwingScope → Validate golf scale** in Unity to check the imported mesh and cameras. Every player build runs this validation. Add checks for new equipment and map formats. Document the measurement source and reason for any intentional change to the reference dimensions.
