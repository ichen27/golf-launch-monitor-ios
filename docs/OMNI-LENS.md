# Match a recorded camera mode and check the output

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[The Rust lens study](../rust/lead/src/venue/omni_stage/lens.rs) uses the rear-camera settings observed in 14 private development recordings. It compares the decoded output of the [phone renderer](OMNI-PHONE.md) against image statistics from those recordings. Agreement on these summaries cannot establish physical lens calibration or swing measurement accuracy.

## Use

`lead::venue::omni_stage::lens::matched_profile(samples)` constructs the archived camera settings. Pass the resulting profile to `phone::Camera::new` with a fixed seed. Each bin exposes its offset in seconds and weights across the scan axis.

Set up projection and sharp render timestamps with this profile before generating subframes. The mode is 960 × 540 at 240 fps with 0.999 ms exposure, ISO 3432 and a setup focal estimate of 677.273 pixels. This uses half the recorded dimensions. The focal estimate implies a centered pinhole projection with square pixels. The capture metadata does not measure the principal point or independently establish focal length.

The mode disables unverified radial and scan corrections, extra Gaussian blur and color bias. Zero correction leaves these effects unmodeled. The physical lens and sensor may still exhibit them. Gamma and noise parameters remain illustrative. For a timing sensitivity check, pass an explicit signed `readout_s` and regenerate the sharp poses and labels. Keep a matching profile for each run. Use a new `PhoneProfile` for other camera modes.

Run the following from the repository root with FFmpeg on `PATH`. The first command reads only a decoded synthetic clip. The optional second command recomputes aggregates from the designated private development directory using ffmpeg. It checks each case's split before accessing shot metadata or video and filters by camera mode.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml -- omni-lens --decoded private/phone/decoded.npy
cargo run --locked --manifest-path rust/lead/Cargo.toml -- omni-lens --development private/development
cargo test --manifest-path rust/lead/Cargo.toml --locked --release --lib venue::omni_stage::lens::
```

## Reference measurements

Each input contributes a window of 16 decoded RGB frames. Reference windows start at the beginning of each recording and use area downsampling to 960 × 540. We compute a luma proxy from 8-bit RGB using coefficients 0.2126, 0.7152 and 0.0722. The values below summarize individual clips from one setup. All 14 contributed to every metric. Training was disallowed. No fitting, held-out samples, shot labels or source images enter the published measurements.

| Metric | Median | Observed range |
| --- | ---: | ---: |
| First-frame median luma in code values | 108.30 | 104.11–117.32 |
| First-frame 95th minus 5th percentile luma | 196.08 | 194.26–198.66 |
| Median 10–90% edge width in pixels | 2.515 | 2.298–2.686 |
| Median flat-tile temporal variation in code values | 0.356 | 0.315–0.811 |
| Accepted edge profiles | 983 | 880–1,159 |
| Accepted flat tiles | 350.5 | 293–373 |

The first frame contributes horizontal and vertical edge profiles sampled every fourth line. We retain isolated transitions with stable endpoints, at least 40 code values of contrast and limited reverse gradients. Linear interpolation estimates the 10% and 90% crossing locations. Orientation, material texture, motion, denoising and resampling all affect the widths. They do not measure an optical point-spread function.

Temporal variation uses 16 × 16 tiles with spatial standard deviation at most four codes in each frame, means between 16 and 235 and maximum mean drift of six codes. The per-tile value is the RMS of consecutive frame differences divided by √2. A perfectly repeated tile scores zero. This includes motion and compression effects. The measurement differs from the fixed bright patch at native resolution in [OMNI-PHONE.md](OMNI-PHONE.md).

`compare(decoded)` reports signed differences from the reference medians. It returns null when fewer than 32 eligible edges or tiles support a metric. Compare like lighting, scene content and processing before interpreting a gap. The reference range has no pass or fail meaning.

## Remaining calibration

The original zero lens and readout entries were placeholders. A repeatable radial correction requires known straight lines or a calibration target across the frame, ideally at several poses and distances with the same lens and crop. Use the [rigid edge sweep](FIELD-STUDY.md#capture-a-calibration-clip) for signed sensor timing. The observed 4.183 ms median inter-frame interval describes cadence. It does not identify the scan time. No qualifying sweep or calibration target was available in this development set.
