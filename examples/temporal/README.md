# Temporal launch study

The [checksums](SHA256SUMS) cover the four [release downloads](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/temporal-launch-v1). The [frozen manifest](frozen.json) separately identifies the 22 individual checkpoints and six source files used for the original comparison. The source hashes match [revision 542dfc5](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/542dfc5dfa0e639849f9102c1b913274577bf4de/vision).

Use the [Rust replay instructions](../../docs/TEMPORAL.md) to evaluate the archived predictions or checkpoints. The [Rust implementation](../../rust/vision/src/trajectory/temporal.rs) records its own source hashes for new runs. Keep the original manifest intact when comparing against the archived results.
