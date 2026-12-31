# One golfer across the range, practice room and simulator

Use the same right-handed golfer, both hand meshes, grip, seven-iron, motion and three camera positions for all matched comparisons. A venue supplies the surfaces, props, lights and ball finish. The range uses white, the home room uses orange and the simulator uses yellow. To isolate a lighting or surface effect in a future training experiment, also hold the ball finish, rendering engine and shutter model fixed.

The source of truth is the versioned range rig. The USD range references it directly. Blender imports it once for both indoor sets. The two Blender scenes share the same live collection of player, equipment and camera objects. The ball centres start at 21.335 mm above a common ground plane. A 10.5 mm stance pad brings the home room floor under the feet up to the level of the mat.

Use [the coupled four-scene reference](OMNI-FULL-SCENE.md) for new comparisons. The following steps produce source assets for the [earlier four-location capture](OMNIVERSE-VENUES.md) and the two-renderer baseline.

## Reproduce with private study assets

Use Python with NumPy and OpenUSD, Blender 5.2 and the original outdoor study folder containing shot.json and Scene. Keep the folder private. The player meshes, motion, room study and packaged scenes are excluded from source control. Unit tests use small fixtures. To run them from a checkout without the private study, use `python -m unittest discover -s tests -p 'test_shared*.py'`. Tests that read USD require the pxr module.

Run from the repository root. Set OUTDOOR to the original study and ROOT to a new output path. Keep Rig and Range together when moving the export.

```sh
python -m vision.shared_rig "$OUTDOOR" "$ROOT/Rig" --range "$ROOT/Range"
blender -b --factory-startup --python-exit-code 1 -P vision/shared_scenes.py -- build "$ROOT"
blender -b "$ROOT/Indoor.blend" --python-exit-code 1 -P vision/shared_scenes.py -- check "$ROOT"
blender -b "$ROOT/Indoor.blend" --python-exit-code 1 -P vision/shared_scenes.py -- render "$ROOT" --out "$ROOT/Setup" --keys 4 --samples 14
```

Open Range/Views.usda in Omniverse or Indoor.blend in Blender. In Blender choose Home or Bay. The render command sets the correct orientation for each camera. Use a new output directory for each run. Select frames with `--keys 316 324 332` and cameras with `--views Trail Lead`. For the Behind comparison at 30 fps, sample every eighth tick from 4 through 484 inclusive. Impact is tick 324, the 41st image. The complete rig runs from 0 through 592 at 240 Hz.

## Validation and scope

- SHA-256 pins the golfer, equipment, swing and shot. Explicit hand, shaft and head transforms preserve the attachment chain through USD import. The rigid hands stay fixed on the handle. Finger movement and grip biomechanics are outside this check.
- The range export verifies the original world transforms for every tick. In the first export, all 21 skeletal transforms matched at all 593 ticks. The indoor importer bakes the equipment motion into the packed file. Before rendering, the check replays both scenes against the saved transform samples, checks camera calibration and ball timing, and compares deformed bounds for the 27 meshes at five poses. The largest coordinate difference against the original range bounds at those poses was 0.00052 mm.
- The private review reuses the verified Omniverse range frames. The two new sets use Cycles. Lighting, exposure integration and materials can change appearance. The original Behind framing crops part of the clubhead on 20 of the 61 samples, clear of the strike. Indoor free flight stops after 50 ms to avoid passing through furniture. No bounce is modeled.
- The [previous Trail experiment](TRAIL-ROOM.md) used empty room plates and a procedural simulator as separate controls. Those earlier measurements remain historical. This change covers matched rendering only. It does not retrain a detector or change iPhone behavior.
