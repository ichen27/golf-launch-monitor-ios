# Comparing Low, Level and horizontal capture with TrackMan

This schedule was designed for the earlier Low and Level framing options. For current three-position trials, use the [camera field check](CAMERA-FIELD-CHECK.md).

Start with one short pilot. The [editable checklist](../examples/validation/portrait-attempts.csv) schedules **378 regulation strikes and 66 no-contact controls** across six visits. These are planned attempts. Count successful phone and monitor pairs after collection.

```sh
mkdir -p private/portrait-field
cp -n examples/validation/portrait-attempts.csv private/portrait-field/attempts.csv
```

Keep the filled file, movies and exports private. Use an observer or a continuous time-stamped recording independent of both systems.

## Schedule

| Visits | Purpose | Strikes per visit | Controls per visit | Use |
| --- | --- | ---: | ---: | --- |
| S01 | Pilot, three blocks | 18 | 6 | Verify setup and pairing only |
| S02–S04 | Development, six blocks each | 72 | 12 | Diagnose failures and select settings |
| S05–S06 | Holdout, six blocks each | 72 | 12 | Freeze build, weights and thresholds before S05. Open results after S06 |

Each trio of blocks covers each view once with the same club order. The checklist fixes a randomized order (seed 240912). All six view permutations occur in development after the pilot. Run top to bottom. Take breaks between blocks. Use the same player, ball model, target, lighting and mat within a trio. Keep holdout players **and** venues separate from development. If only one player or venue is available, reserve the last two days anyway and describe the result as a repeat-session check. The independent [field scorer](FIELD-STUDY.md#collect-independent-references) rejects player or venue overlap.

Read `S02-B1-02-HORIZ-7I-STOCK` as visit 2, block 1, event 2, horizontal camera, stock 7-iron. PW means pitching wedge, 5I long iron, 3W fairway wood and DR driver. PARTIAL, DRAW and FADE are intentions. Record what happened, including mishits. WAGGLE is an address waggle with a stationary ball. PRACTICE is a swing clear of the ball with no contact. Check the detector was armed and log any trigger.

## Set each view

- **LOW and LEVEL** — Use [portrait setup](WHOLE-SWING-IOS.md#automatic-portrait-sessions), Regulation, Hitting zone and 1080p at 240 fps. For this right-handed comparison put the rear lens 2.50 m back, 15 cm right of the target line looking downrange, 90 cm above the mat and pointed about 12° inward. Keep the stand and heading fixed. Change pitch for the ball ring at 86% or 75% down the picture. These are [trial positions](PORTRAIT-ACCURACY.md#inward-facing-camera).
- **Before each portrait block** — Enter the measured lens height, run **Timing** for the format and record whether it succeeded. Clear the old zone, select the guide and draw a zone for one ball. Use **Mark aim** on a verified parallel floor line, near then far points 1–2 m apart. Re-mark after any movement. Choose **Capture only**, then **Start Auto**. Select the real club and enter the gap under the ball in millimeters. Wait for **Ready to swing**.
- **HORIZ** — Use the [standard Trail recorder](../iOS/README.md#play-a-swing) with frozen weights. Verify position and calibration before each block. Keep the exact setup version with the log so newer and older trials can be separated.

In S01, play back the first strike in each view. Check club visibility, frame cadence, aim, timestamps and the matching monitor export. Resolve pairing or storage problems before scaling up. Keep the pilot separate.

## Log every event

Start the row **before** the event. Keep the original ID, fill player and venue codes and enter indoor or outdoor. Record exact capture and monitor IDs independently. Leave missing IDs blank. Verify against the observer time and exported IDs. Never match by order, club or similar numbers. Keep no-triggers, unreadable clips and monitor misses. Mark an actual whiff as a control in the outcome column. Give unexpected extra triggers their own control rows with unique IDs. Separate unrun rows from attempted events.

Keep a companion private log keyed by attempt for actual observations. Fill station settings down each block and record any change.

```csv
attempt,utc_time,build,weights,device,light,setback_cm,right_cm,lens_cm,yaw_deg,pitch_deg,timing_ms,aim_reference,club,tee_mm,phone_status,club_source,observed_result,tm_carry_yd,tm_side_yd,tm_spin_axis_deg,tm_club_mph,tm_path_deg,tm_face_deg,tm_attack_deg,tm_dynamic_loft_deg,tm_strike_x_mm,tm_strike_y_mm,notes
```

Use the [original roster definitions](FIELD-STUDY.md#collect-independent-references). Record raw launch fields and independently measured spin only. Keep monitor carry separate from observed first landing. Leave missing values empty. Record units and sign conventions for each export. Retain each portrait capture folder, movie, clock and analysis together. The roster has the exact 17-column schema. Send only attempted legacy rows and corresponding `shot.json` exports to [the `field-benchmark` command](FIELD-STUDY.md#collect-independent-references). Portrait sidecars need separate replay and comparison by ID.

## Decide from the frozen results

Report captures, launch reads, usable club tracks and, where gameplay was enabled, scored shots separately over attempted strikes by view and club. Count false triggers and false launches per control. For each metric give paired count, bias, mean absolute error and 90th percentile absolute error. Compare inferred delivery separately from visible tracks. Have a reviewer blind to predictions mark visible clubhead centers before impact and flag clipped, blurred or hidden heads. Count rejected tracks. Compare view groups within blocks of matched conditions. Each phone reading pairs with its own TrackMan stroke. Different swings across views are distinct attempts. Only simultaneous recordings let you compare views on the exact same swing.
