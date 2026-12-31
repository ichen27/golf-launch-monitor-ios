# Phone acquisition for sharp renders

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[The Rust camera](../rust/lead/src/venue/omni_stage/phone.rs) combines separately rendered poses into one RGB frame. It approximates a phone camera. The optical response, scan timing and noise still need independent measurements. This module does no fitting or training.

## Quickstart

Use the Rust study camera with FFmpeg and FFprobe on `PATH`. The tests exercise an opaque PNG input, rolling shutter along either sensor axis, inverse distortion, image response and a blind H.264 movie. No source videos are needed.

```sh
cargo test --manifest-path rust/lead/Cargo.toml --locked --release --lib venue::omni_stage::phone::
```

Use a sharp pinhole camera, matching field of view and centered principal point. Disable renderer blur, lens distortion and rolling shutter to avoid applying them twice. Inputs are top-down, gamma-encoded RGB uint8. Supply actual simulation times in seconds. Process in frame order with a single seeded camera. Supply an existing clip's frame timestamps instead of nominal cadence when emulating its gaps. The codec helper handles short clips in memory at constant frame rate and returns pixels only. Keep the original timestamps separately.

## Measurements and assumptions

Fourteen private development clips from one acquisition setup yielded the following aggregate observations. Their training flag is false. Characterization used camera metadata, recorded timestamps, stream properties and a fixed luma patch only. No shot labels, model fitting, blind data or test data entered this check.

| Parameter | Evidence or assumption |
| --- | --- |
| Frame size, nominal cadence, shutter, ISO | All 14 reported 1920 × 1080, 240 fps, 0.999 ms and ISO 3432. ISO is recorded for context. It does not set a calibrated gain or noise level. |
| Focal length | Setup records gave 677.273 px at 960 × 540, equivalent to 1354.545 px at full resolution. This is an app estimate. |
| Frame timing | 6,212 consecutive within-clip intervals had a median of 4.183 ms and maximum of 16.7 ms. Frame spacing does not measure sensor readout. |
| Codec | All 14 were H.264 High, 4:2:0, zero B frames. Median bitrate was 72.8 Mbps. CRF 18 is illustrative and does not match a specific hardware encoder or bitrate. |
| Decoded temporal variation | For the first eight frames of each clip, measure native 8-bit luma in a 128 × 128 patch starting at (96, 96). Compute the RMS of consecutive differences divided by √2 per clip. Median was 0.249 code values, range 0.162–0.856. Median patch level was 201. This includes compression, denoising, lighting and motion. It cannot identify raw sensor noise. |
| Distortion and scan | Recorded zeros were treated as unknowns. The example assumes radial k1 = −0.015 and a 2.5 ms top-to-bottom scan. Use signed readout for reverse direction, axis `x` for a rotated scan and zero readout for global exposure. Verify direction against the actual camera orientation. |
| Light response | Assumed gamma 2.2, Gaussian blur σ = 0.6 output pixels, RGB multipliers (1.02, 1, 0.98). Independent Gaussian noise has linear variance `0.008² × light + 0.001²` per channel. No measured tone curve, exposure automation, Bayer sampling, temporal denoising or sharpening is implied. |

For an empirical profile, pass only development metadata to `PhoneProfile.from_observations(rows, width=960, height=540)`. Each row needs `split` set to `dev` or `private development`, `capture` containing `width`, `height`, `fps`, `exposure` in seconds and `iso`, and `calibration.focal` in half-resolution pixels. Select a single lens, crop and exposure mode upstream. The method accepts 1080p landscape inputs and 16:9 outputs. It reports the median of each acquisition field and scales the estimated focal length. Its `sources()` distinguishes measured fields from assumptions. Direct construction marks caller values as unverified. Keep original records private and follow [split checks](MEASUREMENT-SPLITS.md) before any future fitting.

## Geometry and exposure

Use `camera.map_points(xy)` on ideal pixel centers at each sharp timestamp. It applies the same normalized radial model as the image warp. Coordinates are zero based, with the top-left pixel center at (0, 0). Pixels beyond the sharp raster use replicated edges. Exclude unsupported edges from scoring. Transform contour points before computing boxes.

The [shutter schedule](../rust/lead/src/local.rs) gives the offset of each time bin from frame center. The camera applies lens remapping and optical blur in approximate linear light before accumulating each sensor row or column over its own exposure. For moving labels, keep per-offset geometry and the corresponding row or column weights along the scan axis. A single remapped point cannot encode a streak, occlusion or rolling-shutter displacement. Eight samples are a preview setting. Compare against 16 or 32 samples to check integration error near impact.

The `phone` tests also check deterministic noise and rejection of incomplete image groups.

## Process a folder of sharp PNGs

Install Rust, FFmpeg and FFprobe. Run the following from the repository root with a fresh output folder.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml -- omni-phone private/sharp private/phone --frames 16 --crf 18
```

The input folder contains `plan.json` with a `phone` object serialized from `phone::Profile`, `camera.width`, `camera.height` and an integer `scene.seed`. Match the pinhole focal length to `phone.focal_px`. The pilot requires 960 × 540 at 240 fps. Render exactly one 8-bit opaque PNG per combination of output frame and sample, in the order specified by the camera’s shutter offsets. For the default 16 frames and eight samples, filenames run from `sharp-000-00.png` through `sharp-015-07.png`. Missing or extra sharp PNGs fail validation.

- `blind.mp4` contains one H.264 High stream at 240 fps, 4:2:0 with no B frames or audio.
- `decoded.npy` contains the MP4's decoded RGB uint8 pixels with shape (16, 540, 960, 3) by default.
- `quality.json` records verified stream properties, SHA-256, mean and maximum absolute codec error in RGB code values, mean decoded RGB and exact repeated adjacent frames. These diagnose the encoding pass only.
- Optional `--answers private/ideal.json` accepts named pixel arrays such as `{"ball":[[480,270],[481,271]]}`. It writes `mapped_answers.json` with radial distortion applied. This step leaves time sampling unchanged.

Give a blind evaluator only the MP4 or its decoded array. Keep plans, answers and diagnostics private. The CLI refuses to replace existing clip outputs.
