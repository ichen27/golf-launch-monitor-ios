# Physics Lab

Open [the portable lab](../iOS/Fixtures/PhysicsLab.html) by downloading the file and opening it locally. In Dimple, go to **Shot Lab → Physics Lab**. Choose a club and a shot, pin the baseline and change one input. Side and Top show downrange distance, clearance and signed offline movement. The dot marks first landing. The axes rescale with the comparison. The charts show distances and are not to scale.

- **Delivery** takes a right-handed club speed, face, path, dynamic loft, attack and strike location. Positive strike offsets mean toe and high. The chip preset selects the sand wedge. Presets describe inputs. A wind or another setting may reverse the intended shape.
- **Body** replaces club speed with an integrated downswing. Change foot shear, trunk, shoulder and wrist torque and wrist timing. Expand **Scrub the downswing** to inspect arm and shaft positions, angular rates and work over time. The diagram uses a fixed swing plane. It cannot identify a person's anatomy, joint forces or technique from a single launch.
- **Shaft** adjusts bending, torsion and damping during that downswing. Delivery angles become reference angles. Inspect swing and impact to see the delivered values after flex and ground contact.
- **Contact** changes mass, inertia, core and cover stiffness, moisture, grass, entry depth and sole bounce. The model resolves the local strike, rotation and normal and tangential impulses. It approximates materials through compliance and dissipation. It has no measured layer geometry or player-specific fit.
- **Air** integrates gravity, spin decay, drag and lift relative to a height-dependent wind. Station pressure of zero derives pressure from elevation. Density uses temperature and water vapor. Wind points toward a bearing, with zero downrange and 90 degrees right. The coefficients are research settings.
- **Ground** models a single sloped plane with one surface. Normal restitution and limited friction determine successive bounces. An empirical first-contact loss models turf deformation. Sliding transitions to rolling with resistance and slope. There is no terrain mesh, obstacle interaction or measured soil model.

**Export test** hands off an Arc Lab JSON test through the iOS share sheet or a browser download. In [Arc Lab](https://github.com/ichen27/arc-lab) open Tests and import the file. The private shared-engine build lets you edit the original inputs, predict a reference from the delivered club, compare in Unity and save. A standalone test still replays without a model. Native game scoring, camera inference and archived sessions remain separate. The 3D replay consumes the simulated ball path. Its golfer animation is illustrative.

## Rebuild and verify

Use Node 24. From the repository root run

~~~sh
npm ci --prefix course
node course/engine/build.js
node --test course/range/range.test.js
node course/engine/generate.js 13 > /tmp/engine-events.jsonl
~~~

The browser bundle in [examples/engine](../examples/engine/engine.js) and the iOS HTML embed the same solver. Rebuild both after an engine change. The tests compare output to the source for both delivery modes. The lab has no external runtime requests in Dimple.

The [model](../course/engine/model.js) returns requested and realized settings in separate places. Preserve the input configuration for edits. Never reapply the body or turf corrections to an already delivered club. Launch uses mph, degrees and rpm. Trajectory samples hold seconds, forward and right metres, vertical clearance in metres and speed in metres per second. To project the ball in the camera frame add the two signed grade terms to clearance. First contact and apex are sample indices. Carry is radial yards to first contact, offline is signed yards there and total includes ground motion.

[Mechanics and evaluation](MECHANICS.md) covers equations, units, the assumptions behind head, shaft and ball properties and independent landing checks. [Camera rendering and evaluation](ENGINE-VIDEO.md) covers frame timing, labels, whiffs, splits, no-reads and the limits of matching phone footage. Body states, simulated labels, model estimates and launch-monitor readings are distinct sources of evidence. Reserve unseen sessions and cameras before making any accuracy claim.
