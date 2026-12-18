# Review a recorded swing with a club

This optional extension to [the body animation library](VIDEO-SWINGS.md) fits a rigid club and two closed hands to each selected real-time take. The exported golfer is a stylised reference rig. A club model is a proxy for the equipment class. Each source remains private review material pending rights and quality checks. The iPhone tracker, game and training sets are unchanged.

See [Textured golfers, outdoor views and an indoor phone comparison](VIDEO-DETAIL.md) for the later review pass.

## Playback

Keep `assets` beside `animated`. Open `animated/ID.usdc` as a whole stage and play keys zero through `frames - 1` at the authored rate. Both top-level prims are required. The golfer has a 21-joint skeleton bound to `/Golfer/ClubAnimation`. The hands, grip, shaft and head move together under `/Equipment`. The hand sockets on the reference rig are mirrored for left-handed play. For a different body, solve both arms again with the new bone lengths, fit the cuffs and check every pose. Scale or rotation changes to one root alone break the attachment.

The files use metres, Y up and a common ground plane. Inspect at integer keys. A player interpolating the skeleton and club separately can separate the wrists between keys. No ball, ball launch, divot, shaft flex or individual finger motion is simulated. Avoid treating the nominal strike as a measured contact or the face orientation as a label.

## Reproduce a fit

Use Python 3.13 in a separate environment from Isaac Sim. These commands assume a private `Motion` directory from the previous export, reviewed inputs under `inputs`, and a fresh output folder. The private export also includes prebuilt assets, so the first two generation commands can be skipped when copying that folder.

```sh
python -m pip install -r requirements.txt usd-core==26.11 scikit-image
python -m vision.omni_grasp grasp.npz
python -m vision.video_club_assets Clubs/assets grasp.npz
python -m vision.video_club_export Motion/motions inputs/labels.csv inputs/cameras.json inputs/directions.json Clubs
python -m vision.video_club_validate --folder Clubs --base Motion --out QA
python -m vision.video_club_dynamics --folder Clubs --out QA --name dynamics
python -m unittest discover -s tests -p 'test_video_club*.py'
```

Use the same base revision for solving and validation. Keep the inputs, outputs, original clips and clip-level reports outside Git. For a new selection, take the real-time rows of `Motion/shortlist.csv`, keeping the ID, source filename, source bounds, grouping, frame count, fps, club, view, top and strike keys. Add the following fields.

| Field | Meaning |
| --- | --- |
| hand | R or L, reviewed for the displayed footage |
| variant | pine, blue or coral |
| model | Driver, 3W, 7i or PW |
| assignment | How the proxy was selected, particularly for ambiguous shot labels |
| events | Empty or four space-separated local keys for toe up, mid backswing, mid downswing and mid follow-through |
| review_keys | Optional space-separated keys for a first pass on observed geometry issues |
| recheck_keys | Optional keys for secondary, smaller corrections after review |

Start with the two review fields empty. Inspect the validation report and the motion flags. Mark local keys for correction, excluding the indexed strike, and regenerate in a fresh folder. Review the resulting clips visually. The solver explores wrist position, shaft direction, grip rotation and elbow swivel under joint reach, head clearance and neighbouring-frame constraints. Some corrections necessarily change the hand path. Compare the new motion against a previous export with `--compare QA-before/dynamics.npz`.

## Source observations

An authorised local dataset can provide a new fit. The root contains `delivery/Motion`, the matching `observations` landmark cache and `source` videos. Supply a JSON mapping of clip IDs to full source pixel dimensions in width, height order.

```sh
python -m vision.video_club_camera --shortlist Dataset/delivery/Motion/shortlist.csv --motions Dataset/delivery/Motion/motions --observations Dataset/observations --sizes inputs/sizes.json --min-elevation-deg 2 --out inputs/cameras.json
python -m vision.video_club_observe Dataset inputs/directions.json --review review.json
```

The optional review JSON has a `reject` dictionary of IDs to candidate keys or `"all"` and a `marks` dictionary of IDs to manual marks. Each mark has a zero-based local `key`, pixel pairs `grip` and `shaft` toward the head, optional `head`, and a `confidence` between zero and one, excluding zero. Pixels start at the top left. Check short, blurred and occluded lines against the source.

The camera is a weak-perspective fit to landmarks. The elevation floor is a display choice. Image lines constrain shaft direction only when visible. Phase timing, a club-specific address and delivery pose, arm reach, depth, roll and temporal smoothing fill the gaps. The ground constraint can move the pelvis and the wrists. The index distinguishes supplied and accepted directions. Residuals on fitted directions measure agreement with those inputs. For an independent test, reserve golfers and all related recordings before any tuning, calibrate cameras and label the club and hands separately.

## Render and compare

Prepare a render folder with only the required relative assets, animations and `views.json`. Keep source imagery, the identity index and annotations on the local machine. Each view is keyed by motion ID and supplies the fitted `right`, `up`, `toward`, `center`, `scale`, the square crop's `crop_center` and `side_px`, and the local `top` and `impact` keys. Use the Python launcher in an already configured NVIDIA Isaac Sim environment. The tested render used 6.0.1, a single L40 and path tracing with motion blur off.

```sh
./python.sh /work/video_club_render.py /work/selection /out/probe --probe --spp 10
./python.sh /work/video_club_render.py /work/selection /out/results --spp 20 --size 800
```

The probe renders setup, top, indexed strike and finish. Inspect framing before a full run. The complete output has one PNG per key and a capture manifest. The renderer evaluates skinned points at each key and transforms both character and equipment to the same Z-up world. Comparison crops can cut off the club. The studio uses a long lens to approximate the fit. It does not reproduce a phone sensor or the recording environment.

On macOS, install Pillow, OpenCV and FFmpeg with libx264. The comparison uses Avenir Next and Menlo. Run locally with the source files available by their original basenames. Substitute IDs from the rendered selection.

```sh
python -m vision.video_club_compare --index Clubs/index.csv --views Clubs/views.json --source Dataset/source --renders results --ids H069 H064 H005 --label 'Omniverse RTX' --out review.mp4
```

The comparison uses the same animation key and source frame for each panel, with a slower repeat around the indexed strike. Repeated frames add no temporal detail. The validation checks rig geometry, club rigidity and selected shaft and handle centreline crossings. It cannot certify surface clearance, true finger placement, contact, speed or physical accuracy. Preserve source groups and permissions described in the [body library](VIDEO-SWINGS.md) for every derivative.
