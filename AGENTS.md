# SwingScope research

## Lead horizontal camera

Keep Play’s default regulation setup to one ball box. Keep the 1× camera, scale, cadence, movement, lock and flight checks. Automatic setup uses gravity-corrected screen right as zero. Preserve `cameraRelative` in saved records and replays. A ball alone cannot establish the intended target. Keep manual alignment and alternate calibration in Camera options.

For field testing in Play, use the [private 1× field build](iOS/README.md#enable-inference) and the [shared Play pipeline](docs/LEAD-MAIN.md#what-play-runs). The field trial admits only the pinned target-right native ball tracker from the Main research freeze. Keep the other study heads offline. Run [chronological replay](docs/LEAD-MOVIE.md) without shot labels before scoring. Report how many swings were found, launched, and playable separately. A simulator result cannot establish physical camera performance.

Use [the Lead mount study](docs/LEAD-MOUNTS.md) for additional camera positions. Keep the target-right 1× field check, native ball and height checks, and initial and final framing checks together. Distinguish known-scale projection, rendered tracking, full app replay and independent phone trials.

Use the physical rear **1× Main** at **1920 × 1080, nominal 240 fps** across new Lead capture, rendered views, training and evaluation. Read [the Main protocol](docs/LEAD-MAIN.md) first. Preserve original sensor samples for measurement. A coarse trigger, a proposal or a coordinate convention never substitutes for the native observation. Use the same Main projection for USD and frame labels. Validate time, optics, resolution and lens when loading data. Keep Ultra Wide 0.5× movies, pilots, weights and calibration scores as historical evidence, separate from new captures and exports. Keep Main weights private until independently validated and approved. Other camera positions retain their own policies.

Keep [everyday alignment](docs/LEAD-MAIN.md#on-the-phone) separate from [grid verification](docs/MAIN-GRID.md). Recheck height and target direction on every remount. Require independent grid movies for any measured radial term. Import only the matching camera geometry and acquisition settings into synthetic scenes. Put all views of a swing in the same split. The December 20 windows informed stand choice and are diagnostic only. Keep prospective sessions closed until predictions are frozen.

Track flight-relevant evidence with the [Lead observation protocol](docs/LEAD-OBSERVATIONS.md). Retain the full ball and club tracks even when a solve fails. Separate native observations, reconstructed motion, learned quantities and generated labels. Report attack angle, club path at impact, launch angle and direction with paired error and coverage. Never report inferred spin as optical rotation or a club silhouette axis as face angle.

Keep the [wide strike record](docs/LEAD-STRIKES.md) for every attempt. Preserve signed offsets outside the face, unknowns and failed solves. Keep surface, outcome and coordinate labels separate. Never force a shaft or edge strike onto the face, promote image overlap to physical contact or train on a synthetic gap as a positive collision.

Use Rust for new implementations, experiments, scripts, data processing and tests. Keep migrated commands and studies in Rust. Verify changes against the same fixtures and report any numerical drift. Pass this direction to all contributors. Keep historical studies reproducible and do not add Python wrappers. Use the [Rust delivery pipeline](docs/LEAD-DELIVERIES.md) for Lead horizontal generation.

Use the [Rust studies](docs/RUST-IMPACT.md) for flight, screening, fitting and scoring. The [historical baseline](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/77756451ead212a5d65e93346433d28a6ab7e60d) preserves the previous commands. Keep the browser chart numerically consistent with the integrator. The image pipeline lives under rust/vision/ and rust/lead/src/spin_evidence/. Separate pixels, camera calibration and labels. Read [the environment policy](docs/ENVIRONMENTS.md) and [vision guide](docs/VISION.md) before training or scoring.

Run cargo test --locked --manifest-path rust/lead/Cargo.toml and bash ci/run.sh before opening or updating a PR. Use topic branches, review the diff and wait for current checks and required reviews before any authorized merge. Never commit private data, calibrated models or credentials.

Do not infer player identity from sessions, selected club or handedness. Report synthetic tests separately from device validation. Include no-reads in coverage and keep source measurements separate from normalized outputs.

For [single-camera pose experiments](docs/LEAD-POSE.md), keep exact landmark coordinates, hidden stage transforms, measured image evidence and synthetic first-contact references separate. Never supply the strike point or true clock to the forecast. Report timing variants as repeated tests of the same motions. No device or model promotion follows from this geometric study.

## Full-scene Omniverse work

Read [the full-shot guide](docs/OMNI-FULL-SCENE.md) and run `lead omni-eval "$SCENES"` locally before renting a GPU. Use the coupled-7i-1 reference for the four venues. Stop if any components differ. All other synthetic environments are deprecated. Keep them and their model exports out of training, augmentation, selection, evaluation and app builds. Preserve archived evidence for inspection. Check each position with `lead app-rtx "$SCENES" profiles.json probe --venue Bay --views behind --check-only` using the intended venue and view, then inspect rendered probe frames before scaling. Keep guides and review composites out of detector inputs. The reference covers one club and one swing.

## iOS simulator previews

**Deprecated for current previews** — WebGL-only iOS builds, builds with an older Unity player and the historical `private/tour/source` checkout. Use these only for an explicitly requested historical comparison and label the result **Deprecated**.

Use the [SwingScope build guide](iOS/README.md#unity-graphics-in-swingscope) from the intended revision. Rebuild the simulator player if the graphics changed or its origin is uncertain. Install the regular SwingScope scheme on the selected simulator and verify the installed Unity framework UUID and scene data against the export. Check a rendered frame in the requested mode before sharing a preview. Identify the simulator and revision used.

## Launch model evaluation

Follow [the model environment policy](docs/ENVIRONMENTS.md). The old launch v1 and optical benchmark environments are deprecated. Freeze candidates before opening held-out observations. Report each position with no-reads and keep simulation, phone replay and live measurement separate.

## Reusable golf graphics

Search the [Coastal Kit inventory](examples/kit/README.md) before building scenery or rendering components. Keep reusable assets in the shared Unity project with their sources, metadata and notices. Register new prefabs and reusable systems in `examples/kit/catalog.json` in the same change. Include two representative views and explain setup and limits. Refresh affected previews and run `cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --update` followed by `cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --check`. Commit the refreshed index with the source. Validate changes to the portable kit in an empty Unity project before distributing the package.

## Golf scale

Apply [the scale guide](docs/GOLF-SCALE.md) to every new game mode, asset, replay and camera. Use metres for physical dimensions and convert once for yard-based scenes. The regulation ball stays 42.67 mm across throughout play. Use the tracer or a screen marker for visibility. Preserve the same distance per pixel on both map axes and in tap handling.

Run `node --test course/unity.test.js` for scale changes. Use **SwingScope → Validate golf scale** in Unity to check the imported mesh and cameras. Every player build runs this validation. Add checks for new equipment and map formats. Document the measurement source and reason for any intentional change to the reference dimensions.

## Shared simulator research

Read [the impact protocol](docs/IMPACT-EVIDENCE.md) before changing physics, data selection or launch models. Use one input inventory and date split across Dimple and Arc Lab. Record the experiment, owner, files, data version and base revision before work, then hand off the actual results, failures and next dependency. Reconcile concurrent changes before publishing. Prior replay filters and universal clubface limits belong to historical baselines. Never use them to delete evidence or set the new learning population.
