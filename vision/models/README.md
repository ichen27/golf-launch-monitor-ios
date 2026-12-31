# Dimple models

See the [environment and export table](../../docs/ENVIRONMENTS.md) for the training sources, release checks and receipts. Simulation uses the verified coupled-7i-1 release and approved variants. Lead horizontal targets the physical 1× Main lens at 1920 × 1080 and 240 fps.

| Model | Rust implementation |
| --- | --- |
| Native 3D detector and sweeps | [Training and replay](../../rust/lead/src/venue/flight_study/movie/acquire/sweep/native.rs) |
| Regulation spin prior v2 | [Real TrackMan records only](../../rust/lead/src/impact/evaluation/prior.rs) |

Run the spin export with a fresh private destination. Keep the receipt beside the model. The last date stays out of training.

~~~sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- spin-prior "$RECORDS_CSV" "$OUT/Spin/SpinModels.json"
~~~

## Dated comparisons

The [Ultra Wide proposal model](../../rust/lead/src/venue/ultrawide.rs) remains a separate 0.5× control. Retain the original intrinsics and crop when reproducing that study.

The [vision archive](../../rust/vision/README.md) preserves the BallNet, DenseBall, PrecisionNet, Delivery, ClubNet, SpinNet, optical ranker, translation and launch correction studies. Keep their inputs, exports and reports separate from current training and app builds.
