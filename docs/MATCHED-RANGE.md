# Fit a practice bay to a portrait recording

This Dimple experiment uses four phone recordings to set the viewpoint and appearance of a synthetic range. It reuses one [neutral right-handed seven-iron motion](SWING-AXIS.md) so a change in the golfer cannot explain a change between synthetic scenes. It compares the views at the strike. The real golfers have their own tempo, stance and clubs.

| Scene key | Upright pixels | Ball | Assumed exposure at 30 fps |
| --- | --- | --- | --- |
| daylight | 540 × 960 | white | 0.8 ms |
| overcast | 540 × 960 | yellow | 2.5 ms |
| olive | 720 × 960 | yellow | 1.7 ms |
| dusk | 720 × 960 | white | 5.0 ms |

The phone and render each show 61 frames covering −1.333 s to +0.667 s. Frame 40 is the reviewed phone marker and the modeled contact. A single 30 fps frame spans 33.3 ms. Neither the contact instant nor the club speed can be established from that marker. The dusk recording appears to use a larger club. Use that pair for lighting and visibility. Treat stance agreement as a separate question.

The 25-frame synthetic burst covers −50 to +50 ms with a 1 ms exposure at 240 fps. It comes from a second pass through the 3D motion. The phone recording supplies no corresponding high-speed frames. The inspector uses decoded strips for scrubbing and offers clean MP4s. The annotated Pair.mp4 holds frames longer near contact for inspection. Use the clean clips for timing.

## Reproduce with authorized recordings

Build the Rust `lead` binary with the [range camera prerequisites](RANGE-CAMERA.md). Use a fresh private directory in RUN. Keep recordings, markup, fitted cameras, data and review output outside the checkout. This is a historical comparison. See [current model sources](ENVIRONMENTS.md) for the active training path.

Set RECORDINGS to a folder of upright or rotation-tagged .MP4 files at twice the table resolution. Supply two local JSON maps keyed by all four scene keys.

- In markers.json use an array of an eight-character alphanumeric filename prefix and a reviewed source presentation timestamp in seconds for each value. Each prefix must identify exactly one file.
- In landmarks.json supply the inputs of [fit](../rust/lead/src/video_club/matched/camera.rs) for each value. Mark the ball centre, apparent diameter, both ankles and both toe bases as the first four pose landmarks in world metres and image pixels, and mat edge directions. Use the upright table resolution. The world origin is under the ball. Dimple X is downrange, Y is right and Z is up. Image coordinates start at the top left pixel centre. The pinhole fit constrains the ball centre and regularizes the lens. A single image permits several plausible camera solutions.

```sh
umask 077
mkdir -p "$RUN/input"
lead matched-reference "$RECORDINGS" "$RUN/markers.json" "$RUN/study"
lead matched-camera "$RUN/landmarks.json" "$RUN/input/cameras.json"
```

The preset mats, unused tees, lighting, trays and dividers approximate the original four settings. For different recordings, review the landmarks and adjust [venue geometry and lighting](../rust/lead/src/video_club/matched/venue.rs) before capture. The daylight sky uses [J&E Gray Park](https://polyhaven.com/a/je_gray_park) and the two cloudier scenes use [Lythwood Field](https://polyhaven.com/a/lythwood_field). Both are [CC0 assets](https://polyhaven.com/license) by Greg Zaal. See [map sources](../examples/omniverse/fidelity/maps/SOURCES.md) for the sunset light and turf. Keep the scene directories together and select /World/Camera in each .usdc. The animation runs on a 240 Hz clock from 0 to 592.

The retired capture and scene commands remain available as [Rust library functions](../rust/lead/src/video_club/matched.rs) for reproducing the archived control. Use the original synthetic input package with shot.json, animated/Iron.usdc, assets/blue_R.usdc, assets/7i_R.usdc, cameras.json and the [licensed venue maps](MATCHED-MAPS.md).

1. Use `venue::prepare` with the park panorama as the HDR override. Save its limited sky as venue/park.hdr beside lythwood_field_2k.hdr, sunset_fairway_2k.hdr and SOURCES.md. Call `stage::export(input, scene, true)` for the four editable stages.
2. To reproduce the synthetic frames, `capture::matched` uses a local Kit render service on an RTX host. Set scale 2, four samples per pixel, one settling step and the four style names. Inspect the six probe frames per scene before a full run. The original study used Isaac Sim 6.0.1. The new path composes a fresh static pose for each exposure sample. The renderer and denoiser can change the pixels.
3. With a full capture, `capture::process` checks the camera, shot and every sample time. It writes Render.mp4, Fast.mp4, burst.csv and metrics.json beside the private Phone.mp4 and reference.json. Copy cameras.json to the study root for the optional response fit.

The archive for the review download should contain only synthetic scenes, clean renders and labels. Keep the phone clips and paired comparisons private.

```sh
lead matched-pair "$RUN/study"
lead matched-review "$RUN/study" "$RUN/review"
cp "$RUN/study/Matched.jpg" "$RUN/review/"
(cd "$RUN/study" && zip -qr ../review/Study.zip Scene */Render.mp4 */Fast.mp4 */burst.csv)
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib video_club::matched::
```

## Interpret the evidence

- The path tracer renders fractional poses at double output resolution. The capture averages midpoint samples in approximate linear light using gamma 2.2. These are hypothetical global exposures. Rolling readout, exact sensor response, distortion, autoexposure and denoising remain uncalibrated.
- Each metrics.json uses decoded frames 4 through 33 before the strike. A local threshold at half contrast locates a white or yellow patch near the known centre. Its area gives an equivalent circular diameter. Mat brightness is the weighted RGB value of the median colour in an 18 to 36 pixel annulus. Report the accepted observation count. Shadows, a nearby club and compression can affect both measures. The fitted centre is a registration check, never an independent accuracy score.
- Each burst.csv contains one nominal row per exposure with sample −1 plus four fractional samples. It gives 3D coordinates, camera projections and an in-frame flag for the ball and club landmarks. The clubhead point is the centre of the scoring lines. These synthetic geometry labels do not account for occlusion or visibility. The prescribed launch is about 38.8 m/s and uses gravity through the entire follow-through. The impact-only default in the older studio setup hides the ball after 120 ms. The portrait sequences disable that cutoff. Air resistance, lift and spin remain unmodeled. The real shots provide no launch or spin labels.
- Group all four renders as one motion. Exclude the fitting clips and related takes from a held-out test. To assess training benefit, compare the same tracking system trained with and without the synthetic clips on independent phone sessions, reporting coverage and time error alongside localization error.
