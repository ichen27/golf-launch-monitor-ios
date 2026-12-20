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

Use the [range camera prerequisites](RANGE-CAMERA.md) and a fresh private directory in RUN. The regular interpreter needs OpenUSD for the scene export and geometry. Hardware capture needs the Isaac Sim Python environment on an RTX machine. The development run used Isaac Sim 6.0.1. Run these commands in Bash or Zsh from the repository root. Keep recordings, markup, fitted cameras, data and review output outside the checkout.

Set RECORDINGS to a folder of upright or rotation-tagged .MP4 files at twice the table resolution. Supply two local JSON maps keyed by all four scene keys.

- In markers.json use an array of an eight-character alphanumeric filename prefix and a reviewed source presentation timestamp in seconds for each value. Each prefix must identify exactly one file.
- In landmarks.json supply the inputs of [fit](../vision/matched_camera.py) for each value. Mark the ball centre, apparent diameter, both ankles and both toe bases as the first four pose landmarks in world metres and image pixels, and mat edge directions. Use the upright table resolution. The world origin is under the ball. Dimple X is downrange, Y is right and Z is up. Image coordinates start at the top left pixel centre. The pinhole fit constrains the ball centre and regularizes the lens. A single image permits several plausible camera solutions.

```sh
umask 077
mkdir -p "$RUN/input/animated" "$RUN/input/assets"
cp Study/shot.json "$RUN/input/"
cp Study/animated/Iron.usdc "$RUN/input/animated/"
cp Study/assets/blue_R.usdc Study/assets/7i_R.usdc "$RUN/input/assets/"
python -m vision.matched_reference "$RECORDINGS" "$RUN/markers.json" "$RUN/study"
python -m vision.matched_camera "$RUN/landmarks.json" "$RUN/input/cameras.json"
curl -fL https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/2k/je_gray_park_2k.hdr -o "$RUN/park-source.hdr"
python -c 'import sys; from vision.range_venue import prepare; prepare(sys.argv[1], hdr=sys.argv[2])' "$RUN/input" "$RUN/park-source.hdr"
mv "$RUN/input/venue/range.hdr" "$RUN/input/venue/park.hdr"
curl -fL https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/2k/lythwood_field_2k.hdr -o "$RUN/input/venue/lythwood_field_2k.hdr"
cp examples/omniverse/fidelity/maps/sunset_fairway_2k.hdr "$RUN/input/venue/"
cp docs/MATCHED-MAPS.md "$RUN/input/venue/SOURCES.md"
cp vision/{matched_capture,matched_venue,range_capture,range_venue,swing_stage,omni_stage,video_club_render,video_detail_course}.py "$RUN/input/"
python -m vision.matched_stage "$RUN/input" "$RUN/study/Scene"
```

The preset mats, unused tees, lighting, trays and dividers approximate the original four settings. For different recordings, review the landmarks and adjust [venue geometry and lighting](../vision/matched_venue.py) before capture. The daylight sky uses [J&E Gray Park](https://polyhaven.com/a/je_gray_park) and the two cloudier scenes use [Lythwood Field](https://polyhaven.com/a/lythwood_field). Both are [CC0 assets](https://polyhaven.com/license) by Greg Zaal. See [map sources](../examples/omniverse/fidelity/maps/SOURCES.md) for the sunset light and turf. Keep the scene directories together and select /World/Camera in each .usdc. The animation runs on a 240 Hz clock from 0 to 592.

Transfer just the synthetic input directory to the GPU. In that environment set INPUT to its absolute path and ISAAC_PYTHON to the Isaac Sim interpreter. Check the six probe frames per scene before the full pass. Use fresh output directories.

```sh
"$ISAAC_PYTHON" "$INPUT/matched_capture.py" "$INPUT" "$PWD/proof" --scale 2 --spp 4 --steps 1 --probe
"$ISAAC_PYTHON" "$INPUT/matched_capture.py" "$INPUT" "$PWD/capture" --scale 2 --spp 4 --steps 1
```

Bring capture back to RUN. Complete the private review locally. The header download requires a Study.zip next to index.html. The last command creates a synthetic-only archive with the editable scenes, clean clips and labels. Keep the original phone clips and the annotated comparisons out of that package.

```sh
python -m vision.matched_export "$RUN/input" "$RUN/capture" "$RUN/study" --landmarks "$RUN/landmarks.json"
python -m vision.matched_pair "$RUN/study"
python -m vision.matched_review "$RUN/study" "$RUN/review"
cp "$RUN/study/Matched.jpg" "$RUN/review/"
(cd "$RUN/study" && zip -qr ../review/Study.zip Scene */Render.mp4 */Fast.mp4 */burst.csv)
python -m unittest discover -s tests -p 'test_matched*.py'
```

## Interpret the evidence

- The path tracer renders fractional poses at double output resolution. The capture averages midpoint samples in approximate linear light using gamma 2.2. These are hypothetical global exposures. Rolling readout, exact sensor response, distortion, autoexposure and denoising remain uncalibrated.
- Each metrics.json uses decoded frames 4 through 33 before the strike. A local threshold at half contrast locates a white or yellow patch near the known centre. Its area gives an equivalent circular diameter. Mat brightness is the weighted RGB value of the median colour in an 18 to 36 pixel annulus. Report the accepted observation count. Shadows, a nearby club and compression can affect both measures. The fitted centre is a registration check, never an independent accuracy score.
- Each burst.csv contains one nominal row per exposure with sample −1 plus four fractional samples. It gives 3D coordinates, camera projections and an in-frame flag for the ball and club landmarks. The clubhead point is the centre of the scoring lines. These synthetic geometry labels do not account for occlusion or visibility. The prescribed launch is about 38.8 m/s and uses gravity through the entire follow-through. The impact-only default in the older studio setup hides the ball after 120 ms. The portrait sequences disable that cutoff. Air resistance, lift and spin remain unmodeled. The real shots provide no launch or spin labels.
- Group all four renders as one motion. Exclude the fitting clips and related takes from a held-out test. To assess training benefit, compare the same tracking system trained with and without the synthetic clips on independent phone sessions, reporting coverage and time error alongside localization error.
