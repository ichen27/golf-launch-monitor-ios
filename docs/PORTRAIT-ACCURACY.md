# Comparing upright ball flight and club tracking

## Using the phone

See the native guide components on a synthetic [empty mat](../examples/ios/aim-guide-empty.png) and [7-iron setup](../examples/ios/aim-guide-7-iron.png). The examples combine the framing outline and the marked floor direction for comparison. In the camera the outline clears when you set the zone.

In **Hitting zone**, start with the rear lens 90 cm above the mat and 2.5 m behind the ball. Enter the measured height. Tilt the phone until the ball sits near the small orange ring, about 86% down the preview. With a ground ball and a typical lens this is roughly 7.5° up. The faint outline suggests a right-handed stance. Check both shoes and the raised club without trying to match every joint. Choose **Level guide** for the earlier 75% position with more room below the club. Clear any existing zone before switching. The framing comparison below uses synthetic shots. Neither guide has been validated on paired phone recordings.

Follow the white arrows between the translucent blue left wall and red right wall. Before marking, the arrows show camera heading. **If the phone is right of the ball line and turned toward the player, mark the target independently.** The walls illustrate direction. They have no effect on scoring or flight.

Tap or drag anywhere on the mat to replace the outline with a zone. The directional guide starts from the center of the square, which can be empty. The actual shot uses the detected ball. The walls disappear during floor marking, then turn to match the marked direction. **Clear zone** restores the outline and removes any floor marks. The overlays never enter the recording or tracker.

**Two marks** retains the parallel setup, 48 cm toward the player's feet. It uses the projected ball position, a nearly level initial tilt and the existing height and alignment checks. The first tap hides the outline. Use **Clear marks** to start again. Original two-mark takes at 3° down still work.

Set **Mark aim** using two points 1–2 m apart on a line parallel to the intended shot. Tap the closer point first. A mat seam is usable only if the insert is aligned with the target. The displayed angle is relative to camera heading. Re-mark after moving the phone, including a turn about the vertical axis that gravity cannot detect. Run **Timing** for this camera format. The setup reports an unmeasured sweep separately. Enter the distance from the mat to the bottom of the ball in millimetres. The app remembers tee adjustments for each club while this recorder is open.

A regulation take saves a new v5 sidecar. Older v2 through v4 reviews remain readable. See the [updated clubhead localization tests](PORTRAIT-CLUB.md) for the new detector and its fallback. The **Measurement details** section shows the projection residual and a separate five-frame pre-impact trace when available. Both errors describe image fit in pixels. A smooth track can follow a shadow or the wrong object. The expanded comparison in **Clips** is a second estimate from earlier range shots for cases with unreliable club silhouettes. It cannot affect the recorded flight, score or foam simulation.

## Archived phone replay

One session had 18 reference shots, including a missing driver. The automatic replay recovered 17 shots. It inferred delivery from launch and selected club on all 17. No saved timing sweep or explicit floor marks were available. We compared the saved settings against one reconstructed floor line and a separate, frozen history model. The latter used 283 unflagged earlier range shots with partial labels. It selected shrinkage using 112 later range shots, still before the evaluation day. Both sets used simulated measurement noise. No evaluation shot was used to train either model. This session has been inspected repeatedly, so an independent day is still needed.

Values are mean absolute errors on matched readings. Landing is the mean distance between first-landing points. The **History** column keeps the original camera aim, so the two changes can be compared independently. The phone uses the original scoring model with the user's actual setup. Carry and landing for the history comparison are offline projections only.

| Metric | n | Camera aim | Floor aim | History |
|---|---:|---:|---:|---:|
| Ball speed, mph | 17 | 4.06 | 4.01 | 4.06 |
| Launch elevation, ° | 17 | 2.20 | 2.20 | 2.20 |
| Launch direction, ° | 17 | 3.53 | 1.73 | 3.53 |
| Spin, rpm | 17 | 1,212 | 1,269 | 786 |
| Spin axis, ° | 17 | 19.64 | 19.67 | 18.96 |
| Carry, yd | 17 | 8.50 | 8.46 | 10.26 |
| Lateral error, yd | 17 | 8.86 | 7.14 | 8.66 |
| Landing, yd | 17 | 13.57 | 12.29 | 14.90 |
| Club speed, mph | 14 | 4.63 | 4.40 | 3.21 |
| Dynamic loft, ° | 17 | 3.76 | 3.78 | 3.04 |
| Path, ° | 17 | 2.06 | 2.10 | 2.26 |
| Face angle, ° | 17 | 3.12 | 2.53 | 3.70 |
| Attack angle, ° | 9 | 5.95 | 6.10 | 4.98 |
| Strike across face, mm | 17 | 13.33 | 13.55 | 13.19 |
| Strike height, mm | 17 | 6.16 | 6.29 | 5.90 |

For this retrospective check the same visible insert edge was localized in the median of first frames. Its two endpoints spanned approximately 1.07 m. The reconstructed direction was 3.94° left of the camera. No fixed yaw correction is included in the app. Landing improved on 13 of 17 shots. Direction bias moved from −2.98° to −0.57°. With independently recalled club selections and a 35 mm default driver tee, landing error was 17.23 yd with camera aim and 15.98 yd with floor aim. Club settings and real tee heights need to be logged at capture. These replays use the existing camera angle. They cannot validate the lower framing in real play.

The pre-impact tracker qualified 12 of the 17 swings and none of 14 non-swing controls. On the common labeled subsets a separate club-only estimator changed speed error from 4.19 to 7.53 mph (9), path from 1.76° to 1.28° (12) and attack from 4.51° to 3.29° (4). It stays offline. The [30 fps library audit](CLUB-LIBRARY.md) tests contact timing with separate footage. Per-club averages are contextual checks only.

## Paired 3D experiment

The renderer varied lens setback from 1.5 to 3.5 m, lateral placement up to 1 m either way, height from 0.5 to 1.3 m, yaw within 35° and tee from 0 to 60 mm. Impacts are localized in advance and camera pose is known. The baseline and candidate share one detection and geometry pass. The learned correction was fit on 2,982 readable strikes from 3,000 training events, with 498 of 500 development strikes for shrinkage. The benchmark rejects overlap with those families.

| Metric | Base | Synthetic correction |
|---|---:|---:|
| Launch pass, including no-reads | 584/800 | 657/800 |
| Readable strikes | 795/800 | 795/800 |
| False launches on whiffs | 0/80 | 0/80 |
| Ball speed, mph | 2.36 | 1.77 |
| Elevation, ° | 0.96 | 0.65 |
| Direction, ° | 0.23 | 0.18 |
| Club speed, mph | 3.32 | 2.30 |
| Dynamic loft, ° | 1.29 | 1.07 |
| Path, ° | 4.00 | 2.34 |
| Face, ° | 0.88 | 0.68 |
| Attack, ° | 1.36 | 1.07 |
| Strike across face, mm | 5.96 | 5.43 |
| Strike height, mm | 3.96 | 3.92 |
| Spin, rpm | 506 | 477 |
| Axis, ° | 10.07 | 6.47 |
| Carry, yd | 8.57 | 7.65 |
| Lateral error, yd | 7.64 | 5.54 |
| Landing, yd | 12.95 | 10.55 |

A pass requires speed within 3 mph and both launch angles within 1.5°. There were 121 gains and 48 losses. The paired 95% bootstrap interval for the improvement was 6.0 to 12.25 percentage points. The club-only experiment qualified 292/800 strikes, with errors of 4.95 mph, 2.48° path and 1.56° attack. Eight whiffs had club motion. A trace alone cannot establish ball contact.

The two older portrait panels share events. The same correction changed standard passes from 793 to 795 per 1,000 (982 reads), and close-zone passes from 716 to 865 per 1,000 (999 reads). Neither produced a false launch on 100 whiffs per panel. On phone video, however, the synthetic correction increased speed error from 4.06 to 6.25 mph, carry from 8.50 to 12.55 yd, and landing from 13.57 to 17.68 yd. The iPhone build excludes it.

The unchanged [landscape benchmark](LAUNCH-BENCHMARK.md) uses different sensor geometry. The previous integrated results were 1,042/1,200 core (6 no-reads), 131/300 stress (126 no-reads), 288/300 foam (1 no-read) and 0/200 whiff false launches. These are historical control results. The new portrait panels cannot be pooled with those scores.

## Framing tradeoff

All four views use the same 240 new 3D strikes, their sensor noise and exposure draws, and 24 whiffs. Each uses the frozen scoring model with known camera geometry. Changing tilt preserves the original ±1° jitter. Raising the mount preserves height variation. These are simulations. We do not have paired phone recordings at these new angles.

| Lens height and tilt | Ground ball row | Reads | Launch passes | Pre-impact tracks | Speed error, mph | Landing error, yd |
|---|---:|---:|---:|---:|---:|---:|
| 90 cm, 3° down | 70.6% | 237 | 197 | 147 | 2.06 | 9.80 |
| 90 cm, level | 74.7% | 240 | 188 | 144 | 1.88 | 9.86 |
| 110 cm, 3° down | 76.0% | 239 | 183 | 139 | 1.94 | 9.41 |
| 90 cm, 3.7° up | ~80% | 240 | 179 | 130 | 2.07 | 10.28 |

All four rejected every whiff. Relative to the original setup, the level camera places the ball and feet lower while preserving similar club-trace coverage. A higher mount reduced mean landing error but increased club-speed and attack errors from 2.01 mph and 0.82° to 2.99 mph and 1.97°. The steep upward view lost 43 passing strikes and gained 25. It places the feet lower at a measurable cost to tracking.

Repeat these panels with `python -m vision.portrait_stations "$D" test 240 --framing level`, replacing `level` with `normal`, `high` and `lower` for the other views. Use the corresponding subdirectory and the original base weights for native inference. Each uses test event indices 2000–2239. Exclude training, development and the original test panel when scoring each view. The four framing views share families by design.

### Inward-facing camera

For the same 240 strikes and 24 whiffs, we put the camera 15 cm right of the target line, 2.5 m behind the ball and 90 cm high. We rotated it 12.1° toward the golfer, then compared a level lens with a 7.5° upward tilt. The estimator received exact camera geometry and timing windows. The two runs differed only in pitch. The guides draw over the preview and cannot alter the measured pixels.

| Setting | Ball row | Both shoes in frame | Launch passes | Pre-impact tracks | Ball speed error | Club speed error |
|---|---:|---:|---:|---:|---:|---:|
| Level guide | 74.9% | 237 | 140 | 93 | 3.09 mph | 2.41 mph |
| Low guide | 85.9% | 230 | 107 | 71 | 3.73 mph | 3.65 mph |

Both read 240 strikes and rejected every whiff. At the lower position the rear sole was 87.6% down the frame. All ten shoe clips were at the left edge. Use the level position for the more accurate of these two simulated setups. Substituting camera heading for the true target in the low view increased mean absolute launch direction error from 0.20° to 4.62°. Manual taps can have additional error.

Repeat this comparison with the same rendering command and `--framing inward-level` or `--framing inward-low`. Use the same 240 events for both.

## Reproduce privately

Use the vision environment and existing v3 private bundle described in [portrait training](PORTRAIT-TRAINING.md). Use an empty experiment folder on a machine with the renderer and Xcode. Keep the original bundle free of residual weights. Do not pass answer directories to native inference.

```sh
set -eu
D=private/upright-study
BASE=private/trail-arm/app
bash vision/portrait_native/build.sh
python -m vision.portrait_stations "$D" train 3000
python -m vision.portrait_stations "$D" dev 500
for split in train dev; do
  python -m vision.portrait_native.run "$D/$split/inputs" "$BASE" "$D/$split.jsonl"
done
python -m vision.portrait_residual "$D" "$D/train.jsonl" "$D/dev.jsonl" "$D/frozen"
cp -R "$BASE" "$D/offline"
cp "$D/frozen/PortraitResidual.bin" "$D/offline/"
python -m vision.portrait_stations "$D" test 800
python -m vision.portrait_native.run "$D/test/inputs" "$D/offline" "$D/test.jsonl"
python -m vision.portrait_benchmark --prediction "$D/test.jsonl" \
  --answers "$D/test/answers" --flight "$BASE/Flight.json" \
  --exclude-answers "$D/train/answers" --exclude-answers "$D/dev/answers" \
  --output "$D/scores.json"
python -m vision.club_approach "$D"
```

For the optional comparison, provide an earlier range CSV, one later session with timestamped strokes, and the frozen v3 zone training folder. The development date is Eastern time. Exclude suspect sessions. Missing targets are masked independently. The phone stages only the optional comparison file alongside its zone model.

```sh
python -m vision.portrait_history private/range.csv private/development.json \
  private/training/zone "$D/history" --day 2026-12-14 \
  --exclude 2026-07-11 --exclude 2026-07-12
cp -R "$BASE" "$D/review"
cp "$D/history/PortraitShadow.bin" "$D/review/"
```

Set `PORTRAIT_MODEL_DIR` to the absolute path of the review bundle. Keep all original footage, session exports, model weights and shot-level output private.

## Next field test

Use at least two new sessions. Alternate standard and lower framing in balanced blocks with short shots, irons and driver. Record the actual club, tee, lens height, timing, aim reference and independent shot order. Include waggles, practice swings and failed triggers. Count all TrackMan attempts, report coverage and paired errors by club, and annotate the clubhead independently on early frames. Freeze corrections before scoring the last day. Check spin and carry separately because model errors can cancel in the flight calculation.
