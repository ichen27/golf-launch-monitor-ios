# Flight and camera experiments

## Data selection

Use UTF-8 CSV with one unique shot_key per row, activity_date_et in ISO date order, activity and reduced_accuracy. Keep complete Virtual range rows with an empty flag field or an empty JSON list. All ten continuous columns below must use the normalized_ prefix.

- ball_speed_mph, launch_angle_deg, launch_direction_deg, spin_rate_rpm, spin_axis_deg
- carry_yd, carry_side_yd, max_height_ft, hang_time_s, landing_angle_deg

Require at least three activity dates. Mixing normalized inputs and unnormalized outcomes would make calibration hard to interpret. Blank flags do not establish direct measurement. Exclude the selected club from both models. Several people may share a session and a golfer may appear on multiple dates. Holding out dates tests session transfer only. Future collections should record a consenting player code, club, environment, setup and measured versus estimated status for each field.

## Flight model

The model integrates position and velocity with explicit midpoint steps. It adds gravity to drag opposite the velocity and lift parallel to the cross product of the spin axis and velocity. The spin axis is fixed in space. Spin decays at a modeled rate of 0.04 per second. The model assumes a 45.93 g ball of radius 21.335 mm in still air at 1.184 kg/m³.

For speed U in m/s and angular speed ω in rad/s, let S = min(0.6, ωR/U). The five fitted parameters are a, b, c, d and e.

- Drag coefficient = a + bS + c / (1 + (U/28)⁶)
- Lift coefficient = dS / (1 + eS)
- Aerodynamic acceleration = ρπR²U / (2m) times the sum of negative drag coefficient times velocity and lift coefficient times (axis × velocity).

These are engineering approximations motivated by published [golf-ball aerodynamics experiments](https://www.mdpi.com/2504-3900/2/6/238). The study does not supply these particular functions or validate the fitted values. No wind, terrain, collision, bounce, roll or club impact is modeled.

For each held-out date, fit five bounded parameters to the other dates using soft L1 loss. The residual scales are 3 yd carry, 3 yd side, 4 ft height, 0.2 s hang time and 3° landing angle. The 50 ms fitting step and 10 ms evaluation step trade computation against numerical precision. The final coefficients use all rows. Pooled errors weight each observation equally.

The learned spin baseline trains an ensemble of trees on launch speed and angles for each fold, predicting back and side spin components. Compare its flight results with recorded spin and with training medians. The export saves evaluation statistics and final flight coefficients. Fold-specific spin trees are discarded. [Normalized carry](https://www.trackman.com/blog/normalization-feature-explained) tests agreement with another flight model. Outdoor validation requires real observed landings.

## Synthetic rear camera

Hold out the newest date before calibration and synthetic sampling. Perturb 20,000 joint launch samples from earlier dates. The optional broader experiment adds 20,000 independent stress examples, including uncommon combinations. These distributions do not represent golfers' frequencies.

Simulate a 1,920 by 1,080 pinhole camera at 240 fps, 3 m behind and 1 m above the launch point, aimed at the ball, with focal length 1,440 pixels. Randomize the first observation time. Project each ball center and approximate diameter, then add independent Gaussian errors to all three coordinates. A cubic ridge regression on fitted image slopes, curvature and size predicts speed, elevation and direction from either seven or eighteen frames. The seven-frame case uses a 2.5 m net. The longer case assumes open flight. Reject paths that have landed, left frame or reached the net. The camera does not receive spin or a depth measurement.

camera.json reports absolute errors in mph, degrees of elevation and degrees of direction, in that order. Each held-out launch has 32 random phase and noise draws. Attempts count draws, not independent observations. Visible is the eligible track count. The paired subset uses nominally visible tracks in both windows. Within-target counts require speed error at most 3 mph and both angle errors at most 1.5°. Use all attempts as the denominator for that rate. Repeating at 3.05 m behind and 1.03 m high probes calibration mismatch. Simulated visibility assumes perfect detection within frame.

Load camera-7.npz or camera-18.npz with numpy.load using allow_pickle=False. Call camera.predict(weights, tracks) with shape (shots, frames, 3). Coordinates are pixels right and up relative to the image center, then apparent diameter. See tests/test_research.py for an example. The camera model has no rejection logic for unusual predictions.

## Next test with video

The original camera experiment uses numerical tracks. The separate [3D vision experiment](VISION.md) now trains on rendered RGB images. For pixel-level detection, use the exported flight paths to position a sphere at exposure times in a renderer such as [Omniverse Replicator](https://docs.omniverse.nvidia.com/extensions/latest/ext_replicator.html). Vary measured lens intrinsics, exposure, readout timing, compression, lighting, nets, sky, clutter, occlusion and negative clips. Generate center, mask, visibility and motion labels. Calibrate blur with sub-frame samples. Verify first that a real detector can recover center and size on manually labeled iPhone clips. Compare real-only and synthetic-pretrained detectors on the same unseen golfers and locations. Report misses and errors separately indoors and outdoors.

## Club delivery and spin

Run `python spin_study.py private/primary.csv 2026-12-14` with a local primary-measurement export spanning multiple dates. Supply `--exclude YYYY-MM-DD` once per date to omit from the study. The date argument holds out one session day. Later dates are ignored. The command prints aggregate errors and row counts. It does not export weights or change scoring.

Use the data selection columns above and the **unprefixed** five launch and spin fields, plus `club_speed_mph`, `attack_angle_deg`, `club_path_deg`, `dynamic_loft_deg` and `face_to_path_deg`. Keep missing measurements blank. The same complete, unflagged records feed each comparison. The available counts include incomplete and flagged virtual range records.

The tree ensemble and standardized ridge regression both predict backspin and sidespin. Compare each with launch alone, launch plus club motion, and the full set with face orientation. The last set includes speed multiplied by the sine of each of two angles, dynamic loft minus attack angle and face relative to path. These features approximate glancing impact in two planes. They do not recover the exact 3D impact or the strike location.

Each error pair reports spin magnitude in rpm and shortest angular distance in degrees. This study uses reference measurements for inputs and labels, which can share estimation errors. It tests relationships within the monitor data. Before using a model in the app, test independent phone estimates on other dates and count missing readings. The phone's club tracker currently lacks dynamic loft and face-to-path measurements.
