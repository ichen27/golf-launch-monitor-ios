# Phone acquisition for sharp renders

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[vision/omni_phone.py](../vision/omni_phone.py) combines separately rendered poses into one RGB frame. It approximates a phone camera. The optical response, scan timing and noise still need independent measurements. This module does no fitting or training.

## Quickstart

Install the repository vision requirements. The optional codec pass requires ffmpeg with libx264. Run from the repository root.

```python
from dataclasses import asdict

import numpy as np

from vision.omni_phone import PhoneCamera, PhoneProfile, h264_roundtrip

profile = PhoneProfile(
    width=960, height=540, focal_px=677.2727, exposure_s=0.000999, iso=3432, samples=8
)
camera = PhoneCamera(profile, seed=17012)
manifest = dict(
    parameters=asdict(profile),
    sources=profile.sources(),
    seed=17012,
    offsets_s=camera.offsets.tolist(),
)


def render(t):
    # Stand-in for a fresh, sharp scene render at time t in seconds.
    rgb = np.full((540, 960, 3), 50, dtype=np.uint8)
    x = round(240 + 15000 * t)
    rgb[210:310, x : x + 20] = 240
    return rgb


frames = np.stack(
    [
        camera.frame(render(i / profile.fps + dt) for dt in camera.offsets)
        for i in range(4)
    ]
)
decoded = h264_roundtrip(frames, fps=profile.fps, crf=18)
assert decoded.shape == (4, 540, 960, 3)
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

The [shutter schedule](../vision/omni_exposure.py) gives the offset of each time bin from frame center. The camera applies lens remapping and optical blur in approximate linear light before accumulating each sensor row or column over its own exposure. For moving labels, keep per-offset geometry and the corresponding `camera.weights` along the scan axis. A single remapped point cannot encode a streak, occlusion or rolling-shutter displacement. Eight samples are a preview setting. Compare against 16 or 32 samples to check integration error near impact.

Run `python -m unittest discover -s tests -p test_omni_phone.py -v` for projection, rolling-shutter direction, optical response, seeded noise, profile provenance and codec checks.

## Process a folder of sharp PNGs

Use the vision environment with OpenCV, ffmpeg and ffprobe. Run the following from the repository root with a fresh output folder.

```sh
python -m vision.omni_phone private/sharp private/phone --frames 16 --crf 18
```

The input folder contains `plan.json` with a `phone` object from `asdict(profile)`, `camera.width`, `camera.height` and an integer `scene.seed`. Match the pinhole focal length to `phone.focal_px`. The pilot requires 960 × 540 at 240 fps. Render exactly one 8-bit opaque PNG per combination of output frame and sample, in the order specified by `camera.offsets`. For the default 16 frames and eight samples, filenames run from `sharp-000-00.png` through `sharp-015-07.png`. Missing or extra sharp PNGs fail validation.

- `blind.mp4` contains one H.264 High stream at 240 fps, 4:2:0 with no B frames or audio.
- `decoded.npy` contains the MP4's decoded RGB uint8 pixels with shape (16, 540, 960, 3) by default.
- `quality.json` records verified stream properties, SHA-256, mean and maximum absolute codec error in RGB code values, mean decoded RGB and exact repeated adjacent frames. These diagnose the encoding pass only.
- Optional `--answers private/ideal.json` accepts named pixel arrays such as `{"ball":[[480,270],[481,271]]}`. It writes `mapped_answers.json` with radial distortion applied. This step leaves time sampling unchanged.

Give a blind evaluator only the MP4 or its decoded array. Keep plans, answers and diagnostics private. The CLI refuses to replace existing clip outputs.
