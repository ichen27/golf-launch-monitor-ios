# Retargeting one captured golf swing

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The [motion transfer](../vision/omni_mocap.py) drives a right-handed avatar from one indoor seven-iron swing in [MultiSenseGolf v4](https://doi.org/10.7910/DVN/LCCLLW). The inertial record supplies the body motion. Dimple supplies the club delivery and ball flight. The golfer in the phone recording, the source of the body track and the avatar are separate. This comparison cannot establish that a rendered swing matches a particular person's delivery.

The dataset is listed under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). See the [study methods](https://doi.org/10.1038/s41597-026-08648-4). The 200-attempt development selection was already screened by outcome. Its recordings, track identifiers and timestamps stay local. Render packages use derived avatar poses. Keep them separate from blind image inputs.

## Source and alignment

The local manifest supplies a relative HDF5 path and the front camera's annotated impact time. The loader reads `pns-joint-root-relative-position/cm-values` and `pns-joint-quaternion/angle-values` only. It compares the two sample clocks exactly. Each sample contains 21 joint positions and 21 scalar-first parent-relative quaternions. Positions are converted from centimetres to metres. Parent rotations compose from hips to head and feet before the coordinate change.

From the 200 attempts, 27 had clear clock flags and a maximum gap of at most 22 ms. The additional screen requires coverage of the full aligned window, finite positions, near-unit rotations, strictly increasing timestamps, a stable lead ankle, a 30–60 cm stance, at least 70 cm of vertical hand travel and median hand spacing no greater than 16 cm. The hands move toward the trail side on the backswing and toward the lead side in the finish. This directional check selects a motion consistent with the right-handed rig. It does not identify a participant or independently verify handedness.

One track met all criteria, with 429 samples and a maximum gap of 21.0 ms. Its position and orientation clocks agree. The recorded direction between the feet estimates the target line. Source Y points up. In Dimple, X points downrange, Y toward the ball from the player, and Z up. The lead ankle moves no more than 20 mm from its address position during the screening interval.

Time zero is the hand midpoint's downrange crossing of its address position near the annotation. It occurs 38.09 ms after the front-camera annotation in this take. This is a phase alignment choice. Neither that crossing nor the camera frame locates physical ball contact precisely. The pose interpolator uses the source clock, resamples at 120 Hz and smooths with a 13.75 ms Gaussian standard deviation. Filtered rotation matrices are projected onto orthonormal frames. Sampling the result at 240 Hz does not add measured frames.

## What the rig changes

- The tracked pelvis, hip line, spine, shoulder line and head displacement drive the body. The position scale matches the avatar's nominal leg length. Relative head rotation drives the gaze from an assumed address pose.
- Both toes pivot on fixed anchors. Foot heading follows the recorded rotation change, and ankle rise controls heel lift. The pelvis can lower to keep the legs within reach. A two-link solve uses the measured knee bend direction.
- The synthetic shaft and face keep their authored orientations. A smooth clock change begins the takeaway about 239 ms earlier. It fades to zero 370 ms before impact. Where the hands are free to move, the club, grip and socket translate together toward the measured hand pair relative to the shoulders. The transfer weight reaches 87% and fades to zero over the approach to the protected interval. The address position and a ground-clearance guard limit early downward movement.
- The arm solver uses the measured elbow directions and fractional extension. It can shift the grip target by up to 115 mm before blending and tilt the upper body by up to 0.165 radians. Shoulder travel is limited to 45 mm scaled by avatar stature. The anchors sit 41 mm either side of the grip midpoint along the shaft. [Separate hand surfaces](OMNI-HANDS.md) place the anatomical cuffs away from the shaft. Fingers, grip pressure and joint loads were not measured.
- **From 80 ms before to 80 ms after impact the original simulated club pose is retained exactly.** The body continues moving from the recording. Irons use the [review sole](OMNI-LIE.md). The paired control keeps the same 160 mm lateral miss and a stationary ball. No ball flight or synthetic launch label is inferred from the inertial record.

## Reproduce locally

Install the [vision dependencies](VISION.md) plus `h5py`. Prepare [Arc Lab](https://github.com/ichen27/arc-lab) with Node dependencies and set `ARC_LAB_ROOT` to the checkout. Set `IMC_MANIFEST` to the private development CSV with columns `club`, `license`, `clock_or_track_flags`, `imc_delta_max_ms`, `imc_file` and `front_impact_unix_s`. The chosen track must be unique and all input paths must remain inside the manifest directory. Without these inputs, the public tests can still exercise synthetic clocks and frame rotation.

```sh
mkdir -p private
export DIMPLE_OMNI_EVENTS=private/motion-events.jsonl
node vision/omni_events.mjs > "$DIMPLE_OMNI_EVENTS"
python -m unittest discover -s tests -p 'test_omni_mocap.py' -v
```

Use `retarget(swing, load_track(manifest))` after equipment fitting, the [measured timing profile](OMNI-MOTION.md), lie checking and arm reach fitting. Supply seconds relative to contact in the interval −1.8 to +1.2. The returned rig keeps the standard `pose(t)`, `body(t)` and `motion(t)` interface. Its body solver replaces the preceding shoulder fit. The [comparison builder](../vision/omni_comparison.py) samples the resulting body for the camera and scene.

## What was checked

The end-to-end check uses training rows 71 and 72 on their original fairway. At 181 instants per attempt, the upper and lower arm and leg lengths stayed constant and both grip anchors matched the shaft. The two club paths stayed 160 mm apart. The control ball stayed fixed. All 33 sampled motion arrays within the protected interval matched their respective baselines. The entire swept ground response record also matched for each row.

A separate 721-pose check of row 71 at 240 Hz found maximum shoulder glide of 8.43 mm and a 64.7 mm vertical range at the trail ankle. The lead ankle's vertical range was 4.0 mm. The highest hand midpoint relative to the hips occurred 375 ms before contact in the aligned source and 404 ms before contact on the rig. The two-link solve visibly changes elbow angles. Median absolute differences from the filtered reference were 12.9° on the left and 3.3° on the right. Maximum differences reached 24.9° and 28.5°. These values describe one development example. No independent biomechanical or field accuracy claim follows.

## Room for the impact comparison

Setting `room` in a scene plan chooses [a procedural room](../vision/omni_room.py). Four mat corners come from a floor projection through the [device camera](OMNI-DEVICE.md). The room beyond the mat, furniture, materials and lamp powers are visual estimates. The 6 mm mat sits on a wood floor. A desk, open laptop, chairs, bottles, door, blinds and games table use modeled geometry. The material maps are [Laminate Floor 02](https://polyhaven.com/a/laminate_floor_02) from Poly Haven and the existing turf and normal maps from the [scene package](SCENE-FIDELITY.md). No pixels from the private recording are used as a background or texture.

The indoor comparison reuses row 71 with a separate mat lie and orange cover. The same sole brushes the original fairway but clears the shorter mat pile. The room is for inspecting the near-impact window only. The simulated ball would reach the rear wall about 88 ms after impact. No collision with that wall is modeled. The comparison stops before then.

See the [swing library](OMNI-LIBRARY.md) for per-attempt timing transfer, the [revised grip](OMNI-HANDS.md) and a scan-free OpenUSD export.
