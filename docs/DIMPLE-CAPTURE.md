# Capture the shared swing on a Dimple camera clock

Use this path to inspect a recorded burst or make inputs for a camera study. The scene still uses the anonymous golfer, seven iron and precomputed ball motion from [the venue study](OMNIVERSE-VENUES.md). RTX renders sharp poses. A separate exposure step combines them on native sensor rows. After a fixed display response, VideoToolbox encodes the synthetic movie. Source movie pixels never enter the renderer.

Behind and standard Trail save 1920 × 1080 H.264 movies. Behind carries a clockwise portrait display transform. Lead automatic capture stores 960 × 540 grayscale frames. Its color movie here is a viewing aid. A rendered RGB buffer has no original camera luma plane, so the adapter approximates full-range luma and uses the same vImage scaler as the app.

## Inputs

Use the [Python environment](../README.md) with NumPy and OpenCV, FFmpeg and ffprobe, a Mac with Xcode for the native writer, and an authorized Isaac Sim 6.0.1 RTX host. Use a private copy of the shared scene folder with its original source notices. Keep phone clips, app metadata, answer keys and unredacted measurements off the rendering host and out of source control. Use fresh output names. No change to the iOS application is required.

1. Choose an indoor white-ball seven-iron shot from each recorded view. Use the unedited movie and matching setup file. Capture helpers need the original clock and a configuration with no tee clearance. The code uses the saved target line for Trail. A missing heading in Behind defaults to the optical axis projected on the floor.
2. For response calibration choose separate recordings under the same lighting. Find eight consecutive stationary frames with an unobstructed white ball. Supply one JSON list per view with entries like `{"movie":"private/swing.mov","center_xy":[1304.5,456.5],"start_s":1.85}`. Coordinates are native unrotated sensor pixels. Convert a point in the app's half-resolution grid with `2 × value + 0.5` on each axis. Avoid shiny tees, moving club edges and clipped highlights.
3. Identify the last visible resting frame in each comparison recording. This marker only aligns the virtual strike to the clock. It must be followed by a visible departure. Keep evaluation footage separate from all calibration and development sessions.

From the repository root, substitute your private paths. Frame numbers below illustrate the two development captures.

```sh
python -m vision.recorded_camera behind private/swing.mov private/capture.json behind.json
python -m vision.recorded_camera trail private/shot.mov private/shot.json trail.json
python -m vision.phone_response private/behind-calibration.json behind-response.json
python -m vision.phone_response private/trail-calibration.json trail-response.json
python -m vision.camera_movie plan Scenes behind.json trail.json profiles.json --last-rest 535 404
```

The plan contains the projection, relative clock, exposure, ISO, nominal readout policy and synthetic alignment frame. Inspect it before transfer. If a signed sensor scan has been measured independently, set `readout_s` in the corresponding local input profile before planning. A null readout means no row offset will be applied. Frame spacing cannot establish readout time.

## Render

Place `profiles.json`, the Scenes folder and these modules from vision together on the RTX host. Use `app_rtx.py`, `app_shutter.py`, `omni_swing_capture.py`, `omni_exposure.py`, `video_club_render.py` and `shared_rig.py`. Start with a probe in a fresh directory and inspect orientation, the ball position, outgoing movement and club blur. The probe deliberately skips frames. Only a complete contiguous capture can be encoded.

```sh
/isaac-sim/python.sh app_rtx.py Scenes profiles.json check --views behind --probe
/isaac-sim/python.sh app_rtx.py Scenes profiles.json rear --views behind
/isaac-sim/python.sh app_rtx.py Scenes profiles.json side --views trail lead
```

The default window has 128 samples before and 48 after contact. Adjust `--before` and `--after` to fit your captured movie and the animated scene. The app clock determines pose time, including gaps. Each shutter uses three midpoint samples, increasing to nine during the fast pass. A nonzero readout can raise that minimum. The optional `--samples-scale` multiplies sample density. Leave native RTX motion blur off to avoid double integration. Combine only views with the same shutter and presentation times. The default Lead proxy borrows Trail's clock and uses the existing scene camera.

## Write movies and check the result

Return each render directory with its complete.json file. Run the native writer on macOS. The encoder rejects a projection or shutter sample schedule inconsistent with the selected profile before writing any movie. The tool checks the actual stored presentation timestamps, rotation, GOP length, raster and codec. The bitrate setting requests 72 Mbps and does not force an identical byte count.

```sh
xcrun swiftc -O iOS/Tools/PhoneMovie.swift -o PhoneMovie
bash iOS/Tools/test-phone-movie.sh ./PhoneMovie
python -m vision.camera_movie encode rear profiles.json behind behind-response.json ./PhoneMovie result-behind
python -m vision.camera_movie encode side profiles.json trail trail-response.json ./PhoneMovie result-trail
python -m vision.camera_movie encode side profiles.json lead trail-response.json ./PhoneMovie result-lead
```

Each result folder contains a movie, native timestamp ticks in clock.json (60,000 per second) and a report. For Behind and Trail, `before_codec.npz` and `recorded.npz` contain time-ordered RGB crops and timestamps using the selected-zone convention in [the temporal replay](TEMPORAL-REAL.md). Keep the two versions together when splitting data. For Lead, frames.gray contains one tightly packed unsigned 8-bit plane per timestamp. A full app session would also require the app's own measurement and setup metadata.

## Indoor development example

The [aggregate response presets](../examples/dimple-camera) cover a white ball resting on a simulator mat. Each uses eight stationary frames per source shot, beginning 48 observations before the last visible rest. To avoid mixing different exposures, use a seven iron, 0.999 ms exposure and ISO 3432 for this example. The projected ball center comes from the setup geometry. It is never pasted into the video. The inverse display curve, local contrast and noise are empirical approximations.

The Trail clips have two kinds of brightness variation. Split calibration windows using half the absolute difference of median even and odd frame luminance. The threshold for this inspection is 0.5 on an 8-bit scale. The varying profile pools six Trail shots and the steady profile pools nine. Three Behind shots supply the varying Behind profile. Those 18 recordings exclude the two comparison clips. The example selects the varying mode using the appearance of the comparison recordings. Their geometry and clocks also drive the render. This is a development comparison. It cannot serve as an independent test.

A bounded detail filter approximates the camera's edge enhancement when the stationary render is softer than the target. It uses the same gain throughout a shot and limits changes to 12 display levels. Avoid applying these presets twice. Temporal variation after compression can differ from the target.

For a direct inspection, run the commands above with `examples/dimple-camera/behind-varying.json` and `examples/dimple-camera/trail-varying.json` as the encode targets. Use the second for the nominal Lead preview. The two real source files stay private. To repeat with your own setup, generate your own profiles and choose a mode before examining detector results.

The `uv` and `ball_m` fields in complete.json are geometric samples. When the stage hides the ball, `ball_enabled` is false and the view coordinates are null. An enabled ball can still be hidden by the club. Check the frame boundary separately. The Bay stage hides it at tick 337, about 54 ms after impact. It does not simulate a screen return. Never use a projected coordinate alone as a visible-ball label.

## Limits

The fitted display response approximates local mat and ball colors, edge spread, temporal residuals and lamp flicker. It is specific to a white ball and an indoor setup. Never apply that preset to a different ball color or outdoor venue without a compatible calibration. The renderer samples tone-mapped RGB using an approximate inverse transfer curve. The original optical response, noise process, lens distortion, automatic processing and physical row timing remain unknown. The on-device trigger observes live buffers before video compression. The saved movie is suitable for recorded replay. Neither path establishes live recall or launch accuracy.
