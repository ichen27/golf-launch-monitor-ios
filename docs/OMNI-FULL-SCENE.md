# Full shots in the four Omniverse scenes

Use the private **coupled-7i-1** export for full-scene work. It pairs the shared golfer and seven-iron motion with the impact solve, three cameras, four venue layers and two flight solutions described in [the fairway study](FAIRWAY-DIVOT.md). There is one swing. Twelve views of it do not give twelve independent shots.

**Deprecated for all model use.** The [earlier four venues](OMNIVERSE-VENUES.md), the impact-zone training corpus and the procedural full-scene pilot are separate historical studies. The same golfer or folder names can appear in multiple exports with different physics. Never substitute a procedural actor, a generic club or an older flight when something is missing.

See the [current model sources and approved motion packages](ENVIRONMENTS.md). For the expansion and bag plans, [check club recoil against the archived ball path](VARIANT-RECOIL.md) in a separate review layer.

## Check the source locally first

Build the [Rust CLI](RUST-IMPACT.md) and put the lead executable on PATH. Set SCENES to the extracted coupled release containing Rig, Motion.usda, venues.json, physics.json, level.json and the four venue folders. Keep all original notices. Private player assets, reference frames, recordings and calibrated profiles are outside this repository.

```sh
lead omni-eval "$SCENES"
```

This checks the rig and SHA-256 fingerprints of the motion, physics, per-venue swing overrides, sets, cameras and textures. Stop on failure. An intentional new release needs its own reviewed fingerprints, frame checks and visual comparison. Changing a checksum just to pass the check defeats its purpose.

For a new camera capture, follow [Dimple camera capture](DIMPLE-CAPTURE.md). Check each position locally with its own clock before reserving a renderer. Run a short probe first and inspect the decoded setup, contact, outgoing ball and orientation at the intended exposure before scaling up. Keep camera profiles, source media and answer keys private. Separate any authorized synthetic render inputs from detector inputs and scoring data.

## Rebuild the review

Build the Rust `lead` executable from the repository root. Put FFmpeg, ffprobe and the native OpenUSD `usdcat` executable on PATH. Labels use a locally installed Avenir Next, DejaVu Sans or Arial font. Set FRAMES to the original directory containing divot, mats and flight. Choose a new destination. The gallery checks the release, render manifests, sample times and PNG contents against the reference passes.

```sh
cargo build --locked --release --manifest-path rust/lead/Cargo.toml
rust/lead/target/release/lead physics-review "$SCENES" "$FRAMES" "$FRESH" --full-shot
```

Open index.html. Choose Behind, Trail or Lead in each row. **Original clip** plays the archived camera view. **Full shot** retains its framing, then continues the ball with the 3D path projected into the same camera. The player finishes 1.1 seconds after impact and the background then holds. The ball is 42.67 mm in diameter. The line and marker help locate it when its projection is tiny. Never use review movies, guides or held frames for detection, training or accuracy measurements. The separate Flight.mp4 follows the fairway shot.

Use `--gallery` for just the original comparisons and follow camera. With neither option, the encoder produces the individual clips and an edited review. `--passes flight divot mats master` selects a subset of those passes. Standalone encodes check the requested clocks against the supplied rig. Only the gallery modes require exact release and capture hashes. Fonts, anti-aliasing and encoding can change display pixels. Preserve the original PNG buffers for analysis.

Run `cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::` for portable checks. To test against private originals, set `LEAD_PACKAGE` to the directory containing Release, `LEAD_FULL_SHOT` to the original full-shot archive and `LEAD_ROOM_FRAMES` to FRAMES. Run the same command with `-- --ignored venue::stage venue::check venue::reference venue::review` in place of the final `venue::`. The private checks compare the original paths, clock receipts and visibility endpoints and encode a short sample.

| Scene | Physical model in the review | Limit |
| --- | --- | --- |
| Practice room | A padded partition intercepts the ball 1.96 m downrange, about 54 ms after launch. It rebounds, falls to the wood floor, bounces and rolls. | The added pad sits ahead of the pool table. The original path hits the rail before reaching the room wall. |
| Simulator bay | The ball strikes the bowed screen at about 90 ms. The local screen normal directs the return onto the carpet. | Both indoor responses use assumed material losses and friction. |
| Driving range | The shot meets the raised turf at about 3.61 s. | The remaining level-ground bounce and roll follow local surface height without calculating new slope forces. |
| Fairway | The coupled shot carries 103.61 yd in 3.48 s, then bounces and rolls to 127.74 yd at 7.07 s. | Ground can hide the ball before rest. |

The 30 fps replay samples a 240 Hz simulation. A camera can lose sight of a ball that still exists in the scene. The fixed views respect framing and test the path against the held scene geometry after the original clip. A centre ray can be occluded even when part of the ball is visible. The JSON files store the release receipt, paths, indoor contacts and visibility endpoints. These are simulated positions.

## Low-light 3D training

See [the unmarked ball study](LOW-LIGHT-3D.md) for training, development results and the separate outdoor contrast check. Only the verified Fairway source has the consecutive 240 Hz window needed for this check.

## New deliveries and phone replay

See [the RTX field study](RTX-FIELD.md) for the checked motion variations, synchronized light and camera conditions, and the paired iPhone and TrackMan development replay.

## Validation

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- flight::indoor venue::
lead omni-eval "$SCENES"
```

Tests without the private release use small fixtures. The optional checks cover indoor contact, the 240 Hz camera handoff, outdoor landing, occlusion and rebound. The short native camera window is independent of the viewing replay. A position inferred from a recording's initial setup can be wrong at impact if the phone moved. A fresh render with checked poses and a separate set of measured shots would be needed to assess tracking accuracy.

## Review a different ball or material

Use the [controlled impact session](IMPACT-SESSION.md) to compare independently measured head rotation and rebound with a replay. The [flight checker](FLIGHT-VALIDATION.md) scores first contact and timed observations separately from launch. Both use the same engine pin.

Use the same verified source swing. For new material experiments the
[Arc Lab engine](https://github.com/ichen27/arc-lab/tree/2364c853bb7b11046a0b7263b2f5a7f0667807ea/packages/physics)
owns the club impulse, aerodynamic forces, barrier, ground contact, skid and roll.
The earlier indoor return calculation in [the indoor solver](../rust/lead/src/flight/indoor.rs) is deprecated for new
material experiments. It remains available to reproduce the approved release.
These experimental overlays are **review only**. Never substitute them into
the camera training, model evaluation or release directories.

Use the [Rust Lead CLI](../rust/lead/Cargo.toml), OpenUSD's `usdcat` and Node 24.
Set ARC_LAB to a trusted local checkout of the linked revision. Use a new output
folder outside SCENES. No Arc Lab npm packages are needed by this bridge.

```sh
lead omni-eval "$SCENES"
lead material-review "$SCENES" "$ARC_LAB" "$OUT/golf"
lead material-review "$SCENES" "$ARC_LAB" "$OUT/foam" --ball foam
ARC_MATERIAL_CHECKOUT="$ARC_LAB" node --test tests/material_replay.test.mjs
LEAD_PACKAGE="$(dirname "$SCENES")" ARC_MATERIAL_CHECKOUT="$ARC_LAB" \
  cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- flight::indoor::material:: --include-ignored
```

Optionally supply `--golf-aero /path/to/coefficients.json` for a separate golf
review. Use a JSON object containing five required coefficients and the optional drag and low-spin lift terms described
in [the engine guide](https://github.com/ichen27/arc-lab/blob/2364c853bb7b11046a0b7263b2f5a7f0667807ea/docs/materials.md#optional-measured-properties-in-materials-v2).
Keep the coefficients and the resulting layers private. This changes golf
flight only. The foam profile rejects the override. The review records the
source file hash and the layer includes the actual settings. With this option, the bridge uses the standard effective head mass.

For a golf-only outdoor comparison, use a separate study file.

```sh
lead material-review "$SCENES" "$ARC_LAB" "$OUT/study" --golf-study "$PROFILE"
```

The study exports **Fairway and Range only**. Choose this option or the older
air-only flag. An [equipment library](EQUIPMENT-REPLAY.md) can select a complete
seven-iron setup by ID with `--setup-id`. A stage-based study instead supplies
at least one of `impact`, `aero`, `tee` and `ballProperties`.
See [Arc Lab's golf study schema](https://github.com/ichen27/arc-lab/blob/2364c853bb7b11046a0b7263b2f5a7f0667807ea/docs/materials.md#golf-studies).
The pinned solver validates and applies each stage. Review the file hash and
compare `requested_stages` with `stages` in `study_source`. A wood-only fit
does not change the reference seven-iron strike. A tee profile substitutes
a golf ball and tee turf contact response on the outdoor geometry. It keeps
the fairway rolling resistance. This cannot establish fairway or rollout accuracy.

A club family may specify a ball and face normal response in place of face
stiffness. An exact `impact.byClub["7 Iron"]` entry takes precedence over the
iron family. A `ballProperties` specification carries the same mass, radius,
inertia and cover response throughout the shot. For low-spin flight,
supply both `liftLow` and `liftScale`. The optional tee shear term increases
damping with slip during compression. Use separate output folders to
isolate club, air and turf changes. Changing flight should preserve every
component of the initial launch. A range calibration needs independent
course checks before adoption. Keep trial layers out of the approved release.

The terrain sampler extends the incoming flight to find the first contact.
The second pass can refine the subsequent track only beyond the two samples
bracketing that contact. Compare two profiles that differ only in tee response.
First-contact position, time, velocity and spin must agree exactly.

The exporter reopens each saved layer and checks both frame rates, every key
time and the matching ball center to 1e-9 m per axis. The review records the
number of verified keys. This checks serialized replay at the recorded times.
Exposure, image cadence and between-key motion require separate camera tests.

Open Fairway.usda or Range.usda in the new directory. Standard exports also include Home.usda and Bay.usda.
Keep the relative link to the original release intact. Check review.json for the
inputs, impact speed and spin vectors, impulses, energy losses and end condition.
The shot starts at frame 324. Arc Lab advances at 480 Hz and records at 240 Hz
with extra keys at exact contact times. A 30 fps capture advances eight time
codes per frame for normal speed. Rendering time and exposure are separate.

Dimple supplies authored scene geometry and the reference delivery. The adapter
checks the pinned physics modules before loading them. It has no alternate solver.
USD stores the positions and a descriptive `dimple:physics` attribute on
`/World/ShotBall`. PhysX does not advance this ball. Recalculate after an edit.
The original swing animation remains fixed even if the computed recoil changes.
There is no live collision handling, spinning surface animation or moving screen.

The indoor collision uses the local plane at the first hit and a simplified
floor and mat edge. Outdoor terrain follows a longitudinal section with uniform
fairway material and no cross slope. The regulation ball leaves the Range mesh
in this review. The last supported sample ends the replay, with null rest and
total fields. Treat all material coefficients and the 7 g foam profile as
illustrative until measured independently. Do not infer rebound safety or
accuracy from agreement between the engine and its exported positions.

## Individual TrackMan flights in Omniverse

Keep the source selections as a control. For separate studies, [apply documented club corrections](TRACKMAN-CLUB-CORRECTIONS.md) or [compare a normalized range air calibration](RANGE-AIR.md). Neither option changes the approved motion packages.

Use the same Rust CLI, OpenUSD tools and pinned Arc Lab
checkout used for the material review. Supply private TrackMan virtual range
activity JSON files or a Trackman-Shots.csv containing raw and normalized
columns. Use a fresh directory outside the release.

```sh
lead trackman-replay "$SCENES" "$ARC_LAB" "$OUT/flights" "$EXPORT"
```

Additional export paths can follow the first. Add `--golf-study "$PROFILE"` for
a bounded private calibration. The default uses the shared solver defaults.
The importer pairs raw and normalized measurements by ID and drops previously
accepted IDs. Review Excluded.csv when present. The importer keeps unflagged
range shots with a complete normalized launch and first-flight summary.
It skips course play and unsupported measurements. In Replay.csv, shot is the
one-based attempt across input files, source is the file ordinal and row is
the one-based stroke or CSV data record. Treat the outputs as private.

To identify specific heads, shafts and balls, use an
[equipment library and optional source-row map](EQUIPMENT-REPLAY.md).
This supports more than one driver under the same club name and records
the selected setup on each shot.

A stage-based study can specify a single `ballProperties` object with all seven
fields `massKg`, `radiusM`, `inertiaFactor`, `friction`, `stiffnessNPerM`,
`restitution` and `ratePerMps`. Both simulations use that ball, including
the launch used to reconstruct Matched. A club-specific head in
`impact.byClub` takes precedence over its family. Use an exact engine name
such as `7 Iron` and a complete head profile. The override can also supply
head `massKg` and face `friction`. The club selection and ball category in
an export cannot identify the physical equipment. Record measured properties
and assumptions separately alongside the study.

For this TrackMan replay only, a private study may include
`impactWithGeometry` alongside `impact`. Both must cover the same families
and the same `byClub` names with valid Arc Lab properties.
The alternate calibration applies only when
the raw club data includes both dynamic lie (20–90 degrees) and swing radius
(0.25–3 metres). These bounds reject placeholders and apparent unit errors.
The two values select a measurement group. They are not continuous physical
inputs to the impulse. A missing pair uses the base profile. No date, record
number, ball launch or target selects a profile. Both groups use the same
engine and identical flight and ground settings. The launch replay ignores
both impact profiles. Keep calibration JSON private alongside the report.

A study head in either profile can include `faceMap` for local face response
at the strike, `sole` for energy lost to ground contact before impact and
`shaft` for head rotation and shaft response. The importer has no direct
measurements of ground penetration, shaft deflection or head angular speed.
Use the study radius and rotation assumptions with care. If the reported
club speed already reflects turf drag, applying it again can double-count
the loss. A simulated stop or separating contact skips that Club path only.

For a separate synchronized 3D marker capture, use the
[independent impact measurements](IMPACT-MEASUREMENT.md) to recover the
incoming rate. Keep post-contact observations exclusively for calibration
on other shots or for validation.

In stage-based studies, when the engine reports any of these effects,
`ClubContact.json` maps
unpadded shot numbers from Replay.csv to the Club event's `contactStudy`
values. Check `counts.ClubContact` in Review.json for coverage. These are
simulated diagnostics for the selected head. Only the enabled effects appear.
A replay with no such events omits both the file and the count.
For example, the synthetic 80 mph iron test in `rust/lead/src/flight/indoor/material/trackman/tests.rs`
uses a 4 mm high strike and a 0.98 face restitution multiplier. Its
`sole.lossJ` is about 1.13 J before ball contact. The separate `shaft.dampingJ`
is about 0.005 J during contact. Neither value is a TrackMan reading.

Compare the two-group study with a shared-profile control. Different sensor
coverage can coincide with equipment or venue changes. Any gain from this
split requires independent validation before use on a new recording setup.

Extract or copy the entire output folder. Choose an ID from Replay.csv, pad
to four digits and open the corresponding .usdc file in an Omniverse viewer.
Select the **/World/Follow** camera, rewind to zero and play in real time.
Each second spans 240 time codes. The default ball is 42.67 mm in diameter.
The sphere, bounds and height above the mat use the engine radius recorded
as `ball_radius_m` in Review.json. World axes are forward, left and up in metres.
CSV lateral values are positive
right. Heights are relative to the launch centre.

| Folder | Inputs and endpoint | Interpretation |
| --- | --- | --- |
| Matched | Normalized launch plus reported peak, flight time, descent and first landing | Constrained playback to first touch. A spline uses the engine flight to estimate the intermediate path and apex time. Never score this as a prediction. |
| Launch | Normalized launch speed, elevation, direction, spin rate and axis | Simulated flight, contact and roll to rest. |
| Club | Original supported club, club speed, attack, path, face, dynamic loft and strike offsets | Simulated impact through rest. No ball readings enter this simulation. Missing and out-of-bounds deliveries have no file. |

To compare the trajectories together, open the matching **Compare** file
and select **/World/Overview**. White follows Matched, cyan follows Launch
and orange follows Club when present. The white ring indicates first landing.
The gold ring marks the reported final position when available. The overview
uses enlarged markers to make small differences visible. Read the raw
right-handed delivery fields in Replay.csv, including offset and height in
millimetres. The unmodified delivery is retained when it exceeds solver
limits. No impact is inferred for missing readings.

All three use the same Arc Lab material engine. The original training scene
remains immutable. A static copy of the verified range extends level ground
past the original outfield to match normalized shots. The release actor and
swing are omitted because the shot summary supplies no swing animation.
The two predictive tracks retain fractional contacts from the solver.
TrackMan totals are references only. Surface response and bounce times are
model assumptions. Check Review.json for calibration provenance. A profile
may overlap the sessions being replayed. These layers are for private review,
outside the approved model inputs.

### Optional RTX verification

Start a local Kit render service on an RTX system. Select real-time ray tracing
with denoising, disable motion blur, and set `KIT_PORT` to its local HTTP port.
The machine needs read access to the source layers and the capture workspace.
Use a new output folder. Choose one stage per unique filename in a batch.
The capture selects Follow for individual tracks and Overview for Compare.
In the latter case the position receipt follows the white marker and holds
it at landing while the other simulations finish.

```sh
lead trackman-kit "$OUT/probe" "$STAGE" --probe --check-only
lead trackman-kit "$OUT/probe" "$STAGE" --probe --kit-port "$KIT_PORT"
lead trackman-kit "$OUT/frames" "$STAGE" --kit-port "$KIT_PORT"
```

To run the jobs separately, use `--prepare` with a new batch directory.
Render each `request.json` with Kit and keep its `sharp.0001.png` beside
the request. Repeat the command with a fresh output and `--from BATCH`.
The importer checks the request, source digest and frame dimensions.
The probe samples distinct start, peak, touchdown and final times. Each
sample has its own offset layer. Full capture advances by eight time codes. The exact
end key is included even if the last interval is shorter. A constant 30 fps
movie rounds this partial interval up to the next display frame. Compare
frames.json with the source positions, check the frame hashes and inspect
the imagery. The stored motion drives rendering. Enabling a second dynamic
ball simulation would invalidate the comparison.
