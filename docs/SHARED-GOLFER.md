# One golfer across the range, practice room and simulator

Use the same right-handed golfer, both hand meshes, grip, seven-iron, motion and three camera positions for all matched comparisons. A venue supplies the surfaces, props, lights and ball finish. The range uses white, the home room uses orange and the simulator uses yellow. To isolate a lighting or surface effect in a future training experiment, also hold the ball finish, rendering engine and shutter model fixed.

The versioned range rig anchors each comparison. Both indoor OpenUSD stages reference the same golfer, equipment and ball mesh. They use the range cameras relative to the hitting surface. The [original Blender study](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cec19469e8f970729d14cfdd648ba89f1b41f364) shared a live collection across Home and Bay.

Use [the coupled four-scene reference](OMNI-FULL-SCENE.md) for new comparisons. The following steps produce source assets for the [earlier four-location capture](OMNIVERSE-VENUES.md) and the two-renderer baseline.

## Reproduce with private study assets

Use Rust, the native OpenUSD `usdcat` executable and the reviewed outdoor study folder containing `shot.json` and `Scene`. Keep the player, motion, footage and generated stages private. The following commands run from the repository root. Choose fresh output folders for `ROOT` and `SETS`. `BLEND` is the preserved Indoor.blend and `EVALUATED` is the original Scenes directory containing Home and Bay, each with Set.usdc and maps. Keep Rig, Range, Home, Bay, Ball.usdc, equipment.npy, both top-level stages and check.json together when relocating the package.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- shared-rig "$OUTDOOR" "$ROOT/Rig" --range "$ROOT/Range"
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- omni-interiors "$BLEND" "$SETS" --evaluated "$EVALUATED"
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- shared-scenes build "$ROOT" "$SETS"
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- shared-scenes check "$ROOT"
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib venue::indoor::
```

Open `Home.usda`, `Bay.usda` or `Range/Views.usda` in an OpenUSD viewer. The archived import verifies the precise Blender file, evaluated scene layers and textures before reuse. The controls `--home-gain 3.5`, `--bay-gain 5` and `--projector 1.2` reproduce the archived intensities. The original Blender dependency graph has already been evaluated in these layers. This command cannot evaluate arbitrary edited Blender modifiers.

For a new or edited room, use Blender's Universal Scene Description export. At the chosen frame, select only static meshes and lights. Exclude Player and cameras, both active balls, animated objects and hidden objects. Apply modifiers and export Z-up in metres, without animation or external layer references. Include Preview Surface materials and relative texture files with distinct names. Save `Home.usdc` and `Bay.usdc` in one directory. The Rust importer also accepts .usda or .usd and evaluated JSON plus NPZ mesh bundles. Use that directory as the first argument to `omni-interiors`, omit `--evaluated`, and specify `--home-gain 1 --bay-gain 1` to preserve already-scaled lighting. The projector override uses the `Color` shader under `Woven_impact_screen`. Check that name and the exported texture paths before comparing lighting. Fresh renders can differ from the historical Cycles images.

## Validation and scope

- SHA-256 pins the golfer, equipment, swing and shot. Explicit hand, shaft and head transforms preserve the attachment chain through USD import. The rigid hands stay fixed on the handle. Finger movement and grip biomechanics are outside this check.
- The range export verifies the original world transforms for every tick. In the first export, all 21 skeletal transforms matched at all 593 ticks. The original Blender check found at most 0.00052 mm of difference against the range bounds at five poses. The Rust check reopens both stages, verifies camera calibration and visibility, checks all 593 equipment transforms and compares five sets of deformed bounds across all 27 meshes.
- The historical review used Cycles indoors and Omniverse on the range. The optional offline Rust API `lead::venue::indoor::shared::review::shared_archived` requires a local Kit service for new renders. Lighting, exposure integration and materials can change appearance. The historical Behind framing crops part of the clubhead on 20 of the 61 samples, clear of the strike. Indoor free flight stops after 50 ms to avoid passing through furniture. No bounce is modeled.
- The [previous Trail experiment](TRAIL-ROOM.md) used empty room plates and a procedural simulator as separate controls. Those earlier measurements remain historical. This change covers matched rendering only. It does not retrain a detector or change iPhone behavior.
