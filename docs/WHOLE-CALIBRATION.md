# Independently measuring aim and readout

Dimple's whole-swing calibration uses a measured set of marks on the ground and a separate light with a known optical frequency. No launch, spin, landing, simulated swing or prior shot result enters a physical fit. A frame period measures the time between successive frames. The scan duration measures the time between the first and last sensor rows and can differ.

## Capture two calibration takes

Use the Dimple [full-swing recorder](WHOLE-SWING-IOS.md) in the same camera mode as the shots. Keep the lens, mounting position, focal setting and framing fixed throughout. Recalibrate after moving the camera or changing capture format. Use separate calibration files for portrait and landscape.

1. Establish the intended target line with a tape or taut string. Set the origin directly below the resting ball center. On a flat floor mark X along the shot direction and Y to the right looking downrange. Measure in meters. Distribute at least six visible noncollinear marks on both sides of the ball. Set aside two more marks along a separately measured target line, at least 0.5 m apart, for validation. A mat edge is useful only when its direction has been verified against that line.
2. Film the stationary marks. Save the take's original `capture.json` and `swing.mov` together under `private/board/`. Place a diffuse, uniformly illuminated panel in front of the camera so that it fills the frame from top to bottom and side to side. Retain the same camera settings. Use a dedicated sinusoidally modulated source whose optical frequency has been measured separately, such as a 317 Hz LED panel checked with a photodiode and frequency counter. The source must have a common phase across the panel. A scanning monitor or room lights of unknown frequency cannot provide that reference.
3. Record a second stationary take with several seconds of steady brightness modulation away from clipped whites or blacks. Save the two files under `private/lamp/`. Automatic exposure changes can spoil the phase fit. Use a fresh pair to verify repeatability before evaluating any swing. If there is no verified source, leave the timing uncalibrated.
4. Remove the board and panel before taking swings. Check for camera movement by repeating the board capture afterward. Keep a separate record of the lens height and origin distances. Compare these measurements to the recovered `eyeMeters`.

## Run locally

Build the Rust Lead tools from the repository root. Install FFmpeg on your executable search path for video decoding. Extract a displayed image of the marks, here using frame 240, counted from zero.

```sh
umask 077
cargo build --manifest-path rust/lead/Cargo.toml --release --locked
lead="${CARGO_TARGET_DIR:-rust/lead/target}/release/lead"
"$lead" whole-calibration still private/board 240 private/marks.png
```

Read displayed pixel centers from the extracted full-size image. The top left pixel is (0, 0). Save `private/setup.json` with entries of the form [X meters, Y meters, x pixels, y pixels]. These coordinates are an illustrative layout. Replace all dimensions, clicks and the frequency with actual readings. `firstFrame` selects the first frame of a stable interval in the lamp movie. Folder paths are relative to the setup file.

```json
{
  "board": "board", "lamp": "lamp",
  "frequencyHz": 317, "firstFrame": 240,
  "marks": [
    [-0.5, -0.34, 303.4, 1311.9], [-0.5, 0.34, 232.2, 1442.4],
    [0, -0.34, 539.5, 1311.9], [0, 0.34, 539.5, 1442.4],
    [0.5, -0.34, 775.6, 1311.9], [0.5, 0.34, 846.8, 1442.4],
    [-0.24, -0.11, 417, 1348.6], [0.21, 0.16, 658.8, 1400.6]
  ],
  "checks": [[-0.45, 0, 299.9, 1368.4], [0.45, 0, 779.1, 1368.4]]
}
```

```sh
"$lead" whole-calibration fit private/setup.json > private/calibrated.json
"$lead" whole-calibration trial
cargo test --manifest-path rust/lead/Cargo.toml --locked --lib spin_evidence::dual::calibration
```

## Interpret the output

The pose fit uses the phone focal estimate at the raw video width, assumes centered square pixels with negligible lens distortion and estimates a rigid camera from planar controls. The three rotation rows are camera right, camera up and forward in the world coordinate system. Screen y points down. The withheld line is used only as a check. Review check distances in millimeters and the recovered eye position as well as pixel residuals. An incorrect focal length, camera movement or an incorrectly surveyed target line can bias the result even if the residuals are small.

The timing fit samples up to 96 native frames at their recorded presentation times. It fits sinusoids to row intensities, unwraps the phase over the sensor height and divides the phase slope by the angular frequency. The result is signed seconds across the image. Apply that duration along +y in landscape or −x in clockwise-displayed portrait, with time zero at sensor center. There is no estimate of absolute clock synchronization to a second camera. The configured readout in the sidecar is deliberately ignored.

The experimental acceptance checks reject degenerate poses, fit RMS over 3 px, check RMS over 4 px, check-line error over 1°, weak or irregular modulation, insufficient phase coverage, a scan over 1.05 frame periods or split-half disagreement over 100 µs. These are data-quality heuristics. They cannot detect every illumination alias, board scale error or lens distortion. Preserve failed calibration attempts as failures and repeat acquisition. Never select a profile based on which reproduces a known shot best.

The deterministic trial simulates 60 horizontal and 60 trail-side portrait poses with 0.75 px mark noise, focal variation up to 0.2%, quantized camera timestamps, 10 µs timing jitter, a missing frame, integration blur and noisy sinusoidal illumination. It includes both scan signs. This measures recovery under specified assumptions. Only a separate physical target and timing capture can establish performance on a particular phone.
