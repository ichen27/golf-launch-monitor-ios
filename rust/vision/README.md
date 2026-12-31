# Dimple vision experiments

This crate runs the camera studies in Rust with the native LibTorch C++ runtime. Training uses event groups. Inference receives images and calibrated camera inputs. Separate scorers open labels after the prediction file has been sealed. These experiments use synthetic observations and frozen recordings. Their results establish software agreement on those inputs. Physical accuracy and suitability for a new lens require separate field tests.

## Build and test

Use stable Rust, a C++17 compiler and **LibTorch 2.10.0**. The locked Rust binding is tch 0.23.0. Set LIBTORCH to the directory containing the native include and lib directories. A Python installation is unnecessary for this crate. The complete repository check still has legacy dependencies.

The commands below assume the repository root. On x86-64 Linux use the official CPU package pinned by [CI](../../.github/workflows/checks.yml).

~~~sh
mkdir -p "$HOME/.local/dimple-libtorch"
curl -fL 'https://download.pytorch.org/libtorch/cpu/libtorch-shared-with-deps-2.10.0%2Bcpu.zip' -o "$HOME/.local/dimple-libtorch/libtorch.zip"
(cd "$HOME/.local/dimple-libtorch" && echo 'c5bf8efda9224a2d971b19d1ef6cf3ba6fee8ab53e69c49427db003d1d300496  libtorch.zip' | sha256sum --check - && unzip -q libtorch.zip)
export LIBTORCH="$HOME/.local/dimple-libtorch/libtorch"
export LD_LIBRARY_PATH="$LIBTORCH/lib:$LD_LIBRARY_PATH"
~~~

On Apple silicon use a compatible native installation. For a matching Homebrew installation run these two commands first.

~~~sh
export LIBTORCH="$(brew --prefix pytorch)"
export DYLD_LIBRARY_PATH="$LIBTORCH/lib:$DYLD_LIBRARY_PATH"
~~~

Run the public fixtures without private clips.

~~~sh
cargo test --locked -j 2 --manifest-path rust/vision/Cargo.toml -- --test-threads=1
cargo clippy --locked -j 2 --manifest-path rust/vision/Cargo.toml --all-targets -- -D warnings
~~~

## Reproduce archived comparisons

Use the library functions below on a copy of the corresponding authorized archive. Keep private recordings, model parameters and per-shot references outside Git. Write each run to a new destination. Retired standalone trainers stay disabled. The [pinned source](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cec19469e8f970729d14cfdd648ba89f1b41f364) records the older recipes and artifact layout.

| Study | Rust entry points | Evidence |
| --- | --- | --- |
| Grayscale portrait bursts | [samples::schedule](src/samples.rs), [training::reproduce_archived](src/training.rs), [detector::extract_folder](src/detector.rs) | Preserve the ordered strike and whiff schedule. Frame zero is the reference in each 16-frame window. |
| Address and ball setup | [setup::reproduce_archived](src/setup.rs), [setup::development](src/setup.rs) | Stationary patches, hard negatives and acceptance decisions |
| Seven-frame registration | [lead::zones::register](../lead/src/zones/register.rs) | Fit on training, choose the threshold on development, score test after receipt verification |
| 192 px RGB zones | [zones](src/zones.rs), [setup::zones](src/setup/zones.rs) | Call reproduce_archived, predict, then score. Preserve every camera and empty control. |
| Frozen model export | [coreml](src/coreml.rs), [coreml::zones](src/coreml/zones.rs), [coreml::shared](src/coreml/shared.rs) | Apple CPU verification on macOS with Xcode before staging the exports |

The three-view archive uses the original camera definitions. Its 192 px patches and legacy native layouts cannot validate a new 1× Lead detector. See the [current protocol](../../docs/LEAD-MAIN.md). The seven-frame comparison assumes a supplied contact window. It measures registration within that window and excludes continuous triggering.

The archive tests need FFmpeg and the specific private inputs named by the test. For example, with LEAD_RTX pointing to the frozen three-view root containing video, setup, register, ball, keys and frozen.json, run these checks. Preserve the original paths to the parent archives in the source manifest.

~~~sh
cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib zones:: -- --include-ignored --test-threads=1
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib zones:: -- --include-ignored --test-threads=1
~~~
