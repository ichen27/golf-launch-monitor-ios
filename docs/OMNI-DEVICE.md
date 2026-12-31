# Match a private iPhone recording to a virtual camera

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[lead omni-device](../rust/lead/src/venue/omni_stage/device.rs) reconstructs a rear-camera setup and locates the impact window of a verified development 7-iron strike. Use it for private side-by-side inspection. The shot report contains timing and scene landmarks, so keep it out of blind inference and public artifacts.

## Input and usage

Start with an authorized landscape development recording containing `case.json`, `shot.json` and `swing.mov`. Verify provenance and checksums. Follow the [split preflight](MEASUREMENT-SPLITS.md) before comparing recordings. Use the repository's Python environment with ffmpeg and ffprobe.

```sh
umask 077
lead omni-device private/device/clip > private/device/prescription.json
cargo test --locked --manifest-path rust/lead/Cargo.toml omni_stage::
```

Optionally add `--landmarks private/device/landmarks.json`. Mark points on the full 960 × 540 analysis raster before cropping. A `floor` entry may contain an individual point or a list of pixel pairs. An `edges` entry needs two endpoints defining a rigid, high-contrast edge. Keep the edge away from the moving club and frame border. These coordinates are illustrative.

```json
{
  "floor": {"shoe": [320, 432], "mat": [[450, 370], [610, 385]]},
  "edges": {"rail": [[25, 195], [230, 173]]}
}
```

## Interpreting the result

- Pass `camera` to the renderer and `phone` to [PhoneProfile](OMNI-PHONE.md). The code reuses the app's calibrated scene conventions through [camera geometry](../rust/lead/src/venue/omni_stage/device.rs). The eye is in metres. The camera matrix projects world displacements onto camera right, up and forward. The ground origin is below the ball and +x follows the selected target. Floor positions depend on the supplied height, gravity, focal length and target.
- The setup focal length is a format-based estimate. The principal point is assumed centered. The phone profile uses recorded ISO, shutter and nominal frame rate with additional blur, color bias, radial correction and row correction disabled. `measured_distortion` and `measured_readout_s` stay null. The remaining noise and response settings are illustrative.
- The program checks decoded presentation timestamps against every recorded time within one 60,000 Hz tick. The nearest frame to the app's impact estimate anchors a 16-frame window with six earlier and nine later frames. Use `timing.times_from_impact_s` for frame centers when rendering. The impact estimate comes from the app's trajectory analysis. It is not an independent contact sensor.
- The orange-ball check measures the median center and area-equivalent diameter over four preceding frames, using three red-channel contrast thresholds in a 33 × 33 search window around setup. A small center offset checks local registration. Color segmentation, shading and occlusion affect apparent diameter. The predicted diameter uses the configured foam diameter and pinhole depth.
- The edge check measures the signed center-to-chord bow of a quadratic fit to contrast-weighted edge positions. It reports residual RMS and the first-order bow sensitivity to a unit radial coefficient. Compare the expected bow for a proposed coefficient with measurement scatter, and check multiple rigid lines across the field. A mat can curl. Short natural edges cannot by themselves establish an optical correction.

Use identical crops for real and synthetic panels, with unrelated people outside the shared view. Frame spacing measures cadence. For actual scan timing use a [controlled bidirectional sweep](FIELD-STUDY.md#capture-a-calibration-clip). For distortion and focal calibration capture a known target at multiple orientations and positions across the same lens, format and crop.
