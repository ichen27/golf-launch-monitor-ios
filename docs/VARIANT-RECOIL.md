# Reviewing club recoil in the Omniverse training motions

The approved [full-scene release](OMNI-FULL-SCENE.md) has a recoil layer for the original seven-iron. The four expansion motions and the 52 base bag motions use a rigid follow-through. Their ball paths already include a collision calculation. At the same instant the visible club can move considerably faster than the head velocity in that calculation.

[Variant recoil](../rust/lead/src/venue/variants/recoil.rs) creates a private OpenUSD review of that difference. It reads the existing ball trajectory and the paired moving-head velocities from the verified flight file. It changes the rendered swing in a new layer. **The ball path stays fixed.** This is an animation consistency check. It cannot reduce a launch or landing error against TrackMan.

## Run a review

Use the Rust Lead CLI and native OpenUSD tools. Set `BAG` to the private base sweep package and `EXPANSION` to the four-motion package. Each contains sibling `Release` and `Variants` folders. Choose new output folders outside the source packages.

```sh
lead variant-recoil "$BAG" "$OUT/driver" --shot s00_0
lead variant-recoil "$BAG" "$OUT/bag"
lead variant-recoil "$EXPANSION" "$OUT/expansion"
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- venue::variants::recoil::
LEAD_PACKAGE="$BAG" cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib -- venue::variants::recoil:: --include-ignored
```

Open `driver/s00_0.usdc` in an OpenUSD viewer and select `/World/Impact`. Scrub around tick 324 at 240 time codes per second. The stage starts at address and stops at tick 348, 100 ms after impact. Lead, Behind and Trail show the wider swing. Keep the matching `-swing.usdc` layer and the referenced package in their relative locations. All source materials and their notices remain private.

The two approved input plans are verified with [the existing fingerprint checks](../rust/lead/src/venue/check.rs). Each output layer is marked `reviewOnly`. Nothing is written into the original packages. Keep every export outside training, evaluation and model staging. A replacement camera release would require separate approval and new evidence under [the environment policy](ENVIRONMENTS.md).

## What the checks mean

The [shared swing response](../rust/lead/src/venue/variants/response.rs) models a 78 kg golfer, a short damped shaft deflection and a 65 ms return to the commanded tempo. The variant review assumes 1 ms coupling to keep the sole clear of the mat. The original seven-iron still uses 4 ms. Neither is a measured shaft property. The ball stays 42.67 mm in diameter and each tee gap is applied once. The mat has no new turf or tee interaction model.

`Review.json` gives before and after results for each motion. Velocity vectors use metres per second in forward, right and up axes. The OpenUSD range uses forward, left and up. The checked head point is the striking patch on the club face. The target is the archive's effective free-head velocity, which ignores head rotation in its recoil calculation.

- The tangent check takes one-sided differences at 1/128 tick (32.55 microseconds), the same interval used to set the animation. Reopening must reproduce each incoming and outgoing vector within 0.005 m/s. This checks the authored constraint.
- The longer window uses 1/8 tick (0.521 ms). It includes the start of the assumed shaft response. Its average speed can differ from the instantaneous target.
- The stage must preserve all 349 ball-centre keys exactly, the source clock and face tangency within 0.001 mm. Both wrist sockets must stay within 1 mm of the hand joints. Near impact, shaft endpoint displacement must follow the grip and head within 0.001 mm and sampled head vertices must clear the mat. These are geometric checks on the stored motion.
- A seven-reading TrackMan replay remains a [separate comparison](OMNI-FULL-SCENE.md). A later engine with rotating heads would need the velocity at that same face point, including rotation, and a newly verified matching flight before the head and ball paths could be used together.
