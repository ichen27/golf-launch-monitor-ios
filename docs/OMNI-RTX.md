# Golf swings in NVIDIA Omniverse

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The [indoor camera comparison](OMNI-COMPARISON.md) follows this study with a scanned golfer, inertial motion and an overlapping grip.

[Watch the review](../examples/omniverse/rtx/review.mp4) · [Play the 1080p swing](../examples/omniverse/rtx/swing.mp4) · [Download eight full-size stills](../examples/omniverse/rtx/stills.zip) · [Open the editable swing](../examples/omniverse/rtx/swing.zip)

![The outdoor range, indoor simulator, bunker and heavy iron shot rendered on an L40](../examples/omniverse/rtx/gallery.jpg)

The footage is synthetic. All the scene pixels in this review came from the RTX path tracer on one NVIDIA L40 using Isaac Sim 6.0.1 and [Replicator](https://docs.isaacsim.omniverse.nvidia.com/6.0.1/replicator_tutorials/tutorial_replicator_getting_started.html). The earlier [Cycles review](SCENE-FIDELITY.md) used the first version of these assets. The current run changes both geometry and rendering, so the results cannot isolate a renderer effect.

The strongest visual match is the outdoor lighting on the turf and club. The golfer still has simplified hands, a stiff shirt, a segmented hip and limited facial detail. The distant background is a fixed panorama. The transition to the modeled foreground is visible in places. The bunker lip is coarse and the divot is an animated effect. These limitations matter when a tracker might learn the appearance of a simulated player or setting.

## What changed

- **Equipment and ground.** The former rear edge followed the tilted face normal. Rebuilding the sole around the nominal address angle restored clearance in 41 more shots while retaining the programmed face and delivery. See [the lie study](OMNI-LIE.md) and [all 252 checks](../examples/omniverse/rtx/lie-audit.json). The profiles still use [published club specifications](SCENE-FIDELITY.md#equipment-references) with assumed head shapes and socket heights. No manufacturer CAD or club scans were available.
- **Golfer.** The head, shoes, cuffs, sleeve and hands now follow refined contours. Tests over 181 poses on the course swing kept the shoes grounded and shifted wrist centers by less than 0.002 mm. [Three grouped motion profiles](OMNI-MOTION.md) reflect 176 indoor 7-iron attempts across 23 groups from [MultiSenseGolf](https://doi.org/10.7910/DVN/LCCLLW). Only the right-handed 7-iron rig uses those profiles. The other clubs use procedural motion. Grip constraints do not validate human biomechanics.
- **Lighting.** A daylight probe at the Cycles dome setting produced nearly black pixels. A separate simulator probe showed that high projector emission washed the screen out. The scene-specific light levels below were chosen by visual inspection. They are renderer settings without measured lux or camera response.
- **Acquisition.** Both bursts use the same field of view, club and ball poses, 240 fps and 0.999 ms exposure. The camera integrates eight sharp subframes per frame and encodes H.264 High with no B frames. ISO 3432 is metadata only. Unmeasured lens distortion, scan time, white balance adjustment and extra optical blur are disabled for this comparison. Noise strength remains illustrative. See [the reference measurements](OMNI-LENS.md).

### Ground results

| Split | Scheduled | Former geometry | Revised on the same lie | Additional teed variants |
| --- | ---: | ---: | ---: | ---: |
| Train | 168 | 84 | 111 | 57 |
| Development | 42 | 21 | 29 | 13 |
| Test | 42 | 20 | 26 | 16 |
| All | 252 | 125 | 166 | 86 |

The original 86 flat-mat failures remain excluded. The alternative scenes use a recessed hitting strip with a short tee. A different support could change real impact, so these examples cannot stand in for measured flat-mat hits. Passing a geometry check alone cannot establish training eligibility.

![Matched strike and miss on the same alternate mat setup](../examples/omniverse/rtx/contact.jpg)

In rows 7 and 8, the top of the hitting strip sits 10 mm below the standing mat. Both clubs can brush the surface. In row 8 the club moves 16 cm away from the ball and the ball stays put. The magnified crops serve visual review only. The [inputs](../examples/omniverse/rtx/inputs.zip) contain the trajectories and therefore reveal the outcome. Keep plans, diagnostic crops, measurement reports and answers out of blind inference.

## What the camera test found

![One sharp sample compared with simulated 1080p phone video](../examples/omniverse/rtx/exposure.jpg)

[Full-resolution clip](../examples/omniverse/rtx/native-240fps.mp4) · [Half-resolution clip](../examples/omniverse/rtx/phone-240fps.mp4) · [1080p measurement](../examples/omniverse/rtx/native-comparison.json) · [540p measurement](../examples/omniverse/rtx/phone-comparison.json)

Both unlabeled MP4s contain 16 distinct frames, about 67 ms of video. Downsample the decoded 1080p file to 960 × 540 by area for the common measurement. For each clip, the edge statistic uses one frame. The temporal statistic uses all 16. The comparison uses 14 development recordings from one camera mode. They depict different scenes from the render.

| Statistic at 960 × 540 | Real median, 14 clips | RTX at 540p, 1 clip | RTX at 1080p, 1 clip |
| --- | ---: | ---: | ---: |
| Median 10–90% edge width, pixels | 2.515 | 4.206 | 4.361 |
| Luma median, 8-bit levels | 108.30 | 101.15 | 101.16 |
| Luma span from 5th to 95th percentile, levels | 196.08 | 172.27 | 172.70 |
| Median temporal variation in flat tiles, levels | 0.356 | 0.000 | 0.000 |

The native render did not reduce the edge-width gap. The 1080p and 540p samples supplied 330 and 424 qualifying transitions, respectively. A median temporal value of zero means many flat tiles were static after compression. Objects still moved. These are scene-level diagnostics, with no paired camera shot or independent phone test. The results cannot identify lens blur separately from the dome resolution, procedural textures, denoising, sky exposure, sensor processing or codec. No model was trained and no live shot decisions changed.

## Files and timing

- Extract the [swing ZIP](../examples/omniverse/rtx/swing.zip) with its sibling `maps/` intact. Open `swing.usdc` and select `/World/Camera`. Play ticks 0–720 at 240 per second, with contact at 432. The inspection camera tilts up slightly to fit the whole club arc. The stage retains base lighting. Apply the 930× dome gain to reproduce the daylight review in Kit.
- [Address](../examples/omniverse/rtx/address.png) and [downswing](../examples/omniverse/rtx/downswing.png) are original PNG captures. The uncaptioned swing movie contains all 104 inspection frames at 30 fps. Ticks 416–448 are shown at one eighth speed. The first 15 samples hold the same address pose. Each of the 90 distinct scene states produced distinct pixels. The four-section review includes a short hold at the finish.
- The [capture manifest](../examples/omniverse/rtx/captures.json) records 395 output images before video assembly, including 256 sharp shutter samples and 35 additional scene stills. It includes the image digest of the Isaac Sim container, frame times, plan hashes, PNG hashes, effective path-tracing settings and archive checksums. Gain is a multiplier of the USD dome intensity. Older runs in this set omit `panelGain` when it is 1. The lighting probes and overexposed trial are excluded from these totals.
- [Stage checks](../examples/omniverse/rtx/stage-checks.json) cover the full swing and eight impact stages rebuilt from the archive. [Native stream check](../examples/omniverse/rtx/native-quality.json) and [half-resolution stream check](../examples/omniverse/rtx/phone-quality.json) cover cadence, dimensions and compression. Keep the full raw render sequences in local scratch storage. The shareable outputs are videos, reference stills, editable geometry and synthetic inputs. [Sources and asset terms](../examples/omniverse/fidelity/maps/SOURCES.md) cover the maps.

## Reproduce a capture

Start with the [vision environment](VISION.md) and the [OpenUSD dependencies](SCENE-FIDELITY.md#rebuild-an-impact-stage). For a rerender, use the following commands in Bash at the repository root. The input archive contains synthetic training examples only. No access to the original recordings or a model is required.

```bash
mkdir -p private/rtx
unzip -q examples/omniverse/rtx/inputs.zip -d private/rtx
cp -R examples/omniverse/fidelity/maps private/rtx/
cp vision/omni_{pathtrace,render,stage,exposure,equipment,contact,golfer,apparel,tailor,lie,venue}.py private/rtx/
python - <<'PY'
import json
from pathlib import Path
from vision.omni_lens import native_capture

root = Path("private/rtx")
plan = native_capture(json.loads((root / "71.json").read_text()))
(root / "native.json").write_text(json.dumps(plan, allow_nan=False))
PY
```

Use an RTX host with Isaac Sim 6.0.1. Place the prepared folder at `/in` and use fresh writable paths under `/out`. From the Isaac Sim installation, render the selected cases. The [renderer](../vision/omni_pathtrace.py) starts a headless Kit session per call. Match the NVIDIA container digest in the manifest when possible. Renderer revisions, shader caches and hardware can change pixels.

```bash
export PYTHONPATH="/in:${PYTHONPATH:-}"
./python.sh /in/omni_pathtrace.py /in/71.json /out/swing motion --motion /in/swing.json --spp 12 --scale 2 --sky 930
./python.sh /in/omni_pathtrace.py /in/native.json /out/native burst --spp 12 --sky 930
./python.sh /in/omni_pathtrace.py /in/71.json /out/camera burst --spp 12 --sky 930
./python.sh /in/omni_pathtrace.py /in/80.json /out/bay look --spp 16 --scale 2 --sky 1.35 --projector 0.78 --panels 2.6
```

| Other look captures | Row | Dome gain | Samples per pixel | Scale | Extra options |
| --- | ---: | ---: | ---: | ---: | --- |
| Range | 0 | 800 | 16 | 2 | Default |
| Bunker | 25 | 710 | 16 | 2 | Default |
| Heavy iron | 89 | 930 | 16 | 2 | Default |
| Fairway miss | 72 | 930 | 12 | 2 | Default |
| Mat strike and miss | 7 and 8 | 1.35 | 16 | 2 | Same projector and panel options as row 80 |

The native plan doubles raster dimensions and focal pixels together. Its target rays and exposure times are unchanged. Half-resolution pixel labels cannot be reused directly. For local processing, copy the returned `native` directory into `private/returned/native`, then run the following from the repository root with FFmpeg, ffprobe and libx264.

```bash
cp private/rtx/native.json private/returned/native/plan.json
python -m vision.omni_phone private/returned/native private/decoded
python -m unittest discover -s tests -p 'test_omni_pathtrace.py'
```

For a fresh plan from the engine, follow [scene generation](SCENE-FIDELITY.md#generate-new-motion-and-labels) with `--review --fidelity --fit-reach`. Add `--motion-profile measured` on the 7 iron and `--motion` on the course swing to export `swing.json`. Exclude `answers.json` from the renderer and inference.

## Next field test

Film the same marked club, ball, mat and calibration board in the phone mode used by the app. Include a rigid edge moving through the field at a measured speed in both directions. This lets us check rolling shutter independently of blur. Capture synchronized views of more golfers, including left-handed players. Retain misses, partial swings and incorrect detections. Hold out complete sessions and locations following the [measurement standard](MEASUREMENT-STANDARD.md). Check camera transfer on matched real images before scaling the synthetic roster.
