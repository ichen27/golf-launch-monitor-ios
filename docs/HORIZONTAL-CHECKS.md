# Horizontal delivery and spin checks

**Keep the calibrated camera models.** On archived simulated close Trail readings, the calibrated model passed both spin tolerances on 113 of 177 common returns. A direct dry-impact calculation passed on five. For standard Trail, a narrower strike-location adjustment lowered average error on a small subset but yielded no additional passes. Real-phone accuracy, trigger coverage and latency remain open questions.

## Reproduce

Use stable Rust, Swift 5.9 or later and Node. On macOS, the portable Swift tests require Xcode for XCTest. Run from the repository root.

```sh
bash iOS/Tools/check-horizontal.sh
cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- horizontal-replay --paired
```

The first command runs portable unit tests and a synthetic capture smoke test. The [Rust scorer](../rust/ios-tools/src/replay.rs) builds a separate [Swift executable](../iOS/Tools/HorizontalReplay.swift) using the app’s [delivery fit](../iOS/Core/HorizontalDelivery.swift). Omit `--paired` for the archived camera comparisons alone. The scorer keeps reference spin outside Swift. The executable receives the selected club and estimated inputs, including any original launch-only spin estimate. It never loads private weights.

A **joint pass** requires at most 300 rpm absolute rate error and at most 5° absolute wrapped axis error. Mean absolute errors (MAE) use returned readings. Matched comparisons use identical rows for both methods. Coverage denominators include every strike, including no-reads. Whiffs are reported separately. These are synthetic spin diagnostics with the ball launch held fixed. They do not evaluate the launch detector.

## Standard Trail

The [original grid](../examples/impact-views/rows.json) and [repeat](../examples/impact-views/repeat-rows.json) each contain 48 strikes and four whiffs, split evenly between Driver and 7 iron. Each swing appears at nine camera settings in the grid and three in the repeat. Thus **576 view records represent 96 swings**. They are correlated observations. All 48 whiff views produced zero candidate spin readings.

The replay uses saved ball launch, club speed, attack and path when available and accepted by `StudySpin.reliable`. It tests both missing contact and the archived two-axis `pose_mm` estimate. The original spin comes from the saved launch-only prediction. Each error pair below gives rpm and degrees.

| Comparison | Matched reads / strike views | Original MAE | Candidate MAE | Joint passes before → after |
| --- | ---: | ---: | ---: | ---: |
| Grid, direct impact without offsets | 45 / 432 | 1,469 / 7.05 | 2,234 / 12.89 | 9 → 0 |
| Repeat, direct impact without offsets | 22 / 144 | 1,252 / 6.47 | 2,013 / 13.43 | 0 → 0 |
| Grid, direct impact with pose | 43 / 432 | 959 / 21.05 | 1,295 / 20.44 | 0 → 1 |
| Repeat, direct impact with pose | 15 / 144 | 1,008 / 16.47 | 1,289 / 18.05 | 0 → 0 |
| Grid, strike adjustment | 38 / 432 | 898 / 21.05 | 812 / 16.18 | 0 → 0 |
| Repeat, strike adjustment | 14 / 144 | 975 / 17.58 | 931 / 11.45 | 0 → 0 |

The adjustment adds **only the difference** between two modeled spin vectors to the existing estimate. Each vector has backspin and signed lateral components. The two fits share launch and incoming club motion. One uses both image-supported offsets. The other solves a hypothetical center strike for subtraction. Missing contact never becomes a reported center strike. Both fits must pass. The app keeps optical readings, missing spin and existing corrections unchanged.

Across the full grid, retaining the original prediction elsewhere gives 361/432 spin returns. MAE moves from 1,282 rpm and 12.96° to 1,273 rpm and 12.45°. Joint passes stay at 18/432. In the repeat, 122/144 return and MAE moves from 1,289 rpm and 10.06° to 1,284 rpm and 9.36°. Joint passes stay at 7/144.

**Limitations.** The archived 3D pose fit differs from the app’s new pre- and post-impact silhouette estimator. The archive lacks the current predicted path and attack uncertainties. This replay cannot establish coverage or improvement for the live pipeline. Both archives informed the decision to limit the adjustment. A fresh independent panel is needed.

## Close Trail and Lead

The [close Trail archive](../examples/trail-impact/trials.csv) contains 288 strikes and 24 whiffs. The replay uses only the `read_` columns for ball launch, club speed, path, face, loft and contact, plus the selected club. Attack is unknown. The calibrated estimator returns 255/288 with 164 joint passes. The general fit returns 177/288 with five joint passes and no whiff returns. On the same 177 reads, errors increase from 247 rpm and 2.67° to 806 rpm and 6.91°. Replacing the calibrated estimates only on those 177 reads would retain 51 successes on other reads and add five, for 56/288. The close camera keeps its own calibrated spin and abstentions.

Lead’s projected face and visible edge offset are proxies. A supported optical reading controls flight. Optical constraints can narrow missing delivery fields, but the optical-assisted fit cannot output an independent spin prediction. The unmarked candidate runs separately. These archives do not establish Lead accuracy. The [unit tests](../iOS/Tests/HorizontalDeliveryTests.swift) exercise partial fields, uncertainty, optical separation, opposite contacts with identical launches, perturbations and saved results.

## Numeric sensitivity

The optional paired check regenerates test seeds 122000000 through 122009999 using [the current generator](../course/contact_data.js). Each seed supplies the same delivery to two older impact laws. Swift receives ball launch, club speed, attack, path and optionally both offsets. Face and loft are withheld. The noisy run uses the [contact transfer](CONTACT-TRANSFER.md) feature order, test noise seed 7297 and independent Gaussian standard deviations of 1.6 mph, 0.9°, 0.6°, 5 mph, 1.6°, 2.1°, 5 mm and 7 mm. It reuses the same perturbations for each law. This is a regeneration with the current free-head source and runtime. Its numeric checksum differs from the historical manifest.

| Collision law | Inputs | Returns / 10,000 | Joint passes / 10,000 | Returned MAE in rpm / degrees |
| --- | --- | ---: | ---: | ---: |
| Free head | Exact, no offsets | 4,988 | 2,227 | 286 / 3.15 |
| Free head | Exact, both offsets | 9,706 | 9,706 | 6 / 0.11 |
| Free head | Noisy, no offsets | 4,727 | 1,140 | 424 / 5.23 |
| Free head | Noisy, both offsets | 6,695 | 1,275 | 460 / 8.70 |
| Range control | Exact, no offsets | 5,000 | 3,672 | 213 / 1.39 |
| Range control | Exact, both offsets | 9,593 | 5,121 | 256 / 8.07 |
| Range control | Noisy, no offsets | 4,676 | 1,423 | 373 / 4.51 |
| Range control | Noisy, both offsets | 6,498 | 1,091 | 502 / 11.10 |

The groups differ in coverage. Without offsets or face evidence, the estimator withholds driver spin. The exact-input free-head case shares substantial physics with the inverse fit. Its high pass rate reflects that shared assumption. The alternative law and perturbed inputs show why this number cannot predict camera performance.

For field validation, log every intended swing, missed trigger, rejection and accepted result. Compare independently marked impacts and measured spin on held-out days across clubs, devices, lighting and mounts. Report matched errors and joint passes per attempt for each camera, separating marked and plain balls.
