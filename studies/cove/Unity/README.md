# Cypress Cove Unity capture

This sequence uses Dimple’s rolling practice range in the [Unity 6000.3.12f1 WebGL player, version 6](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/arc-replay-v6). The [explorer](../../../Unity/Assets/ArcReplay.cs) renders the environment and hides the game ball and tracer. The exported poses let a comparison apply the same ball and tracer to both views. These images do not measure iPhone graphics or frame rate.

## Reproduce the views

Install Google Chrome with WebGL 2. Download and extract `arc-replay-v6.zip` from the release above. Use the extracted folder containing `SHA256SUMS.txt` and `Build`. The script verifies the manifest and its files before opening a temporary loopback server and a separate browser window.

From the repository root with Python 3.13, use a fresh output directory outside the checkout.

```sh
python3.13 -m venv ../.venv-cove
. ../.venv-cove/bin/activate
python -m pip install numpy playwright==1.56.0
python -m unittest discover -s studies/cove/Unity
python studies/cove/Unity/capture_web.py ../arc-replay-v6 ../cove-views
```

Append `--stills` to capture only the four inspection views. For poses alone, run `python studies/cove/Unity/cove_camera.py ../cove-views`.

## Match the shot

- `frames.json` pairs each frame with an eye, aim and ball centre in yards, with X right, Y up and Z downrange. The field of view is vertical in degrees. The camera starts at the standard tee pose and tracks the ball from a custom offset.
- `0000.jpg` through `0263.jpg` span 11 seconds at 24 fps. The stock 158 mph driver starts at frame 36. Its [sampled flight](driver.json) takes 5.398 simulated seconds and plays over 6 seconds here. First contact occurs at 235.51 yards in frame 180. A straight illustrative bounce and roll extending the preset with [fairway coefficients](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/GolfFlight.cs) stops at 247.44 yards in frame 240. This is a synthetic graphics study.
- `stills.json` lists the cameras for `tee.jpg`, `bunker.jpg`, `green.jpg` and `water.jpg` in that order. Camera samples repeat across runs. Wind and water animation use the browser clock and can differ.

The [study input](driver.json) preserves the full-power Driver entry in [Cove.json](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/Resources/Cove.json) and its 2,650 rpm spin from [Pebble.json](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/Resources/Pebble.json) at revision `10fc881`. Later changes to the gameplay solver produce a different carry. The camera tests compare all 264 generated poses against the [published track](../media/frames.json).
