# Golf grip geometry

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[The hand model](../vision/omni_hands.py) represents a right-handed golfer maintaining an overlapping grip. The gloved left hand sits closer to the butt. The right little finger rests over the left index finger. The left thumb runs under the fleshy base of the right thumb. Each digit has its own curved surface, with narrower tips and shallow changes of profile at the joints. A cuff on the lead hand and visible nails on the trail hand help distinguish them.

## Use in an OpenUSD stage

The rendering host needs NumPy and OpenUSD. In a flat Kit deployment import `omni_hands` directly. Both the existing procedural rig and a separate body with its original hands removed can use the same two meshes.

```python
from vision.omni_hands import attach_hands, wrist_targets

move_hands = attach_hands(stage, plan)
for tick, pose in enumerate(poses):
    # Update the golfer, tailoring and clothing before the hands.
    move_player(pose, tick)
    move_hands(pose, tick)
```

Use the same USD time code for all components. Omit the time code for live updates. The procedural path removes the old hand and watch faces, removes the old knuckle panels and refits the wrist ends of the forearms. It preserves the other material assignments. The club, ball, elbow targets and underlying motion samples remain unchanged.

The module requires the socket-to-butt span in `plan["length"]` and a pose with `socket`, `shaft` and `face`. Supply the socket position in Dimple world metres, the shaft direction pointing toward the butt, and the face basis with the normal in its first column. The grip origin sits 100 mm below the butt. The positive X direction follows the face normal projected perpendicular to the shaft. The stage conversion mirrors Dimple Y once.

For a separate body, trim its hands at `wrist_targets(pose, plan["length"])`. This returns two XYZ positions in Dimple world metres, left then right. The original on-shaft grip points are finger anchors. Using those as anatomical wrist centres would put the shaft through the wrists. Supply the corresponding elbow positions as `pose["elbows"]` in the same order and units to orient the cuffs. Without these positions, the updater uses procedural forearm rings when present and a generic elbow direction otherwise. Skin color comes from `plan["scene"]["golfer"]["skin"]` in linear RGB.

## Checks and limits

Run `python -m unittest discover -s tests -p test_omni_hands.py`. The OpenUSD case checks both the standalone and replacement paths, including animated transforms, obsolete face removal and material partitions. The other tests exercise digit clearance and wrist registration without a renderer.

In the private comparison, the smooth grip uses [a separate surface per hand](../vision/omni_grasp.py). Cross sections define finger bends and palm shape, including the thumb web. A 1 mm volume grid and smoothed surface extraction join the components while retaining an opening for the handle. The neutral scan ends at the forearm. The glove edge and a dark wristband cover the cut. The rubber grip radius is 14 mm, with winding extending to about 14.32 mm.

Run the [scan and grip checks](../tests/test_omni_scan.py) with scikit-image installed to check the winding direction and clearance at the blended triangle centres. With the private package supplied, the tests also check the shoes and sampled forearm vertices along the handle for all 205 motion poses and 128 additional shutter samples. A previous version of the scanned right forearm crossed the butt shortly after impact. That regression is covered by the pose check and a synthetic elbow crossing.

These are geometric checks of one synthetic swing. The grip stays fixed to the club during the swing. Wrist and forearm surfaces adapt to the elbow direction. Hand dimensions, overlap and finger bends are modeled assumptions. Local surfaces intersect at their joins. The checks do not establish exact soft-tissue contact, grip pressure, anatomical joint limits, full collision avoidance or a match to a specific golfer.

## Overlap and animated clearance

![Two angles on the modeled overlap](../examples/omniverse/grip.jpg)

This close-up is a Blender studio view of the procedural grasp. The overlapping little finger, covered lead thumb and lower trail index are based on the positioning shown in [Alex Elliott’s grip guide](https://www.golfmonthly.com/videos/golf-swing-tips/step-by-step-guide-to-the-perfect-golf-grip). [PGA instruction on grip styles](https://www.pga.com/story/get-a-grip-the-right-grip-for-you) illustrates why one grip cannot represent every player.

The smooth path now constructs both hands on one grid. Each volume is clipped against the opposing hand and an expanded shaft envelope before surface extraction. Nail caps follow local fingertip contours. The grip stays rigid and the cuffs bridge the motion to the forearms. Rebuild the local bake before use. The compact procedural fallback still uses separate finger strips.

The final mesh check found no transverse edge crossings between the two main hand shells. The nearest triangle centres in nine pad regions sit 0.076–0.082 mm above the 14.315 mm winding envelope. These are numerical distances to the outer cylinder. An individual winding groove can have a larger gap. The right little finger rests over the glove. The test excludes moving cuffs, nails and seam trims. Neither distance nor lack of crossings establishes real contact force.

The [motion library](OMNI-LIBRARY.md) also checks the grip during playback. Under linear matrix interpolation a 926.27 mm shaft briefly shortened by 13.39 mm between keys. The stage now interpolates the grip position and orientation with fixed offsets to the shaft and head. The ball rotates independently. Authored positions stay unchanged.
