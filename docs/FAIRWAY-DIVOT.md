# From a seven-iron strike to a resting ball

The physics pass reads the shared seven-iron rig. It solves for ball speed, elevation, direction and spin using the moving face, then follows the ball in three dimensions to the terrain and through the last bounce, skid and roll. The same rig, club and strike appear at the range, in the practice room, in the simulator and on the fictional fairway.

The output is time-sampled OpenUSD. Omniverse RTX renders the solution. Playback in Kit does not integrate forces a second time. Regenerate the export after changing the motion or the terrain. Opening the original [four venue scenes](OMNIVERSE-VENUES.md) still plays the original gravity-only control.

## Input and scope

- Use a copy of the original shared right-handed iron bundle, with the club and ball touching at tick 324 of a 240 Hz sequence. A miss, a different rig or ground contact before the ball needs its own solve.
- The default fairway has a smooth 10 mm rise centered 100 mm past the ball. Use `--rise-mm 0` to rerun with a flat lie. The 10 mm choice is an experiment, independent of any image of real turf.
- The mat scenes keep the same ball launch and share a golfer response without excavation. Small compression of the mat is unresolved. The indoor ball leaves the study after 50 ms. The stage does not simulate a net or screen rebound. The range is a camera study through the follow-through. Only the fairway has terrain-aware landing and a tracking camera.
- The source golfer, swing package, associated recordings, rendered clips and monitor rows stay in the private study. The repository includes the solvers, export pipeline, playback instructions and synthetic tests. Preserve all source and texture notices when copying a scene. No training or redistribution rights are implied.

## Reproduce

Use the [scene build prerequisites](OMNIVERSE-VENUES.md), a trusted checkout of [Arc Lab](https://github.com/ichen27/arc-lab) at revision `9087c1d` with its dependencies installed and Node 24. Supply paths to the existing four scenes, the Arc Lab root and a new output directory. The script loads JavaScript from the specified checkout and records source hashes in the result.

```sh
lead shot-physics "$SCENES" "$ARC_LAB" "$OUTPUT"
```

To compare the same stage against a monitor-supplied launch, append `--reference-spin BACK SIDE` with spin components in rpm. The optional replay reads the existing vector from Rig/shot.json. Positive sidespin means right. The main impact solve does not read this vector to calculate launch.

Open Fairway/Views.usda from the export, select Behind, Trail, Lead, Detail or Follow and use the authored timeline. All the samples and the cameras live in the scene. The actor remains at the finish after its animation ends. Inspect physics.json for the strike, body response, comparison lie, cut, energy budget, ball path and per-contact velocities. level.json contains the same solve over a level fairway. The optional reference.json separates the measured-launch version on both surfaces. OpenUSD is in metres with X forward, Y left and Z up. The path array records displacements in forward, **right**, up order from the address ball center.

For rendering, use the approved coupled release as OUTPUT. A new solve is a comparison candidate and cannot substitute for the pinned release. Copy the private release and the Rust executable to the RTX host. Start the [Kit service](DIMPLE-CAPTURE.md) and set KIT_PORT to its loopback port. Use fresh capture folders.

```sh
lead omni-swing-capture "$OUTPUT" "$FRAMES/divot" --venues Fairway --views Behind Trail Lead Detail --detail --kit-port "$KIT_PORT"
lead omni-swing-capture "$OUTPUT" "$FRAMES/flight" --venues Fairway --views Follow --kit-port "$KIT_PORT"
lead omni-swing-capture "$OUTPUT" "$FRAMES/mats" --venues Range Home Bay --kit-port "$KIT_PORT"
```

Use `--check-only` in place of `--kit-port "$KIT_PORT"` to verify inputs and clocks without a GPU. To separate submission and readback, first use `--prepare` with a batch directory as the destination, run the requests in Kit, then use `--from BATCH` with identical selections and a fresh frame directory. Return the three complete frame folders and manifests. Use the local Rust encoder with FFmpeg to produce the review and individual views in a new directory. See the [full-shot review](OMNI-FULL-SCENE.md) for fonts and optional replay modes.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- physics-review "$OUTPUT" "$FRAMES" "$MOVIES"
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::
export ARC_LAB_CHECKOUT="$ARC_LAB" SHOT_BUNDLE="$OUTPUT"
node --test tests/arc_trajectory.test.mjs
```

The review edits together a normal-speed swing, contact replay and a fresh look at flight from impact. The contact edit uses 1/64 speed from ticks 322 to 329, 1/8 speed to 356, then real time. These are sub-tick samples of a model driven by a 240 Hz animation. Live camera capture at 1,920 fps would supply additional independent information.

## Mechanics and limits

**Golfer and club.** The animation prescribes the original backswing, release, joint axes and grip. A 78 kg reference mass and approximate segment fractions estimate inertia along that motion from joint velocities. The [body segment literature](https://doi.org/10.1016/j.gaitpost.2011.03.004) motivates the use of segment masses and cautions against treating them as subject-specific. A projected reaction slows phase as load reaches the golfer. The shaft tip has one damped displacement mode, with its axial component passed to the handle and shoulder girdle. The 4 ms coupling and 65 ms recovery constants are assumptions. One-sided contact velocities constrain the interpolation around the impulse. This is a reduced model. The recorded joints do not identify muscle forces, individual torques, grip pressure or ground reaction forces. The prescribed drive does work during recovery.

**Impact.** The ball center must be tangent within 0.1 mm and inside the face. [Arc Lab impact](https://github.com/ichen27/arc-lab/blob/9087c1d/src/impact.js) uses the normal and tangential impulses, reduced off-center mass, spin and empirical gear terms. The recoil budget uses a 266 g head and a uniform 45.93 g ball with radius 21.335 mm. It checks linear momentum, nonnegative remaining energy and the split between translation, rotation, recoil and residual loss. That bookkeeping concerns the ball and free head at collision only. It does not identify losses inside the ball, prove energy conservation of the whole golfer or resolve sub-millisecond compression. [Cross and Dewhurst](https://digitalcommons.uri.edu/mcise_facpubs/166/) discuss the sensitivity of spin to tangential contact. [Caldwell and McPhee](https://link.springer.com/article/10.1007/s12283-024-00456-6) compare continuous and impulse models.

**Turf.** The solver samples blade and rim edges every 25 µs on a 2.5 mm field. It yields after 0.65 mm of compression and counts only new volume. The default effective resistance is 120 kPa and bulk density is 1,150 kg/m³. Up to 12% of cutting work launches fragments. The work and its mean application time feed back into the swing until successive estimates differ by under 0.01 J and 0.05 ms. Cutting follows launch, so this loss belongs to the club. The model includes drag, gravity, rebound, friction and a resting threshold for clods. Surface grain, tumbling shapes and grass caps are visual details. The continuous soil, root structure and material effects of moisture are unmeasured. The flat diagnostic in physics.json uses recoil before the turf impulse. Bake a separate zero-rise package for a converged flat case.

**Flight.** [Arc Lab flight](https://github.com/ichen27/arc-lab/blob/9087c1d/src/physics.js) uses spin-dependent lift, drag, gravity, exponential spin decay and air-relative velocity. This pass fixes air density at 1.184 kg/m³ and wind at zero. The launch axis stays fixed. [Aerodynamic experiments on 13 ball models](https://www.mdpi.com/2504-3900/2/6/238) show why coefficients vary with speed, spin and ball. The specific engineering functions used here were not measured on the study ball.

**Landing.** A sphere meets the local tangent of the continuous height function used to generate the fairway. The solver uses the first descending intersection before a level-ground landing. It rejects unsupported terrain. It rotates velocity and spin into that tangent and calls [Arc Lab rebound](https://github.com/ichen27/arc-lab/blob/9087c1d/packages/physics/ground.js) at each contact. Subsequent short hops are ballistic. Sliding uses slip-limited friction and rolling includes slope gravity and the surface resistance. Green, fairway, rough and bunker are separate presets. Collar and fringe approximate fairway. Small differences are possible between the continuous height and the triangles visible in RTX. The [first-bounce experiments](https://link.springer.com/article/10.1007/s12283-023-00442-4) provide a comparison target. They do not establish a calibrated stopping distance on this scene.

## Evidence needed before training

An energy residual or a matching carry can hide errors in spin and launch. Check impact with synchronized measured delivery and a known ball and club. Evaluate air forces with supplied launch against observed outdoor landings. Check turf entry, divot size, first bounce and distance to rest separately on known surfaces. Keep golfers and sessions disjoint and follow the [measurement standard](MEASUREMENT-STANDARD.md). Treat indoor carry figures as monitor estimates. Do not use the simulated labels as independent evidence of real camera accuracy.
