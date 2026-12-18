# Review a seven-iron swing on one neutral golfer

This study fits one faceless golfer to a right-handed seven-iron motion. A charcoal suit, a visor and pale gloves keep attention on the golfer’s posture, grip and club. The model and skeleton share the same poses. The shared video library is unchanged.

## What to inspect

Open the exported HTML in a WebGL browser. It carries the complete scene, motion and Three.js license offline. The neutral golfer opens in **Model**. Switch to **Skeleton** to see the same frame as joints and vectors. The textured variant still opens in Skeleton. On the neutral model, **Trail** shows the most recent 145 milliseconds of clubhead motion. Tap to expand to the full path and again to hide it. **Plane** and **Body** toggle anatomical and club guides. Drag to orbit, switch to the down-the-line camera, scrub or step frame by frame. The ten buttons mark the address, backswing, return, impact, release and finish positions.

Select **Grip** and choose **Underside** to see the trail little finger overlap the lead index and middle fingers. Switch to **Skeleton** in this view and pick a joint to inspect the length and world direction of its incoming link. The opening slider is a separate 31-position articulation test. It pauses playback. Returning to the swing restores the closed hands. The info panel exports the full hand data and motion CSV.

| File | Contents |
| --- | --- |
| Rig.usdc | Standalone animation, 21 body nodes including both wrists and 48 new hand nodes, visible joint markers, guides and a reference club |
| Fitted.usdc | The same skeleton with the study golfer and weighted finger surfaces. Keep this file beside Rig.usdc and assets/ |
| hand_frame.json | Parents, closed positions, lengths, grip-local directions and the opening exercise |
| animated/Iron.usdc | Intermediate paired body and rigid equipment for the closed swing, browser preview and studio plates |
| events.json, shot.json, capture.json | Ordered keys, replayed launch and calibrated virtual cameras |
| audit.json | Shaft centreline crossings, shaft radius clearance at the head, wrist offsets, forearm and palm angles, shoe and sole height, sampled sphere gap |

The wrist is shared between the body and each hand. Each thumb has a carpometacarpal joint, knuckle, interphalangeal joint and tip. Each long finger has a metacarpal base, knuckle, two interphalangeal joints and a tip. A node count includes endpoints. It does not imply an equal number of independently observed rotations.

## Reproduce privately

Use Python 3.13 with the project requirements, Pillow, usd-core 26.11 and scikit-image 0.26.0. The numerical tests run without recordings. Tests that require OpenUSD should be run with the optional dependencies installed.

```sh
python -m pip install -r requirements.txt Pillow usd-core==26.11 scikit-image==0.26.0
python -m unittest discover -s tests -p 'test_swing*.py'
```

For the fitted study, start from a private development trajectory exported by vision.omni_library with time_s and joints_m. The numerical controls are tuned to one normalized recording. Supply the [iron template](VIDEO-CLUBS.md) in ASSETS. The procedural golfer needs no photographs or body textures. The asset slot is named blue_R.usdc for compatibility with the existing paired export. Use a new working directory and output names. The following commands assume the repository root is on the Python import path.

```sh
mkdir -p Study/assets
python -m vision.swing_mannequin Study/assets/blue_R.usdc
python -m vision.swing_source "$TRACK" normalized.npz
python -m vision.swing_fingers Study/hand_frame.json
python -m vision.swing_grip "$ASSETS/7i_R.usdc" Study/assets/7i_R.usdc --gloves
python -m vision.swing_axis normalized.npz Study
python -m vision.swing_skeleton Study > Study/skeleton-check.json
python -m vision.swing_bind Study > Study/binding-check.json
python -m vision.swing_audit Study
npm install --prefix .venv/orbit --ignore-scripts --no-save three@0.160.0 playwright-core@1.56.1
python -m vision.swing_orbit Study/animated/Iron.usdc Study/events.json .venv/orbit/node_modules/three Iron.html --shot Study/shot.json
```

For a two-angle slow-motion film, set CHROME_PATH to an installed Chromium executable, install FFmpeg with libx264 and run the following commands. Use only your own trusted offline HTML. The capture script relies on this viewer's controls and should be used with the matching version. Playback holds the key positions and samples more densely near contact. The signed time readout keeps the animation clock.

```sh
NODE_PATH="$PWD/.venv/orbit/node_modules" node vision/swing_studio.cjs Iron.html film
python -m vision.swing_film Review.mp4 film
```

The recording starts with a camera move around the closed hands. The swing appears in synchronized front and down-the-line views. The recorder also produces film/Positions.jpg, a six-pose sheet at one scale. Add `--test` to the Node command for a short camera check. Use `vision/swing_film.cjs` in a separate output directory for the bare skeleton and the finger opening exercise.

## Compare two revisions

Export the motion CSV from both viewers. Use the same normalized take, strike key and sample rate. The comparison uses the two models’ actual joint positions. It checks turn and bend angles, wrist positions relative to the shoulders in units of arm length and modeled speed at and around the strike. Results measure the fit to the motion used during development. The reported speed of 28.3 m/s was a fitting target. A centered difference of the viewer’s clubface tracker can differ slightly from one evaluated at the ideal strike point.

```sh
python -m vision.swing_fidelity normalized.npz previous.csv revised.csv fidelity.json
mkdir -p comparison
NODE_PATH="$PWD/.venv/orbit/node_modules" node vision/swing_compare.cjs Previous.html Iron.html paired
python -m vision.swing_film comparison/Review.mp4 paired
```

The recorder uses one camera and a shared clock. Both exports must be trusted neutral golfer viewers. Add `--line` for a down-the-line comparison or `--test` to inspect only the phase markers. Use fresh output directories.

The shaft angles use the front view to guide the early hinge and wrap. The finish allows the pelvis and shoulders to follow the recorded turn. The forearms, shoulder tilt and handle roll adapt to the fixed two-hand grip. The lead elbow folds farther than the source at the finish. Ball speed, elevation and horizontal direction replay the launch values for this take. The animation does not solve impact dynamics.

For the earlier [textured golfer](VIDEO-GOLFER.md), copy the original blue_R.usdc, blue.png and eyes.png into the assets folder instead of running swing_mannequin. Omit `--gloves` to keep a skin tone on the trail hand. Regenerate the club, hand landmarks and motion together. Old wrist anchors do not fit the revised hands.

For separate studio inspection, put vision/swing_stage.py beside vision/video_club_render.py on an Isaac Sim machine. With the Isaac Sim Python interpreter, run `swing_stage.py Study plates --probe --size 800 --spp 20` to sample four positions per camera. Inspect an actual key using `python -m vision.swing_review Study plates Inspection.png --still 324 --views angle line`. The full studio compositor needs the entire capture schedule. The WebGL capture runs without a GPU service.

## Geometry checks

The head check bounds the handle and shaft with a cylinder using the widest measured shaft assembly radius. It tests the projected head triangles that overlap the axial extent at each sampled pose. Positive clearance is a lower bound for those surfaces at those instants. Review any warning in 3D since whole triangles can extend beyond the end of the cylinder. The other body regions have a centreline check only.

The body uses one continuous sleeve and torso surface and a separate pair of fitted trousers. The sleeve follows the shortest rotation between consecutive arm axes to reduce twisting at the shoulder. The two glove meshes use separately weighted finger chains in Fitted.usdc.

The forearm check compares elbow-to-wrist direction against the ray from that wrist to the mean of the index, middle, ring and little finger knuckles. An angle greater than 90° points the palm back toward the elbow. Review the maximum, its frame and the number of reversals for each side in audit.json. A pass only rules out that failure. The metric combines several axes and does not validate anatomical wrist flexion, thumb placement or grip pressure.

## Assumptions and limitations

- Body motion is guided by one inertial recording from [MultiSenseGolf](https://doi.org/10.7910/DVN/LCCLLW). The 240 Hz animation clock includes interpolation. Shoulder and pelvis rotations, lean, wrist targets and the club motion are retargeted or constructed. The hand-line crossing sets the timing origin. The clubface is fitted to the ball there. No force plate or measured finger motion is implied.
- World coordinates are metres, Y up, +X along the target and +Z toward the ball. In the grip frame, +Z points up the handle to the butt and +Y faces the curled fingers at address. Mirroring these coordinates swaps the visible thumb and finger sides.
- The gold guide passes through the centre of the face grooves at the designated strike, parallel to the target and shaft. Its pitch is measured in the down-the-line projection. The full shaft elevation can differ. Zero offset at impact is by construction. [Nesbit's analysis](https://www.jssm.org/hf.php?id=jssm-04-499.xml) and [Coleman and Rankin](https://pubmed.ncbi.nlm.nih.gov/15966340/) motivate displaying the trajectory separately from a fixed guide.
- The joint chains drive the finger surfaces. The swing maintains the grip throughout. The browser uses a rigid copy of the closed hands for playback. Fitted.usdc has separate weights for the fingers. Changing characters requires a matching bind pose, joint mapping, skin weights, reach and contact checks. Regenerate or hide static inspection guides after editing animation keys.
- Check colour, timing, grip, joint angles and interaction from multiple views. A centreline test cannot prove finite-radius or between-frame clearance. These outputs measure geometric consistency. Use independent observations before treating the motion as training or evaluation truth. Keep recordings, participant metadata, private exports, videos and licensed assets out of the public source tree.

For the same motion in a practice bay with a reconstructed phone camera, see the [range camera study](RANGE-CAMERA.md).
