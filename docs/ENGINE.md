# Physics Lab

Open [the portable lab](../iOS/Fixtures/PhysicsLab.html) by downloading the file and opening it locally. In Dimple, go to **Shot Lab → Physics Lab**. Choose a club and a shot, pin the baseline and change one input. Side and Top show downrange distance, clearance and signed offline movement. The dot marks first landing. The axes rescale with the comparison. The charts show distances and are not to scale.

- **Delivery** takes a right-handed club speed, face, path, dynamic loft, attack and strike location. Positive strike offsets mean toe and high. The chip preset selects the sand wedge. Presets describe inputs. A wind or another setting may reverse the intended shape.
- **Body** replaces club speed with an integrated downswing. Change foot shear, trunk, shoulder and wrist torque and wrist timing. Expand **Scrub the downswing** to inspect arm and shaft positions, angular rates and work over time. The diagram uses a fixed swing plane. It cannot identify a person's anatomy, joint forces or technique from a single launch.
- **Shaft** adjusts bending, torsion and damping during that downswing. Delivery angles become reference angles. Inspect swing and impact to see the delivered values after flex and ground contact.
- **Contact** changes mass, inertia, core and cover stiffness, moisture, grass, entry depth and sole bounce. The model resolves the local strike, rotation and normal and tangential impulses. It approximates materials through compliance and dissipation. It has no measured layer geometry or player-specific fit.
- **Air** integrates gravity, spin decay, drag and lift relative to a height-dependent wind. Station pressure of zero derives pressure from elevation. Density uses temperature and water vapor. Wind points toward a bearing, with zero downrange and 90 degrees right. The coefficients are research settings.
- **Ground** models a single sloped plane with one surface. Normal restitution and limited friction determine successive bounces. An empirical first-contact loss models turf deformation. Sliding transitions to rolling with resistance and slope. The editor uses a uniform slope. Gameplay supplies mapped terrain separately. Soil properties are illustrative.

**Export test** hands off an Arc Lab JSON test through the iOS share sheet or a browser download. In [Arc Lab](https://github.com/ichen27/arc-lab) open Tests and import the file. The private shared-engine build lets you edit the original inputs, predict a reference from the delivered club, compare in Unity and save. A standalone test still replays without a model. The editor has no access to live game scores, camera input or archived sessions. The 3D replay consumes the simulated ball path. Its golfer animation is illustrative.

## Where Dimple uses the solver

| Input | Calculation | What the player sees |
| --- | --- | --- |
| A tracked regulation ball | The camera estimates speed, elevation, direction, spin and axis. [Native review](../course/engine/native.js) sends those values straight to [flight](../course/engine/flight.js). | Still-air carry, height and offline distance through first landing. |
| A tracked foam ball | [ClubImpact](../iOS/Core/FoamFlight.swift) uses an accepted pre-impact track and the foam angles to estimate face direction and loft. [Mechanics](../course/engine/mechanics.js) predicts a regulation launch at centered contact. | The original reading and simulated regulation result stay separate. An unsupported or uncertain delivery leaves the shot unscored. |
| Shot Lab sliders | The same mechanics and flight functions as Physics Lab in delivery mode. | A complete trajectory in the practice scene. |
| Range, Closest to the Pin and course play | The [game adapter](../course/physics.js) takes an existing launch and applies the selected map, wind and ball profile. | The pin challenge uses first contact. The course uses the final lie and its own rules for putts and penalties. |
| Standalone Unity practice | [GolfFlight](../Unity/Assets/GolfFlight.cs) calls the bundled game adapter with its own terrain and surface queries. | The shot camera follows a time-sampled path with exact first and last positions. |

For a controlled comparison, start with **7 Iron → Stock** in Physics Lab. In Shot Lab select the centered stock 7 iron. On a level fairway in still air with the public defaults both carry 164.8 yd and finish at 190.1 yd. A game club shortcut starts from a preset ball launch. The same club name alone does not guarantee matching inputs. Use the same five launch values, aerodynamic profile, air, ground and wind for comparisons. Agreement checks the software. It does not establish how far a real shot would travel.

The game rotates map bearings into the target frame, samples elevation relative to the tee and computes a local slope from the height field. Each bounce and ground step uses the current material. Sand shares the bunker response and tees use fairway turf. Water, out of bounds and unplayable cover stop ground travel. On maps with a trunk query, a swept segment that intersects a trunk drops to the ground at the contact point. Tree geometry, turf response and the fixed 7 g foam inversion are approximations. Decorative terrain detail does not affect the lie.

[Game records](GAME-SESSIONS.md) retain the original four-column trace in seconds and metres with the ball radius included once. New projections and strokes include an optional `engine` identifier. Old records without that field replay their saved paths and scores. The new simulation runs locally. It does not connect the phone to a server or update any trained weights.

## Rebuild and verify

Use Node 24. From the repository root run

~~~sh
npm ci --prefix course
node course/engine/build.js
npm --prefix course run range
npm --prefix course run build
node course/unity.js
npm --prefix course test
cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --update
cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --check
node course/engine/generate.js 13 > /tmp/engine-events.jsonl
~~~

The engine build writes [the browser bundle](../examples/engine/engine.js), the iOS lab page, the native JavaScriptCore adapter and the Unity text asset. The map builders package the same source for range and course play. Rebuild the [Unity player and iPhone host](../iOS/README.md#unity-graphics-in-swingscope) after changing the solver. An old player can still draw supplied paths while running obsolete physics inside Tour Range. Replacing only the web pages leaves that practice mode out of date.

The [model](../course/engine/model.js) returns requested and realized settings in separate places. Preserve the input configuration for edits. Never reapply the body or turf corrections to an already delivered club. Launch uses mph, degrees and rpm. Trajectory samples hold seconds, forward and right metres, vertical clearance in metres and speed in metres per second. To project the ball in the camera frame add the two signed grade terms to clearance. First contact and apex are sample indices. Carry is radial yards to first contact, offline is signed yards there and total includes ground motion.

[Mechanics and evaluation](MECHANICS.md) covers equations, units, the assumptions behind head, shaft and ball properties and independent landing checks. [Camera rendering and evaluation](ENGINE-VIDEO.md) covers frame timing, labels, whiffs, splits, no-reads and the limits of matching phone footage. Body states, simulated labels, model estimates and launch-monitor readings are distinct sources of evidence. Reserve unseen sessions and cameras before making any accuracy claim.
