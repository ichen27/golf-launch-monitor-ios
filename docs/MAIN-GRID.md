# Check a Lead Main recording against a printed grid

Use this optional engineering check to measure residual bending in the **recorded 1× image** independently of TrackMan, the ball detector and the flight model. Standard phone setup is in the [Lead guide](LEAD-MAIN.md). The grid check does not change the app.

## Capture two short takes

1. Print the [vector PDF](../examples/calibration/main-grid.pdf) in landscape at **100% / Actual size** on A4 or US Letter. The [editable SVG](../examples/calibration/main-grid.svg) uses millimetres. The page is 250 × 190 mm. Check with a ruler that the outer dot centers span 200 mm horizontally and 150 mm vertically. Neighboring centers are 25 mm apart. Every dot is 10 mm across. Reprint if either outside span is off by more than 1 mm. Attach the sheet flat to rigid backing.
2. On a fixed phone, use Camera Lab in Lead landscape, Main at 1920 × 1080 and 240 fps. Use the same phone and capture settings for both takes. Keep bright, even light on the sheet. Hold it nearly parallel to the image plane with nine dots across and seven down. Keep the long edge level and all 63 circles fully visible. Start with a sheet about one third of the frame width. Avoid reflections, shadows, bent paper and motion.
3. Record five brief stationary placements. Put the middle dot near the center of the frame, then move the board to each of the four corners. At each corner, place the nearest dot within the outer 15% of image width and 18% of image height. Keep each placement still for about one second. Leave the phone fixed. Stop the recording.
4. Start a **new recording**. Repeat the five placements with small changes in angle and position. Reserve this entire take for evaluation. Select a clear stationary frame at each stop before measuring errors. Use fresh recordings if changing a threshold or the model after seeing evaluation results.

The two takes may share a mount. Testing a new mount or phone takes another independent set. Autofocus can move after the recorded opening position. Use the same working distance where possible. A board too small in frame or a blurred dot can make this check inconclusive.

## Run locally

Keep each original Camera Lab directory intact with `main.mov`, `main.csv`, `take.json` and `capture.json`. The command reads the movie and both JSON files. It requires the saved zoom and correction state. Do not crop, rotate or transcode the originals.

For two recordings in directories named `first` and `second`, put this plan beside them. Replace the example **zero-based decoded frame numbers** with actual stationary frames. For a single stationary recording per placement, replace an object with the directory name in quotes to choose its middle frame.

```json
{
  "fit": [
    {"take":"first", "frame":120},
    {"take":"first", "frame":480},
    {"take":"first", "frame":840},
    {"take":"first", "frame":1200},
    {"take":"first", "frame":1560}
  ],
  "holdout": [
    {"take":"second", "frame":120},
    {"take":"second", "frame":480},
    {"take":"second", "frame":840},
    {"take":"second", "frame":1200},
    {"take":"second", "frame":1560}
  ]
}
```

Run from the repository root with Rust, FFmpeg and ffprobe available. Choose a fresh report path.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml --bin lead -- grid plan.json grid-report.json
```

The [reader](../rust/lead/src/grid.rs) verifies the single rear Main stream, 1× zoom, native dimensions, nominal and observed cadence, unchanged format field of view and consistent geometric correction state. Each split needs 5–40 selected frames. A take may contain up to 14,400 frames. The reader rejects shared movie hashes across splits and duplicate luma images. These checks cannot identify every edited copy. Source hashes, capture rate, opening focus when available, selected frame indices and native dot coordinates are in `receipts`. Keep the recordings and their reports private.

## Interpret the result

The [detector](../rust/lead/src/grid/detect.rs) extracts the original decoded brightness plane at 1920 × 1080. It finds locally dark connected components, weights their centers by darkness and checks adjacency using the known pitch-to-diameter ratio. A full 9 × 7 grid is required. Move closer if the top row spans under 240 pixels. Keep dot widths between 8 and 60 pixels. Unreadable or ambiguous frames stop the run with a view number.

The [fit](../rust/lead/src/grid/fit.rs) uses the recorded horizontal field of view to estimate focal length in pixels and assumes a principal point at (959.5, 539.5). For each frame, 32 alternating dots fit a planar homography. The other 31 dots supply the residuals. The two-dimensional distance between each predicted and observed center is measured in native pixels.

For ideal coordinates `q = (pixel − center) / focal_px`, the trial projection is `center + focal_px × q × (1 + k1 × |q|²)`. Only the fitting images select the coefficient in [−0.12, 0.12]. Evaluation images get their own pose from their 32 anchors with the coefficient frozen. A single view cannot identify the full lens model.

- Compare `holdout.baseline_rms_px` at zero extra correction to `holdout.rms_px` after the fit. Check `p95_px`, `max_px` and the individual views as well. The eight intervals between the outer top-row centers span 200 mm on the printed target. Their apparent length is recorded as `span_x_px`. Foreshortening matters.
- `accepted` indicates a candidate for further checks. The provisional criteria require an improvement of at least 0.03 px and 5% on holdout, holdout RMS at most 1.25 px, both 95th percentiles at most 2 px, holdout maximum at most 4 px, no regional RMS regression over 0.15 px, and an interior fitted coefficient with |k1| below 0.119. Rejections are listed in `rejected`. Little improvement can mean the recorded image was already close to rectilinear.
- Never apply a rejected coefficient. Even an accepted coefficient describes residual distortion **after** the saved camera processing. Recheck the exact capture mode before using it in synthetic imagery. These residuals include board flatness, center extraction, compression and pose error. They do not establish absolute lens height, shutter timing, ball-speed error or swing-tracking accuracy.

## Verify the implementation

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib grid::tests
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib grid::tests::two_movies_through_cli -- --ignored --nocapture
```

The second test needs FFmpeg with libx264. It generates two short synthetic 1080p240 recordings, checks recovery of a known radial coefficient, and rejects reuse of a fitting movie. It supplies no evidence about the physical phone.
