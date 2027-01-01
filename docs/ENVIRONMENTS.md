# Dimple model environments

**Only the verified `coupled-7i-1` release and its approved motion packages may supply simulated inputs to Dimple models.** This applies to training, feature caches, tuning, selection, evaluation and app builds. Real recordings and real TrackMan data remain independent sources. A venue name, a photo of a swing or a file labeled RTX cannot establish which physics produced it.

## What is current

The [reference scene](OMNI-FULL-SCENE.md) binds the golfer, club, motion, contact, ball trajectory, venue overrides, camera and texture files. Fairway, Range, Home and Bay are four settings in this one release. [The validator](../rust/lead/src/venue/check.rs) pins each component and the exact four-motion expansion and four bag plans, including the tee-height variants. Recomputing a local checksum after changing a plan does not enroll it.

| Model | Allowed data | Build setting | Required file beside the export |
| --- | --- | --- | --- |
| [Main](NATIVE-DETECTOR.md), Behind, Trail and Lead at 1× | Checked expansion bursts and optionally checked sweep components | `DIMPLE_FLIGHT_DETECTOR` points to FlightDetector.json | flight-detector-receipt.json |
| [Lead Main native study](LEAD-MAIN.md) | Main projections of checked motion sources, real 1× windows scored separately | Offline except the [private ball tracker trial](#private-lead-field-test) | Original weights.json and training.json |
| Regulation spin estimate | Real TrackMan records only. No synthetic optical ranker | `DIMPLE_SPIN_MODEL` points to SpinModels.json | spin-receipt.json |

Run the local release check before capture. Use new output directories for training. Keep private exports and receipts together outside the source tree. Do not relabel an old model, reuse an unchecked cache or copy a model into Fixtures. Follow the linked model guides for the complete capture and evaluation steps.

```sh
lead omni-eval "$SCENES"
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- spin-prior "$RECORDS_CSV" "$OUT/Spin/SpinModels.json"
cargo test --locked --manifest-path rust/lead/Cargo.toml impact::evaluation::prior
cargo test --locked --manifest-path ci/camera/Cargo.toml models::
```

Xcode checks the source and model hash before packaging. The app rechecks the compact camera receipt against the loaded bytes. Full training records stay private. Start from trusted archives. Hashes detect mismatches and accidental substitutions. They cannot authenticate an untrusted producer. A build with no model settings can record and replay. A missing detector leaves that camera without a model reading. An explicitly requested invalid export fails the build. A marked-ball optical measurement needs its own evidence. A missing prior or an out-of-range ordinary launch can leave spin unavailable.

The [0.5× detector](LEAD-TEMPORAL.md) and its Ultra Wide source receipts are archival. Never assign that export to Main. Lead uses the verified Main detector for proposals and the native burst for measurement.

## Private Lead field test

The [field build](../iOS/README.md#enable-inference) admits one experimental parameter set for real-device evaluation. It requires `DIMPLE_PLAY_MODELS` and `DIMPLE_PLAY_TRACKER` together. Target-right 1× Main runs the Rust ball tracker on 1080p luminance. The app keeps its own 3D solver, optical or real-data spin path and flight engine. Target-left retains the existing Main detector. A failed rightward fit cannot silently switch to another detector.

This is the ball classifier from the original Main research freeze. Its reprojected scenes derive from the enrolled NativeSweep source in `coupled-7i-1`, with separate TrackMan-driven motions, camera and physics parameters. Training used 12 instantaneous Storm clips from 11 delivery groups. These research scenes remain separate from the reference release. The trial does not enroll synthetic data for general reuse, import the other learned heads or establish real-world accuracy. Preserve the production detector receipt checks.

| Pinned artifact | SHA-256 |
| --- | --- |
| Main collection | `db7647865bd7078aefec001ca46b2126857602fb01ccbd50ae27ac61347ab900` |
| Research physics | `2e825c40d1094189c11da5bc564a182474e4570090f377c273577a3a54d04f70` |
| Original weights.json | `c993d39b1c3aee351a1332d1264bc7d5f917f66bf68b12e34ea739b4f89adeeb` |
| Original training.json | `1f73e416dca3116cffee68d9a2707e8673f4a065e6e23b5c922c3730e6380fc5` |
| Ball-only LeadPlayTracker.json | `b12189ab7c8191aa38b4f4d11c8e0ab5835e3d92e692f6ea0d74cd466ced73bb` |

Staging verifies the original files and emits only the native flag and ball parameters. The app checks their digest before inference and records it with the shot. Private weights stay out of Git. Changes to these pins require provenance review and fresh comparisons. The original recording influenced camera setup and model selection. Reserve new remounted sessions for independent validation.

## Deprecated environments and exports

| Deprecated source | Disposition |
| --- | --- |
| Gravity-only four venues, earlier standalone swings, alternate impact solves and procedural full-scene pilot | Historical scene inspection only. A shared rig or matching camera names are insufficient. |
| Impact-only RTX corpus, cropped three-camera packs, old bag and continuous sequences, paired, portrait, close Trail and Strike studies | Archived weights, predictions and media. No fallback, warm start or scoring with those models. |
| Procedural optical patches, the synthetic launch v1 benchmark, mixed native sweep checkpoints, low-light augmentation and fast side-view experiments | Historical comparisons only. Do not use their scores to select new models. |
| BallNet, DenseBall, PrecisionNet, Delivery, study and shared packs, old optical spin ranker and foam translation | Deprecated for builds. No replacement is implied for older specialty modes. |

Review movies, overlays, browser previews, replay fixtures, test doubles and analytic gravity checks are never camera training data. Archived readers and numerical helpers may remain available for inspection, regression tests and assembly of the approved release. The historical staging tests exercise parsers on temporary fixtures outside Xcode.

## Evidence needed for a change

Freeze each candidate before reading held-out answers. Keep all cameras of one motion together. Record misses and controls, and report real phone outcomes separately by position. A successful render or a small reprojection error does not establish accurate speed, spin or club delivery.

The reference is one right-handed source swing. Variants share that motion. The scene plays precomputed dynamics. Its camera calibration, lighting, short contact interval and material responses still need independent measurements. A changed impact law, ball, wall, floor or flight fit needs its own review, new reference fingerprints, controlled camera and contact checks, and an explicit revision of the approved source. A candidate calibration or a TrackMan reconstruction cannot silently replace the reference.
