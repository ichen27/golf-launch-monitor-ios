# Capture the shared swing on a Dimple camera clock

The [Rust CLI](RUST-IMPACT.md) uses ffprobe to read original packet timestamps and reconstruct the saved setup. These development profiles preserve their recording geometry. For new Lead horizontal work use the physical rear 1× Main camera at 1920 × 1080 and 240 fps. Preserve earlier 0.5× recordings as separate controls.

Use this path to inspect a recorded burst or make inputs for a camera study. The scene still uses the anonymous golfer, seven iron and precomputed ball motion from [the coupled four-scene release](OMNI-FULL-SCENE.md). RTX renders sharp poses. A separate exposure step combines them on native sensor rows. After a fixed display response, VideoToolbox encodes the synthetic movie. Source movie pixels never enter the renderer.

Behind and standard Trail save 1920 × 1080 H.264 movies. Behind carries a clockwise portrait display transform. Lead automatic capture stores 960 × 540 grayscale frames. Its color movie here is a viewing aid. A rendered RGB buffer has no original camera luma plane, so the adapter approximates full-range luma and uses the same vImage scaler as the app.

## Inputs

Use the Rust lead executable, FFmpeg and ffprobe, a Mac with Xcode for the native writer, and an authorized Isaac Sim 6.0.1 RTX host. Use a private copy of the shared scene folder with its original source notices. Keep phone clips, app metadata, answer keys and unredacted measurements off the rendering host and out of source control. Use fresh output names. No change to the iOS application is required.

1. Choose an indoor white-ball seven-iron shot from each recorded view. Use the unedited movie and matching setup file. Capture helpers need the original clock and a configuration with no tee clearance. The code uses the saved target line for Trail. A missing heading in Behind defaults to the optical axis projected on the floor.
2. For response calibration choose separate recordings under the same lighting. Find eight consecutive stationary frames with an unobstructed white ball. Supply one JSON list per view with entries like `{"movie":"private/swing.mov","center_xy":[1304.5,456.5],"start_s":1.85}`. Coordinates are native unrotated sensor pixels. Convert a point in the app's half-resolution grid with `2 × value + 0.5` on each axis. Avoid shiny tees, moving club edges and clipped highlights.
3. Identify the last visible resting frame in each comparison recording. This marker only aligns the virtual strike to the clock. It must be followed by a visible departure. Keep evaluation footage separate from all calibration and development sessions.

From the repository root, substitute your private paths. Frame numbers below illustrate the two development captures.

```sh
lead recorded-camera behind private/swing.mov private/capture.json behind.json
lead recorded-camera trail private/shot.mov private/shot.json trail.json
lead phone-response private/behind-calibration.json behind-response.json
lead phone-response private/trail-calibration.json trail-response.json
lead camera-movie plan "$SCENES" behind.json trail.json profiles.json --last-rest 535 404
```

The plan contains the projection, relative clock, exposure, ISO, nominal readout policy and synthetic alignment frame. Inspect it before transfer. If a signed sensor scan has been measured independently, set `readout_s` in the corresponding local input profile before planning. A null readout means no row offset will be applied. Frame spacing cannot establish readout time.

## Three recorded positions

The two-recording plan above is for Behind and Trail. Its nominal Lead entry borrows Trail timing and is rejected for new captures. For all three positions use original continuous recordings with a capture.json next to each MOV. Each marker in the JSON list supplies a unique integer id, view (behind, trail or lead), file relative to the movie root, marker in seconds at a packet timestamp, unrotated resting ball x and y in the 960 × 540 grid, club and teeMM. Review these manually. Pass the IDs of invalid or raised-ball markers with `--exclude`.

```sh
lead continuous-camera private/markers.json private/movies private/three
profiles=private/three/profiles.json
lead omni-eval "$SCENES"
for view in behind trail lead
do
  lead app-rtx "$SCENES" "$profiles" check --venue Bay --views "$view" --check-only
done
```

Inspect summary.json for movement, initial angle and clock gaps. These development profiles use the initial mount and an approximate alignment to each marker. Their timestamps and geometry can come from different takes. Do not treat the initial pose as verified at impact. Generate a separate response target for Lead using its own calibration recordings.

## Render

### Rust capture with a local Kit service

Run `lead` on the authorized render host with native OpenUSD `usdcat` and curl on PATH. Use a running local Kit service that advertises `POST render.run` on its OpenAPI endpoint. The adapter composes an override of the checked scene, including indoor contact and camera geometry. Each pass renders sharp RGB for one shutter sample. Rust integrates the native rows and writes the unrotated PNGs and complete.json needed by the movie writer. Keep the generated Kit batch with the capture.

```sh
lead app-rtx "$SCENES" profiles.json probe --venue Bay --views behind --probe --kit-port "$KIT_PORT"
lead app-rtx "$SCENES" profiles.json rear --venue Bay --views behind --kit-port "$KIT_PORT"
lead app-rtx "$SCENES" profiles.json side --venue Bay --views trail --kit-port "$KIT_PORT"
lead app-rtx "$SCENES" profiles.json lead --venue Bay --views lead --kit-port "$KIT_PORT"
```

For an offline review of the requests, supply `--prepare` in place of `--kit-port` and use a new batch directory as the positional output. After rendering the named requests on that host, repeat the command with a fresh output and `--from BATCH`. Preserve the original absolute paths. The reader rechecks the generated layers, requests and clock before integrating.

The native service path uses Kit's own skeletal animation. Compare the probe against the archived explicit skinning path for club position, player shape, light, visibility and timing before a complete render. Hardware image parity remains unverified. Keep both the render products and any measured camera information private.

### Historical Isaac capture

Use the verified release as `SCENES` and the Rust Lead CLI on an authorized RTX host. Set `KIT_PORT` to the existing local Kit render service port. For offline request generation use `--prepare`. Import completed responses with `--from BATCH`. Only a complete contiguous capture can be encoded.

```sh
lead app-rtx "$SCENES" profiles.json check --venue Bay --views behind --probe --kit-port "$KIT_PORT"
lead app-rtx "$SCENES" profiles.json rear --venue Bay --views behind --kit-port "$KIT_PORT"
lead app-rtx "$SCENES" profiles.json side --venue Bay --views trail --kit-port "$KIT_PORT"
lead app-rtx "$SCENES" profiles.json lead --venue Bay --views lead --kit-port "$KIT_PORT"
```

The default window has 128 samples before and 48 after contact. Adjust `--before` and `--after` to fit your captured movie and the animated scene. The app clock determines pose time, including gaps. Each shutter uses three midpoint samples, increasing to nine during the fast pass. A nonzero readout can raise that minimum. The optional `--samples-scale` multiplies sample density. Leave native RTX motion blur off to avoid double integration. Combine only views with the same shutter and presentation times. A native burst covers the impact window. The separate full-shot review continues to landing.

## Write movies and check the result

Return each render directory with its complete.json file. Run the native writer on macOS. The encoder requires a matching scene receipt and rejects a projection or shutter sample schedule inconsistent with the selected profile before writing any movie. The tool checks the actual stored presentation timestamps, rotation, GOP length, raster and codec. The bitrate setting requests 72 Mbps and does not force an identical byte count.

```sh
xcrun swiftc -O iOS/Tools/PhoneMovie.swift -o PhoneMovie
bash iOS/Tools/test-phone-movie.sh ./PhoneMovie
lead camera-movie encode rear profiles.json behind behind-response.json ./PhoneMovie result-behind
lead camera-movie encode side profiles.json trail trail-response.json ./PhoneMovie result-trail
lead camera-movie encode lead profiles.json lead lead-response.json ./PhoneMovie result-lead
```

Each result folder contains a movie, native timestamp ticks in clock.json (60,000 per second) and a report. For Behind and Trail, `before_codec.npz` and `recorded.npz` contain time-ordered RGB crops and timestamps using the selected-zone convention in [the temporal replay](TEMPORAL-REAL.md). Keep the two versions together when splitting data. For Lead, frames.gray contains one tightly packed unsigned 8-bit plane per timestamp. A full app session would also require the app's own measurement and setup metadata.

## Indoor development example

The [aggregate response presets](../examples/dimple-camera) cover a white ball resting on a simulator mat. Each uses eight stationary frames per source shot, beginning 48 observations before the last visible rest. To avoid mixing different exposures, use a seven iron, 0.999 ms exposure and ISO 3432 for this example. The projected ball center comes from the setup geometry. It is never pasted into the video. The inverse display curve, local contrast and noise are empirical approximations.

The Trail clips have two kinds of brightness variation. Split calibration windows using half the absolute difference of median even and odd frame luminance. The threshold for this inspection is 0.5 on an 8-bit scale. The varying profile pools six Trail shots and the steady profile pools nine. Three Behind shots supply the varying Behind profile. Those 18 recordings exclude the two comparison clips. The example selects the varying mode using the appearance of the comparison recordings. Their geometry and clocks also drive the render. This is a development comparison. It cannot serve as an independent test.

A bounded detail filter approximates the camera's edge enhancement when the stationary render is softer than the target. It uses the same gain throughout a shot and limits changes to 12 display levels. Avoid applying these presets twice. Temporal variation after compression can differ from the target.

For a direct inspection, run the commands above with `examples/dimple-camera/behind-varying.json` and `examples/dimple-camera/trail-varying.json` as the encode targets. The two real source files stay private. To repeat with your own setup, generate your own profiles and choose a mode before examining detector results.

The `uv` and `ball_m` fields in complete.json are geometric samples. A ball behind the camera has null view coordinates even if `ball_enabled` is true. Test frame bounds and occlusion separately. The indoor stages use temporary motion overrides for the padded wall and impact screen. They retain the ball through contact. The viewing tracer and held frames never enter this path.

## Limits

The fitted display response approximates local mat and ball colors, edge spread, temporal residuals and lamp flicker. It is specific to a white ball and an indoor setup. Never apply that preset to a different ball color or outdoor venue without a compatible calibration. The renderer samples tone-mapped RGB using an approximate inverse transfer curve. The original optical response, noise process, lens distortion, automatic processing and physical row timing remain unknown. The on-device trigger observes live buffers before video compression. The saved movie is suitable for recorded replay. Neither path establishes live recall or launch accuracy.
