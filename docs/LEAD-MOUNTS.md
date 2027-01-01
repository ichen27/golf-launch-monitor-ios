# How flexible is the Lead mount?

Use **Play → Shot Lab**, the rear 1× Main camera in landscape at 1920 × 1080 and 240 fps, and a regulation ball. Put the phone clear of the club and ball. Keep the long edge close to level. Hitting toward the right side of the image gives the [private field build](../iOS/README.md#enable-inference) more options.

| Placement | Tilt down | Roll either way | Requirements |
| --- | --- | --- | --- |
| Standard | 45–75° | 1.5° | Existing Main checks |
| Additional field positions | 38–47° | 6° | Target to the right, native field tracker, ball or measured height, and room for flight |

The standard rules take priority where the two overlap. An angle of 55° down with 6° roll fails. The limits are continuous between tested configurations. A passing angle alone cannot qualify a shot. Leftward shots, foam, optical or stereo setups and builds without the verified field tracker retain their existing limits.

## Setting up

1. For a first try at the added positions, aim **42° down**, close to level, with the lens about **1.6 m from the ball** on the diagonal. Keep the ball near **34% across from the left and 60% down**. The live circle and dashed box show where to aim. The angles describe the phone, so tilting the phone changes both the view and the measured pose.
2. Set one white ball directly on the mat. Let six native outlines establish scale. For a comparison against a launch monitor, also measure the vertical lens height from the hitting surface. If using manual height, enter the vertical measurement, never the diagonal distance.
3. Mark a straight mat edge toward the target. Confirm the arrow. Set the actual gap under the ball if using a tee. Check framing again and repeat setup whenever the stand moves. Moving the phone back makes a large ball smaller. Framing it farther left leaves more time to observe launch.

The added positions require the ball center 30–37% across and 50–66% down. The ball must span 34–44 native pixels, with at least 31.5 observed ball diameters between its center and the right edge. These conditions interact. At 34% across, a 40 px ball has room and a 41 px ball does not. The preview can acquire a slightly wider range because thresholding can shrink the contour. The native check decides whether to issue a reading. An attempt may stop before triggering. A captured attempt with failed measurement remains reviewable without a score.

The six-point setup stores its own verified calibration (v15). Older records keep their original rules. In the added positions with manual height, the native resting ball verifies the entered height. A disagreement above 5% withholds the result. This guards against large discrepancies. Smaller errors remain possible. Automatic ball calibration lacks that independent tape measurement. No ground-truth launch labels enter tracking, height selection or setup.

## What the study tested

Use the approved [Omniverse source](OMNI-FULL-SCENE.md) and [Main collection](LEAD-MAIN.md). The four venue components were verified against their frozen hashes. The study changed the physical camera transform around recorded delivery variants. It did not rerender every venue at every angle. The first projection grid covered 25–75° tilt, up to 10° of roll either way, 1.10–2.25 m lens-to-ball distances and multiple framing offsets. The follow-up grid varied framing more densely. Camera height follows from viewing angle, framing and distance.

The first grid had 61,145 camera and clip pairs, including 185 training and 880 development placements. The second had 1,601 placements × 184 examples. Each pair had a clean projection and three repeatable perturbations, for 244,580 and 1,178,336 solver calls respectively. The motion inventory comprises 145 training and 39 development variants from 96 and 28 source groups. It contains a Pro 241, TSi3 and Stealth Plus. The groups, camera placements and noise draws have different meanings. Only 28 original development groups underlie the following comparisons.

The same 240 Hz trajectories, subframe phases and 3 ms row timing feed the app's 3D solver. Stress assumptions are one native pixel standard deviation per moving coordinate, 3% in moving diameter, 0.5 pixel at address, 1% in height, 0.25° each in roll and tilt, two pixels per aim coordinate and 10% missing observations. These are hypothetical errors. Geometry alone omits occlusion, image blur, detector mistakes and the phone's actual distribution of calibration errors.

The control is 47° down, level, 1.55 m away, at 37% across and 61% down. Each trial reuses its control motion and noise draw. A joint pass needs a reading within 3 mph of simulated speed and 1.5° each of elevation and horizontal direction. Missing readings count as failures. The working margins for increases in paired mean absolute error were 0.25 mph and 0.15° per angle. Development results informed the limits, so these are exploratory estimates.

| Development comparison | Trials | New readings | Control readings | New joint passes | Control joint passes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Broad proposal, 38–55° and loose framing | 28,665 | 20,460 | 24,255 | 19,460 | 23,275 |
| Final angle and unteed framing checks, before tee or shot recheck | 57,330 | 51,119 | 48,510 | 48,794 | 46,550 |
| Both framing checks pass geometrically | 27,006 | 24,399 | 23,128 | 23,410 | 22,316 |
| Inset example, x 34 or 37%, y 55 or 61%, distance 1.65 m | 6,552 | 5,741 | 5,544 | 5,452 | 5,320 |

The broad and dense grids have different placements. At x = 40% and 1.65 m, 17 configurations lost readings in both splits. The new guide stops at 37%. Of the 490 remaining nominal configurations, 30,324 of 57,330 noisy trials fall outside the second geometric framing check. They would need reframing. The conditional 90.3% read rate excludes those attempts. In the inset example every trial passed both framing checks. With clean centers there were 8,999 readings in 9,002 eligible development cases versus 9,002 controls.

| Mean absolute error on the 22,313 paired readings | Added positions | Control |
| --- | ---: | ---: |
| Ball speed | 1.179 mph | 1.118 mph |
| Elevation | 0.255° | 0.286° |
| Horizontal direction | 0.473° | 0.443° |

All three differences met the study margins. Speed and direction were slightly worse. Resampling the 28 groups 5,000 times gave descriptive 95% intervals of +0.41 to +8.73 percentage points for reads and −0.39 to +8.62 points for joint passes. Eleven configurations lost joint passes in both splits. The results support testing the guide. They cannot prove unchanged accuracy on a real phone.

## Rendered checks

OpenUSD Storm on Metal rendered the Omniverse USD stages locally. NVIDIA Kit and RTX were unavailable. The same motion appeared in each camera for each of three development examples. Each clip contains 37 instantaneous frames, with 24 copies of the first frame for trigger warm-up. The initial panel uses the pinned Main pixel tracker and the original coarse trigger with known height, pose, tee and target. It isolates the moving track and solver from automatic scale estimation. Scoring used frozen predictions. Storm issued Hydra warnings during capture, so these are diagnostic renders.

| Tilt and roll | Slant distance | Tracked | Launches | Reason for no launch |
| --- | ---: | ---: | ---: | --- |
| 47°, 0° | 155 cm | 3 | 3 | — |
| 38°, −6° | 155 cm | 3 | 3 | — |
| 42°, +3° | 155 cm | 3 | 3 | — |
| 47°, −6° | 155 cm | 3 | 3 | — |
| 39°, +5° | 135 cm | 3 | 2 | Too few centers |
| 38°, +6° | 125 cm | 3 | 1 | Too few centers |
| 30°, +10° | 155 cm | 3 | 2 | Direction |
| 47°, 0° | 110 cm | 3 | 1 | Too few centers |
| 47°, 0° | 225 cm | 3 | 3 | — |
| 55°, +6° | 170 cm | 3 | 2 | Conflicting scale |

The tracker found 30 of 30 balls. The solver returned 23 launches. Some of these positions fail the final framing checks. A second panel used the same control plus x = 34%, y = 61% and 38°/−6° at 165 cm, 42°/+3° at 155 cm and 47°/−6° at 165 cm. All 12 yielded launches with supplied calibration. Only six of the nine added views cleared the original rendered native size checks. The default sphere appeared too small. Replacing the manually entered height with that contour estimate increased predicted speeds by 8.56–14.17 mph over truth across the 12 renders.

## Checking calibration in pixels

The third panel repeated those 12 views with a fine mesh at the original physical radius. All 12 produced a moving track and a launch when given the true camera height. The table uses the same tracks with three different ways of determining height. Aim, gravity and tee remain known. The automatic method uses six pre-impact outlines of the unteed ball and reuses the result for the teed view at that mount. Simulated stationary frames repeat nearly identical pixels.

| Height source on the nine additional views | Readings | Joint passes | Speed MAE | Elevation MAE | Direction MAE |
| --- | ---: | ---: | ---: | ---: | ---: |
| Automatic ball setup | 9/9 | 3/9 | 2.991 mph | 0.076° | 0.183° |
| Measured to nearest cm, verified within 5% | 4/9 | 4/9 | 0.168 mph | 0.106° | 0.248° |
| Earlier manual adjustment applied for comparison | 9/9 | 0/9 | 6.512 mph | 0.042° | 0.139° |

MAE covers readings only. The automatic control gave 3/3 readings, one joint pass and 3.089 mph speed MAE. On the same four accepted additional views, automatic speed MAE was 2.779 mph and the earlier adjustment yielded 5.426 mph. The manual check passed 2/3, 2/3 and 0/3 at the respective 38°, 42° and 47° positions. The five rejected silhouettes disagreed by 5.08–6.36%. Shifting the manual input by −1 cm or +1 cm changed coverage to 1/9 or 8/9. This sensitivity needs physical investigation. Keep the independent measurement accurate. Never adjust it to force a pass.

An iOS simulator test also passed 37 frames of native luma with neutral chroma through the field build at 42°/+3° and verified the saved result. The coarse sphere originally produced 120.04 mph on a 108.28 mph example. The revised code refused that discrepancy and measured 111.22 mph from the fine mesh with entered height. The app applies its device timing assumptions to instantaneous frames. Isolated solver numbers above use the renderer clock. The full path included one synthetic motion at one angle.

The archived 38.98°/+5.28° phone recording passed the new angle check with the exception disabled. We used 32 known swing windows comprising 9,277 frames. All 32 showed a framing warning. The ball appeared above the permitted region in 25 and outside the horizontal limits in 11, with overlap. There were zero locks, bursts or launches and no new TrackMan accuracy comparison. This check cannot estimate full-session false triggers. Keep the [older continuous run](LEAD-MOVIE.md) separate.

## Reproduce the camera inputs

Use a private, verified Main scene collection. Preserve the originals and the source split. Run from the repository root.

```sh
cargo build --release --locked --manifest-path rust/lead/Cargo.toml --bin lead
LEAD=rust/lead/target/release/lead
"$LEAD" omni-eval "$SCENES"
"$LEAD" mount-study "$COLLECTION" "$NEW_OUTPUT"
"$LEAD" mount-framing "$COLLECTION" > "$NEW_OUTPUT/framing.jsonl"
```

`observations.jsonl` contains the initial rolling-shutter sample grid. `stages.jsonl`, `validation.jsonl` and `mesh.jsonl` reference the initial, reframed and explicit-sphere USD stages. The last panel uses an unsubdivided 96 × 48 mesh at 21.335 mm radius with the original ball transforms and material. The `guide.json` record selects the first 42°/+3° view. For each stage render camera `/World/Lead`, frames 312–348 at 1920 px width with the [Storm session layer](../rust/lead/src/storm.usda). Use only image data as detector inputs. Keep per-frame trajectory truth out of the reader. Private source clips, weights, calibration logs and the machine-specific scoring harness remain outside this repository.

Run the [field build](../iOS/README.md#enable-inference) and [continuous replay](LEAD-MOVIE.md) with the pose exception off. Record complete fresh sessions with independent remounts and known vertical height. Alternate control and flexible placements and retain misses and extra triggers before matching TrackMan. Check speed and both angles by mount and club. These checks do not validate clubface contact, spin, carry or real-time phone throughput.
