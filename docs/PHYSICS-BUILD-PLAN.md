# Building the shared golf physics engine

The first question is whether a better account of head rotation predicts a better shot. We can test that today with the same club delivery, two collision calculations and one flight solver. The next question is whether a phone can recover enough of that delivery to help a golfer. Those require separate experiments.

**Current status** • The [range control](../course/range/impact.js) stays in place. The [free head model](../course/range/freeHead.js) is an offline challenger for right-handed driver and seven-iron shots. Arc Lab can replay both paths. [Contact transfer](CONTACT-TRANSFER.md) adds separate training and evaluation splits. The iPhone estimator, scores and saved sessions remain unchanged.

## Run the first experiment

Use Node 22 or newer in the repository root. These commands use built-in modules only. Use a new directory for each run.

```sh
mkdir -p private
node course/contact_study.js --out private/contact-demo
node --test course/range/range.test.js
```

Start with the [high toe driver](../examples/arc-lab/contact/replay-006.json). Download the raw JSON and import it in [Arc Lab](https://github.com/ichen27/arc-lab). **Blue** is the pinned control. **Lime** is the free head calculation. Both use a 106 mph club, +3° attack, 15° dynamic loft, square face, straight path and a strike 12 mm toward the toe and 7 mm up. Compare the [center strike](../examples/arc-lab/contact/replay-001.json) and [heel strike](../examples/arc-lab/contact/replay-002.json). Inspect start line and spin axis before looking at the landing. Editing delivery invokes Arc Lab's standard solver. Reopen the original to restore the experiment.

The [synthetic panel](../examples/arc-lab/contact/manifest.json) includes center, heel, toe, high, low, high toe and low heel for each club. The [stage records](../examples/arc-lab/contact/rows.json) include delivery, both launches, the incoming head state, impulse, outgoing head and ball states, and conservation checks. Each replay holds both time series, apex and first landing. The manifest records model assumptions, runtime and SHA-256 hashes for code and outputs. Copy the manifest along with the records.

## One shot from measurement to replay

| Boundary | What goes in | What comes out and who uses it |
|---|---|---|
| Capture and tracking | Dimple video, camera calibration, ball type, clock and quality flags | Observations with uncertainty, missing fields and reasons. Preserve every attempt. |
| Golfer and equipment | Measured grip trajectory or a simulated golfer plus shaft, grip and head measurements | Head pose, center velocity, angular velocity, face contact location and time. Allow measured delivery to enter directly here. |
| Collision | Incoming rigid states, local face geometry, strike, lie and material response | Impulse, outgoing velocities and rotation, energy accounting and contact order. The first comparison starts here. |
| Flight | Separation state, wind field, atmosphere and ball properties | Position, velocity and spin histories through first ground contact. A measured launch can enter here without duplicating impact. |
| Surface | Incoming state, local slope, grass and firmness | Bounce events, skid, roll and resting lie. Separate first landing from total distance. |
| Evaluation and display | Versioned inputs, predictions, reference labels and uncertainty | Offline scores, immutable replay, editable copy and the original comparison in Arc Lab. Unity draws the sampled timeline. |

Use SI inside solvers. The world frame is forward, left, up. Positive user-facing face, path, launch direction and spin tilt point right. Convert axial vectors before changing handedness. The current contact record stores three basis vectors in world coordinates. Each velocity, arm and impulse is expressed along face normal, left and up the face. Angular rates are rad/s. Balance fields use joules, kg m/s, kg m²/s and m/s for energy, linear momentum error, angular momentum error and normal restitution error, respectively.

For [test-v1](ARC-LAB.md) a sample is seconds since launch, meters forward, right and above the range, then m/s. Keep earlier swing time relative to first contact separately. Future records should attach event uncertainty, units, equipment version, parameter source, solver version and random seed at each stage. Label values as measured, inferred, assumed or simulated. Renderers may interpolate positions. They must preserve the trajectory, timing and ball scale.

## What the challenger changes

Both models assume a 45.93 g uniform ball, 42.67 mm diameter, normal restitution 0.8, tangential slip reduction 0.78 and friction limit 0.23. Both use the same public Dimple flight coefficients, still air and a flat fairway.

The control reduces the effective mass for off-center contact and applies empirical spin adjustments. The challenger solves a coupled impulse at the point of contact. It adds the head's rotational velocity at that point, solves for normal rebound and tangential slip reduction, limits tangential impulse by friction, then applies opposite impulses to both bodies. The moment of each impulse changes its body's angular velocity. A free head can turn away from an off-center strike, losing ball speed and changing spin. Friction here is a bounded approximation. It does not resolve the time history of sticking and sliding.

| Assumed head | Mass (kg) | Center depth (m) | Principal moments about normal, left and up (kg m²) |
|---|---:|---:|---|
| Driver | 0.203 | 0.040 | 0.00032, 0.00029, 0.00045 |
| 7 iron | 0.266 | 0.008 | 0.00027, 0.00009, 0.00025 |

These are engineering assumptions. The comparison sets incoming head rotation to zero. The solver also accepts a measured local angular velocity. It assumes a stationary ball, aligned principal axes and a planar patch, with no hosel, sole or shaft force. The [shaft constraint study](https://www.mdpi.com/2504-3900/2/6/245) motivates a separate test of those omitted forces. A good conservation check alone cannot validate equipment assumptions.

## Score a private development session

```sh
node course/contact_study.js --trackman private/trackman.json --out private/contact-day-01
```

Supply a local JSON object with a `strokes` array. The [adapter](../course/range/contactStudy.js) reads `club` (Driver or 7Iron) and only the right-handed `measurement` object tagged Measurement. Keep raw and derived records private.

* Delivery uses clubSpeed in m/s, dynamicLoft, attackAngle, clubPath and faceAngle in degrees, and impactOffset and impactHeight in meters. Assume positive toe and high. Verify the [strike convention](https://support.trackmangolf.com/hc/en-us/articles/39724554752155-Parameters-Impact-Offset-Tee-to-Green) with marked strikes on the equipment in use. Treat geometric center velocity as a proxy for center of mass velocity. [TrackMan's face orientation is local](https://www.trackman.com/blog/club-data-definitions), so adding driver bulge and roll again would duplicate that correction.
* Labels use ballSpeed in m/s, launchAngle, launchDirection and spinAxis in degrees, and spinRate in rpm. Neither model sees these. Optional carry and carrySide in meters define a virtual landing point. Its distance from each predicted landing also depends on flight assumptions.
* Inspect every attempt in rows.json. Missing inputs, other clubs and out-of-range strikes get reasons. Neither fill missing values from labels nor clamp impacts onto the face. The common domain includes the control's elliptical strike limit. Arc Lab omits the editable delivery if its narrower controls cannot represent it.
* Read manifest.json by club. Report counts, mean absolute error, mean signed error (prediction minus reference) and number improved. Direction and axis errors wrap at ±180°. Missing landings reduce only the landing denominator. The additional centered-speed check moves the strike to the center while freezing everything else. It probes sensitivity after the comparison and cannot establish the cause of a speed error.

## Build sequence and decision gates

| Order | Implement or reuse | Evidence required to advance |
|---|---|---|
| 1 · Replay and contact | **Available.** Keep the read-only [Dimple export](ARC-LAB.md), joint strike sampling, rigid control, free head experiment and saved Arc Lab comparisons. | Run [analytic, symmetry, conservation and leakage tests](../course/range/contact.test.js). Compare identical deliveries by club. Freeze this control before fitting anything. |
| 2 · Measure the head and ball | Weigh each head. Locate its center relative to the strike grid. Measure inertia, face curvature, incoming rotation and strike with independent markers. Fit speed-dependent rebound and friction from dry, wet and grass-contaminated strikes. Compare free, shaft-constrained and compliant contact on identical inputs. | Hold out equipment and whole sessions. Check outgoing head rotation alongside ball speed, launch, direction, spin and axis. Separate center bias from additional loss at distance from center. Add wedges, thin, topped and hosel cases only with labels. |
| 3 · Training and camera evaluation | Extend [joint strikes](../vision/joint_strikes.py) into matched event families. Sample equipment, delivery, strike, atmosphere, lie and cameras. Persist stage records and render several camera views per physical event. Train a quality-aware spin and axis estimator with the same data budget as the control. | Follow the [launch benchmark](LAUNCH-BENCHMARK.md). Test both independent physics and held-out phone days. Report no-reads, tail errors and calibration. Keep uncertain foam shots unscored. |
| 4 · Air and ground | Run in parallel with 2–3. Keep [flight](../course/physics.js). Compare drag, lift and spin decay against [measured flight](https://www.mdpi.com/2504-3900/2/6/238). Add density from station pressure, temperature and humidity, with altitude fallback. Evaluate relative airspeed using wind at ball height. Couple terrain normals to signed bounce, skid and roll. | Start from measured launch. Check vacuum and mirrored curves. Halve integration steps twice. Validate apex, hang, surveyed landing, rebound and rest by surface. Compare punch and high shots under measured wind profiles. Keep virtual carry separate. |
| 5 · Shaft and body | Extend the [prescribed grip study](GRIP-STUDY.md) to two bending planes and twist with measured frequency and damping. Compare a beam model offline. Pilot MuJoCo for feet, joints, pelvis, trunk and arms. Use OpenSim for independent inverse-dynamics checks. | Validate grip-to-head motion on withheld swings before inferring golfer contributions. Use force plates, synchronized body and club motion and grip loads. Track joint power as torque dotted with angular velocity, work over time and hand forces. A spine turn alone cannot determine club speed. |
| 6 · Equipment detail | Represent titanium, steel and carbon construction through measured mass distribution, stiffness and rebound. Model core, mantle and cover separately only where controlled impact residuals demand it. Include shaft loading, moisture, groove condition, sole bounce and soil response. | Compare dry and wet strikes by cover and loft. Use high-rate material tests before layered finite elements. Resolve whether turf contact precedes ball separation. Reduce validated responses to fast tables and count energy loss once. |
| 7 · Ship individually | Promote fast implementations one stage at a time. Run them beside existing Dimple predictions with scores frozen. Reuse the same versioned calculation in Arc Lab edits. Keep Unity a viewer. Build public lessons from cleared synthetic examples. | Check replay parity, device latency, thermal behavior, offline capture, rollback and old histories. Verify public lessons cannot reach private imports or identifiers. Release only supported conditions. |

## How a model earns a place

1. **Split before rendering.** Keep all camera views, rerenders and perturbations of one event together. Hold out real golfers, days and equipment. Preserve benchmark seeds. Give inference only observations available on the phone. Keep simulated truth, reference readings and fitted answers separate.
2. **Try to falsify the improvement.** Train with one contact law and evaluate with an independently parameterized solver, then swap. Compare on the same real attempts. Running the same equations twice tests portability. Training and scoring on a single simulator can reward its mistakes.
3. **Predeclare the next decision.** For the next contact run use per-club ball-speed absolute error as the primary endpoint, with spin, direction, launch, axis, coverage and 90th-percentile errors as safeguards. Compare paired differences and uncertainty across independent sessions. If uncertainty spans material harm, keep the control. No claim of phone accuracy follows from monitor-supplied inputs.
4. **Separate numerical tolerances from real-world gains.** Proposed checks for equivalent implementations are the same event order, first landing within 1 cm and event times within 1 ms. Investigate convergence shifts over 0.1 yd at landing or 0.1° at launch on smooth fixtures. Establish field tolerances from measurement repeatability before opening the held-out labels.
