# Strike neural comparison

The JSON files in this directory are [study reports](../../../docs/STRIKE-NEURAL.md). The [checksums](SHA256SUMS) identify seven private model files used by the historical phone audit. In particular, the report [approach.json](approach.json) shares its name with a private model file. The digest applies to the model.

With the archived files already available locally, set `STRIKE_EXPERIMENTAL` to the directory containing `StrikeFit.json` and the `Strike/` folder. Follow the [LibTorch setup](../../../rust/vision/README.md#build-and-test) and run this from the repository root.

```sh
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib strike::network::archive::frozen_models -- --ignored --test-threads=1
```

The [Rust check](../../../rust/vision/src/strike/network/archive.rs) verifies all seven digests and compares the six neural networks against a scalar reader on fixed inputs. It does not reproduce phone measurements or establish field accuracy.
