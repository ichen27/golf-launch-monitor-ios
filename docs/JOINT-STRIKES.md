# Sampling both strike coordinates

The original nine-club numeric spin study chose a heel, toe, high or low miss one direction at a time. It never produced a large offset on both axes. The optional profiles in [the shot matrix](../rust/lead/src/portrait/matrix.rs) explore that gap with the same impact solver. They change synthetic inputs only.

## Coverage

Each row uses the same 100,000 seeds beginning at 89,301,200. A lateral miss exceeds 6 mm from center and a vertical miss exceeds 4 mm. Count both signs and exclude the threshold itself.

| Design | Lateral | Vertical | Both on one shot |
| --- | ---: | ---: | ---: |
| Original five shot types | 28,576 | 28,566 | 0 |
| Centered proposals | 50,382 | 32,995 | 16,414 |
| Challenge proposals | 84,551 | 54,565 | 45,946 |

[Coverage report by club, zone and rejection reason](../examples/coverage/joint-strikes.json) · [Rust schedule and aggregation](../rust/lead/src/spin_evidence/contact/panel.rs)

These are controlled distributions. Neither estimates how often a golfer misses center. The study measures coverage. It cannot establish spin accuracy, generalization to a new day or the quality of a camera estimate.

## Reproduce

Use stable Rust and Cargo at the repository root. The comparison uses `jq` to ignore key order. No camera, renderer or private data is required.

```sh
mkdir -p private
cargo run --release --locked --manifest-path rust/lead/Cargo.toml -- \
  joint-strikes --count 100000 --seed 89301200 > private/joint-strikes.json
jq -e -s '.[0] == .[1]' examples/coverage/joint-strikes.json private/joint-strikes.json
```

Use the generator to read individual regulation strikes or save a separate synthetic dataset.

```rust
use lead::portrait::matrix::sample;
use lead::spin_evidence::contact::{joint_rows, START};

fn main() -> Result<(), String> {
    joint_rows(1000, START, "challenge", |i, shot| {
        let club = shot["club"].as_str().ok_or("missing club")?;
        let slot = shot["source_kind"].as_str().ok_or("missing slot")?;
        let foam = sample(club, slot, START + i as u64, true, Some(7.), Some("challenge"))?;
        for key in ["side", "height", "tee"] {
            assert_eq!(shot[key], foam[key]);
        }
        Ok(())
    })
}
```

The study cycles 7i, PW, Driver, 4i, 6i, 9i, 3W, 5i and 8i, once each per slot. The slots repeat full, heel, toe, high-face, low-face, full and full. Omit `strike_profile` for the historical matrix. The two opt-in modes preserve the original random draws for club delivery and material response. They mark the resulting swing as full and save the original slot as `source_kind`. Read the location from `side` (positive toward toe) and `height` (positive up), both in millimeters. Tee clearance is in meters.

Keep the same seed across comparisons and keep all its variants in one split, including foam, camera views and derived examples. Use separate, nonoverlapping seed ranges for training and evaluation. Larger runs with the same start preserve earlier rows as prefixes. The [launch benchmark](LAUNCH-BENCHMARK.md) and [paired curriculum](TRAINING-COVERAGE.md) retain their original generators and defaults.

## Geometry and limits

- Centered draws start at zero mean with standard deviations of 9 mm across and 5 mm vertically. Challenge draws start uniformly over rectangles extending beyond the face. Screening changes both proposal distributions.
- Both profiles choose the same controlled tee for each delivery. Its height allows a central strike to clear level ground by at least 2 mm, using the smaller of the two ball radii. This changes tee metadata relative to the original schedule. The numeric impact equations do not use the tee.
- For each proposed point, check the flat face in [the geometric head model](../vision/optics.frag), then sole clearance, then clearance from the hosel. Reject outside the wood ellipse or inside the rounded iron bevel. Bound the sole using the tilted wood ellipsoid or an enclosing iron box. Check distance to the shaft ray using the hosel radius and a margin for the two ball sizes.
- Redraw only the strike coordinates. Each rejected proposal increments its first failure reason. The generator raises an error after 256 unsuccessful proposals. No proposed location is accepted or discarded based on the resulting spin or distance.
- These checks apply at contact with a unit-scale wood or an iron or wedge proxy. They do not resolve the incoming arc, deformation, shaft bending, pre-impact turf motion or actual equipment geometry. Keep shanks, whiffs, thin strikes and other specialty cases in the original matrix. The effective mass and gear-effect approximations remain unchanged.
