# Dimple offline iOS checks

These commands compare frozen impact networks with the app's Swift solver, export saved shots without labels and score every attempt in a separate reference roster. Use stable Rust and run from the repository root. The bundled measurement example is synthetic.

```sh
M=rust/ios-tools/Cargo.toml
cargo run --locked --manifest-path "$M" -- measurement-score \
  examples/measurement/roster.json examples/measurement/returns.json
cargo test --locked --manifest-path "$M" --all-features
```

For the Swift comparisons install Swift 5.9 or newer and Node 22 or newer. Linux uses the repository's portable Swift math support. macOS needs Xcode to run the separate XCTest suite in `bash iOS/Tools/check-horizontal.sh`. The Rust suite skips Swift comparisons if the compiler is unavailable. Voice file validation uses FFmpeg's `ffprobe`.

| Purpose | Command after `cargo run --locked --manifest-path "$M" --` |
| --- | --- |
| [Score attempts, optional baseline and grouping](../../docs/MEASUREMENT-SCORE.md) | `measurement-score ROSTER RETURNS [--baseline BASELINE] [--by scene]` |
| [Export blind saved measurements](../../docs/MEASUREMENT-SAVED.md) | `measurement-saved RECORDS INPUTS NEW_FILE --run TAG` |
| [Match attempts to independent references](../../docs/SHARED-VALIDATION.md) | `validate-shared RECORDS ATTEMPTS.csv [--flight] [--details]` |
| [Validate archived network structure and ID](../../docs/SHARED-IMPACT.md) | `validate-model MODEL` or `validate-iron PROFILE` |
| [Compare native model outputs](../../docs/SHARED-IMPACT.md) | `check-shared MODEL [--events N]` |
| [Reproduce camera estimates](../../docs/HORIZONTAL-CHECKS.md) | `horizontal-replay [--paired]` |
| [Compare inferred seven-iron deliveries](../../docs/IRON-REPLAY.md) | `iron-replay-score LABELS OUTPUTS NEW_FILE` |
| [Export study flight coefficients](../../docs/IOS-STUDY.md) | `export-study-flight SUMMARY NEW_FILE` |
| [List or verify spoken prompts](../../docs/DIMPLE-HANDS-FREE.md) | `voice-pack [AUDIO_FOLDER]` |

Keep model exports and individual attempts private. The reports distinguish measured fields, projections and inferred values. Agreement with a simulated reference does not establish accuracy on new phone recordings.

## Optional checks

The `archived-fixtures` feature is for reproducing earlier studies. It enables `archived-shared-replay`, `measurement-replay`, `paired-score` and `paired-spin-review` on [frozen camera panels](../../docs/PAIRED-CAMERAS.md). It also enables the test-only fixture parser used by [the archived staging tests](../../tests/archived-stage-fixtures.sh). The parser requires an isolated source root with a Fixtures folder. It refuses app projects and Xcode builds. Current camera exports follow the [active model policy](../../docs/ENVIRONMENTS.md).

For private numerical regression checks, set `LEAD_IRON_REPLAY` to the archived two-run seven-iron replay folder containing `labels.json`, both `outputs.json` and both `comparison.json` files. The tests read these files without modifying them.

The `brand` feature enables [font and SVG generation](../../iOS/README.md) in a new output folder. Set `DIMPLE_BRAND_SOURCES` to a local directory containing `Fraunces.ttf`, `Fraunces-Italic.ttf` and `BricolageGrotesque.ttf` to test generation from the variable fonts. The checks cover tabular figures, bundled character coverage, wordmark bounds and mark geometry. Regenerated files may differ byte for byte from the installed assets.
