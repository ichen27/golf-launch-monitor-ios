# Dimple mechanics experiments

Use the same [mechanics](../course/engine/mechanics.js) and [flight](../course/engine/flight.js) functions to compare a delivered club, a torque-driven swing and a measured launch. The model covers right-handed shots with a stationary regulation ball. All body, material and equipment parameters are illustrative. A conserved impulse or a plausible flight establishes a numerical check only. Calibration requires independent data for each stage.

## Try a shot

Run from the repository root with Node 24.

~~~sh
node --input-type=module <<'JS'
import { preset, solve } from "./course/engine/model.js";
import { swingTrace } from "./course/engine/mechanics.js";
const {delivery,settings} = preset("7 Iron","Toe");
for (const variant of [{}, {body:1}, {body:1,shaftHz:5}, {depth:8,bounce:12,moisture:70}]) {
  const shot = solve({delivery,settings:{...settings,...variant}});
  console.log(variant, shot.delivery, shot.launch, shot.carry, shot.offline);
}
console.log(swingTrace(delivery,{shaftHz:5}).samples.at(-1));
JS
node --test course/engine/mechanics.test.js course/range/contact.test.js
~~~

The exported `controls` array gives names, units, bounds, increments and defaults. `diagnosticLabels` describes the numeric output. Call `mechanics(delivery, options)` with mechanics controls only. For combined weather and equipment settings call `solve({delivery,settings})`.

| Input | Meaning |
| --- | --- |
| club | Dimple or Arc Lab name, such as `7 iron`, `7 Iron`, `SW` or `Sand wedge` |
| clubSpeed | mph before turf contact in direct mode |
| dynamicLoft, attack | degrees above horizontal, positive up |
| face, path | degrees from target, positive right |
| side, height | mm from face center, positive toe and high |
| chip | optional sand wedge short-swing preset |

The output preserves the delivered center angles separately from the local strike patch. Launch uses mph, degrees and rpm. Offline is positive to the right. The engine rejects nonfinite controls, impossible delivery values, separating contact and shots stopped in turf. The editor may impose narrower bounds.

## What drives each stage

1. **Delivery.** Direct mode (`body:0`) takes the entered club speed and angles and assumes zero incoming head rotation. It bypasses the body and shaft. With `body:1`, the [downswing](../course/engine/downswing.js) computes speed from forces and moments. The speed field remains validated but has no influence. The supplied angles define a nominal setup to which the model adds path, attack, lead, droop and twist corrections. The chip preset shortens the motion, scales active torque to 61% and shortens pulse timing to 79%.
2. **Body and shaft.** Opposed foot forces act across an assumed 0.39 m stance. Their couple drives the pelvis. Timed joint moments with passive stiffness and damping act in equal and opposite pairs between pelvis, trunk, arms and grip. The moving grip and distributed shaft share a coupled mass matrix with gravity and velocity-dependent terms. A spring and damper connect the grip and club. Two additional driven modes approximate lateral droop and twist without feedback to the primary motion. The plane is fixed at 60°. The solver assumes the ball lies at the downward shaft crossing. A fourth-order Runge–Kutta integrator uses 0.5 ms steps and bisects the final step to locate contact.
3. **Sole and face.** Entry depth, sole width, grass and bounce determine cutting work and upward deflection before impact. The residual energy determines club speed. A separate moisture and grass term attenuates grip and friction according to a club-category drainage factor. This is a mean resistance approximation. It cannot resolve a divot, individual grooves or the water film.
4. **Compression.** Four series compliances represent core, mantle, cover and face. Effective normal mass includes off-center leverage. A damped equivalent spring with speed-dependent core loss gives peak compression, separation time and rebound. Deflections share the same load. The component values are assumed effective stiffnesses. They do not identify polymer chemistry or a manufacturer's design.
5. **Impact.** The [free-head solver](../course/range/freeHead.js) applies an impulse at a displaced contact point and updates the ball and head velocities and spins. The friction limit bounds the tangential impulse. The shaft sets initial conditions and is decoupled during the short collision. Wood faces use assumed bulge and roll radii of 310 and 330 mm. The code scales moments from either the driver or seven-iron prior by head mass and the inertia control. It checks energy loss and linear and angular momentum residuals.
6. **Flight.** The [shared model](../course/engine/model.js) hands the five launch metrics to the atmosphere, flight, first-contact and roll solver. Its first ground contact supplies the carry comparison.

For a motion trace, `swingTrace(delivery, options, stepSeconds)` always simulates the downswing. Samples hold time in seconds from the top, angles and rates in radians and radians per second ordered pelvis, trunk, arms, grip and shaft. Grip and head coordinates are forward and downward metres in the swing plane relative to the shoulder pivot. Lead, droop and twist are radians. The work residual checks in-plane kinetic and gravitational energy change against net work, including passive torques. These reduced coordinates cannot reconstruct an individual golfer, a full-body skeleton or a calibrated camera image.

## Evaluate a private virtual-range session

~~~sh
node course/engine/evaluate.js private/later-session.json
node course/engine/calibrate.js private/history.csv 2026-12-14 private/later-session.json
~~~

The first command reads a TrackMan `VIRTUAL_RANGE` JSON export containing `strokes` with measurement IDs. The second invokes the Rust `lead calibration-csv` reader and uses Cargo when a prebuilt binary is unavailable. Both print aggregates to standard output. Keep exports, reports and fitted values private. No fitting or file writes occur in the evaluation command.

The [evaluation adapter](../course/engine/evaluate.js) reads right-handed unflagged measurements. It converts speeds from m/s to mph and strike coordinates from metres to mm. See [the strike convention](PHYSICS-BUILD-PLAN.md#score-a-private-development-session). TrackMan supplies local face orientation. `centerFromLocal` undoes curvature before the engine applies it at impact. Verify offset signs with marked contacts on each setup.

The paired table uses the same complete, supported deliveries in the Arc Lab editor domain for every comparison.

| Report key | Information provided |
| --- | --- |
| delivery | Measured club, delivery and strike only, through impact and flight |
| monitorSpin | Same predicted speed and angles with measured spin rate and axis |
| monitorLaunch | Measured ball speed, launch angle, direction, spin rate and axis through flight |
| Reference for all three | Reported carry and carry side, used only in scoring |

`allMonitorLaunch` counts all usable measured launches with a landing, including those lacking a club delivery. `excluded` lists the first reason each shot missed the paired table. The forward reference coordinate is the positive square root of squared radial carry minus squared side distance. Landing miss measures two-dimensional distance to first contact in yards. Bias is prediction minus reference. P90 uses linear interpolation. The reported virtual landing depends on the monitor's own flight assumptions. These comparisons cannot establish iPhone tracking accuracy, measured ground truth or the accuracy of the body model.

## Private drag and lift experiment

[Calibration](../course/engine/calibrate.js) uses earlier right-handed, unflagged virtual-range rows with complete launch and landing fields. Other activities and normalized columns are excluded. Missing delivery does not disqualify a measured launch. Append `--complete-delivery` to restrict training to supported clubs with all seven delivery fields inside the shared editor domain. The evaluation subset is unchanged. The cutoff is an Eastern calendar date. The script checks unique IDs, requires at least three training dates, fits on dates strictly before the cutoff, then opens the later session and rejects overlapping dates.

The optimizer fits two global percentages relative to baseline drag and lift using a robust loss on the landing vector. It takes at most six Gauss–Newton updates with an 8 yd Huber threshold, 0.25 percentage point forward differences and 75–125% bounds. It resolves coupled adjustments at the bounds. Compare the default and candidate on identical shots, including P90, signed carry bias and the delivery-only case. A bound hit calls for investigation of the force model. Flat terrain, still air, default atmosphere and pooled ball types may confound either coefficient. The script leaves all defaults unchanged. Use another untouched session before accepting an adjustment seen during development.

## Review rendered clips offline

After [rendering and running native replay](ENGINE-VIDEO.md), build an index from the same complete events file used for rendering. Keep the result in the private evaluation directory. The page embeds labels and must stay outside the input given to a model.

~~~sh
node course/engine/review.js private/engine-events.jsonl private/engine-videos
~~~

Extract the complete folder before opening `index.html` in Chrome. It loads relative MP4 files with no server. Choose a split, club and clip. **Impact** selects the frame interval containing the synthetic contact. The step buttons seek within the recorded timestamp intervals on the 60,000 Hz video clock. Displayed time refers to the frame start. Browser decoders can skip frames during playback.

The table compares the simulator with the native detector and names the source of spin. **No read** means a replay returned without a launch. **Unscored** means a prediction file is missing. The separate scorer checks for a complete prediction set. **Save Arc Lab JSON** exports the original event settings, delivered club, launch and frozen path even after a no-read. Whiffs and short impact-only fixtures have no full flight to export. The script refuses to overwrite an existing index.
