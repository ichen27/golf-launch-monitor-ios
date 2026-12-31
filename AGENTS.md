# SwingScope research

Use Rust for new work, experiments, tooling and tests. Migrate legacy Python implementations to Rust with parity checks and switch active paths. Do not add Python wrappers. The following file names refer to historical baselines. Flight integration and input conventions belong in flight.py. Keep camera projection and estimation in camera.py and dataset screening and date holdouts in evaluate.py. Keep the browser chart numerically consistent with the integrator. The image-based pipeline lives under vision/. Preserve the separation between pixels, camera calibration and labels. Read [the model environment policy](docs/ENVIRONMENTS.md) before training or scoring.

Run bash ci/run.sh before opening or updating a PR. Use topic branches, review the diff and wait for current checks and required reviews before any authorized merge. Never commit private data, calibrated models or credentials.

Do not infer player identity from sessions, selected club or handedness. Report synthetic tests separately from device validation. Include no-reads in coverage and keep source measurements separate from normalized outputs.

## Full-scene Omniverse work

Read [the full-shot guide](docs/OMNI-FULL-SCENE.md) and run `python -m vision.omni_eval "$SCENES"` locally before renting a GPU. Use the coupled-7i-1 reference for the four venues. Stop if any components differ. All other synthetic environments are deprecated. Keep them and their model exports out of training, augmentation, selection, evaluation and app builds. Preserve archived evidence for inspection. Check each position with `python -m vision.app_rtx "$SCENES" profiles.json probe --venue Bay --views behind --check-only` using the intended venue and view, then inspect rendered probe frames before scaling. Keep guides and review composites out of detector inputs. The reference covers one club and one swing.

## iOS simulator previews

**Deprecated for current previews** — WebGL-only iOS builds, builds with an older Unity player and the historical `private/tour/source` checkout. Use these only for an explicitly requested historical comparison and label the result **Deprecated**.

Use the [SwingScope build guide](iOS/README.md#unity-graphics-in-swingscope) from the intended revision. Rebuild the simulator player if the graphics changed or its origin is uncertain. Install the regular SwingScope scheme on the selected simulator and verify the installed Unity framework UUID and scene data against the export. Check a rendered frame in the requested mode before sharing a preview. Identify the simulator and revision used.

## Launch model evaluation

Follow [the model environment policy](docs/ENVIRONMENTS.md). The old launch v1 and optical benchmark environments are deprecated. Freeze candidates before opening held-out observations. Report each position with no-reads and keep simulation, phone replay and live measurement separate.

## Reusable golf graphics

Search the [Coastal Kit inventory](examples/kit/README.md) before building scenery or rendering components. Keep reusable assets in the shared Unity project with their sources, metadata and notices. Register new prefabs and reusable systems in `examples/kit/catalog.json` in the same change. Include two representative views and explain setup and limits. Refresh affected previews and run `python3 examples/kit/pack.py --update` followed by `python3 examples/kit/pack.py --check`. Commit the refreshed index with the source. Validate changes to the portable kit in an empty Unity project before distributing the package.

## Golf scale

Apply [the scale guide](docs/GOLF-SCALE.md) to every new game mode, asset, replay and camera. Use metres for physical dimensions and convert once for yard-based scenes. The regulation ball stays 42.67 mm across throughout play. Use the tracer or a screen marker for visibility. Preserve the same distance per pixel on both map axes and in tap handling.

Run `node --test course/unity.test.js` for scale changes. Use **SwingScope → Validate golf scale** in Unity to check the imported mesh and cameras. Every player build runs this validation. Add checks for new equipment and map formats. Document the measurement source and reason for any intentional change to the reference dimensions.

## Shared simulator research

Read [the impact protocol](docs/IMPACT-EVIDENCE.md) before changing physics, data selection or launch models. Use one input inventory and date split across Dimple and Arc Lab. Record the experiment, owner, files, data version and base revision before work, then hand off the actual results, failures and next dependency. Reconcile concurrent changes before publishing. Prior replay filters and universal clubface limits belong to historical baselines. Never use them to delete evidence or set the new learning population.
