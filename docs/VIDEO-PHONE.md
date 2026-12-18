# Comparing an indoor swing with a phone recording

This private review places one [video-derived club animation](VIDEO-CLUBS.md) in a reconstruction of a practice room. It uses the original [indoor study](OMNI-COMPARISON.md) camera calibration, mat, room layout and three public surface maps. The animated golfer and club come entirely from the new paired stage. No scan, photographed background or footage enters the room package.

The recording and animation show **different golfers performing different swings**. The comparison aligns them at the app's estimated strike. It illustrates framing, timing, materials and gross motion. The same recording informed the synthetic camera and room, so keep it out of independent evaluation. Confirm source and derivative rights before any training or distribution.

## Build and render

Use Python 3.13, the project's Python dependencies, OpenUSD, Pillow, OpenCV and FFmpeg including ffprobe and libx264. Use a private directory outside Git for all inputs and outputs. The [phone study](OMNI-DEVICE.md) explains how to obtain a matching device prescription. This example expects the reviewed 1080p landscape recording, a 240 Hz source and a 30000/1001 fps paired animation. The default strike is local key 66. The scene assumes a right-handed golfer, a flat lie and a 7-iron proxy.

1. Populate a private render folder with the selected clip's `animated` and `assets` folders and a `views.json` containing its local top, impact and fps. Copy the two [ambientCG turf maps](../examples/omniverse/fidelity/maps/) named `Grass005_1K-JPG_Color.jpg` and `Grass001_1K-JPG_NormalGL.jpg` and [Poly Haven Laminate Floor 02](https://polyhaven.com/a/laminate_floor_02) diffuse 2K as `wood.jpg` into a separate maps folder. See [Poly Haven's CC0 dedication](https://polyhaven.com/license) and the [surface credits](OMNI-COMPARISON.md).
2. Inspect the generated contact sheet locally before using any original frames. The example excludes the right third of each panel. A different recording can require a different crop.
3. Build the studio and copy only the required runtime files and synthetic assets to an approved renderer. Keep the movie, device prescription, timing observations, identity metadata and review film private.

```sh
umask 077
python -m vision.video_detail_phone "$DEVICE" "$WORK/crop" --movie "$MOVIE"
python -m vision.video_detail_phone "$DEVICE" "$PACK/phone" --maps "$MAPS"
cp vision/video_club_render.py vision/video_detail_phone.py "$PACK/"
```

From an Isaac Sim 6.0.1 directory with the render folder mounted at `/in`, use the single selected ID from the manifest. A probe renders only four keys. Review it before running the full sequence.

```sh
./python.sh /in/video_club_render.py /in /out/probe --venue phone --keys "$ID" --probe --spp 8
./python.sh /in/video_club_render.py /in /out/run --venue phone --keys "$ID" --spp 16
```

Copy `/out/run/` back to a private local folder. Retain `complete.json` next to the `phone` folder so the assembler can check samples against the render manifest. The remaining steps run locally.

```sh
python -m vision.video_detail_phone "$DEVICE" "$WORK/review" --movie "$MOVIE" --renders "$WORK/run/phone"
python -m unittest discover -s tests -p 'test_video_detail_phone.py'
```

Watch `comparison.mp4` at normal speed, then quarter speed. The final pass repeats the delivery at one eighth speed and holds on the estimated strike. Inspect `address.jpg`, `strike.jpg` and the frame pairs, timestamp differences and image diagnostics in `review.json`.

## Geometry checks

The paired stage uses Y up. The room uses Z up. The whole golfer and rigid club translate together so the plane through the score lines is tangent to a stationary 42.67 mm sphere at the indexed strike. The recorded foam ball can deform, and its mat visibly moves after the strike. The synthetic mat remains fixed. The brief free flight uses an illustrative initial velocity of (26, −1, 11) m/s in room coordinates and vertical gravity. This approximation ends about 67 ms after launch. No collision model derived that velocity.

Check head-to-ball clearance in the animation's local frame with the origin and velocity expressed in the Z-up scene axes. The code below uses a prepared outdoor view manifest. For the indoor clip use its same ground-ball origin and replace the launch vector with `launch_mps` from `phone/shot.json`.

```python
from pathlib import Path
import json
from pxr import Usd
from vision.video_detail_phone import contact_screen

pack = Path("selection")
for key, view in json.loads((pack / "views.json").read_text()).items():
    take = Usd.Stage.Open(str(pack / "animated" / f"{key}.usdc"))
    print(
        key, contact_screen(take, view["impact"], view["ball_m"], view["velocity_mps"])
    )
```

The screen checks face interiors, edges and corners of the head mesh. It samples every quarter key from setup through two keys after the nominal strike, plus the two shutter probes around strike. The report flags sphere overlap deeper than 0.05 mm. Inspect the closest key as well as the nominal gap. A surface distance at discrete times cannot prove continuous contact, inside-versus-outside classification, a physically valid strike, or the original player's delivery.

### Screen a private animation library

Use the index and animated files from the same export. Supply the exact course manifest used to render the staged clips. Run from the repository root.

```sh
python -m vision.video_detail_phone contact "$LIBRARY" "$PACK/views.json" "$LIBRARY/checks"
```

Review `contact.txt` for totals and `contact.csv` for clip IDs, nominal and closest keys, signed clearance in millimeters, overlap times, Z-up ball and launch coordinates and animation hashes. The command checks each indexed animation and leaves the authored body, club and timing intact. The files contain no video frames. Protect them with the private library.

For staged clips the test reuses the course position and velocity. For the remainder it places a hypothetical ball tangent to the score-line plane, with a 48 mm center height for a driver and a flat ground lie for other clubs. The assigned velocities in the text report are illustrative. A flat, finite face can miss a ball tangent to its infinite plane. A different lie or strike estimate can also change the flags.

A row is `clear` only when the smallest signed clearance occurs at the indexed strike, its absolute gap is at most 0.05 mm, and no sampled surface overlap exceeds that tolerance. The value guards the numerical fit. It says nothing about the accuracy of the original timing estimate. Flagged checks can overlap. Every row is for diagnostics only.

## Camera and display limits

The indoor device setup supplies a horizontal field of view near 70.65°, pose and exposure of 0.999 ms. The 1920 × 1080 camera has the same aperture-to-focal ratio as the 960 × 540 setup. Each of 48 synthetic keys selects the closest recorded presentation timestamp, with a 2.1 ms maximum mismatch. The phone remains unmodified apart from cropping and resizing for display. No interpolated samples enter the real recording.

Seven synthetic keys around the strike have three RTX samples each. Symmetric samples at ±0.01123 animation keys and the central sample match the second temporal moment of a box exposure. This averages the decoded display colors after approximately inverting the sRGB transfer. Rendered highlights may already be clipped. Other keys use one sharp sample. The synthetic body and equipment interpolate separately between authored poses.

The first address frame sets one synthetic display exposure for the entire film. The median luma of two side strips sets a gain capped at ±3.5 EV. This fit approximates linear light by inverting the sRGB transfer, with a smooth shoulder that preserves white. This EV value describes only the display adjustment. A residual display curve fixes black and white and moves the 5th, 50th and 95th percentiles by up to 16 code values. The final fit matches median edge width on the same address crop using a fixed Gaussian across playback. These changes affect only the synthetic panel. `review.json` reports address and strike measurements and the resting orange ball at half resolution. The principal point remains centered. Lens distortion and rolling shutter readout are unmeasured and disabled. A camera target and an independent timing target at the original lens, focus and frame rate would be needed to calibrate them.
