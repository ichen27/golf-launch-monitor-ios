# Golf grip geometry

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
