# Dimple · Coastal Kit

Open [the current gallery](index.html) from this checkout. The first three cards cover grass around the ball, the seven cuts and turf detail during flight and landing. Choose **Show original** on either grass comparison to see the previous version from the same camera. For the current components use the editable [Unity project](../../Unity/README.md) from this revision. The standalone 0.6.0 downloads below predate the grass and [iPhone display](../../iOS/README.md#unity-graphics-in-swingscope) updates.

[Standalone 0.6.0 gallery](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/Coastal-Kit.html) · [0.6.0 prefab package](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/CoastalKit.unitypackage) · [Standalone 0.6.0 inventory](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SwingScope-assets.json) · [Checksums](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SHA256SUMS.txt)

Open the downloaded HTML in a browser. Search for a feature such as sand or a file such as `Cypress sprig.png`. Open a card for both views, setup notes and Unity paths. **Export list** saves the visible entries as JSON. **Keep** and **Revise** are personal review marks stored in this browser. Use **Export notes** before replacing the file or changing browsers. Browsing works offline. Source links and downloads need a connection.

![Library showing a tree, sculpted bunkers and water](library.jpg)

## Reuse a piece

* **Prefab** — Import the complete package into a Unity 6000.3.12f1 URP 17.3.0 project. Drag a model from `Assets/CoastalKit/Generated/Prefabs` into your scene. Its record lists the builder and the assets referenced by the prefab. One unit represents one yard. For metres, use a parent scaled uniformly to 0.9144. See the [placement guide](../../docs/TOUR-RANGE.md#coastal-kit) for sky, water, trees and terrain cutouts. Visual models alone do not supply gameplay or collision rules.
* **Component** — Extract the editable project and open its [Unity folder](../../Unity/README.md). These entries describe systems such as turf shading, surf and camera motion. Start with the indicated source and inspect its related files in the project. The full project includes the prefabs and supporting scripts. Keep them together when adapting these systems.

Source links and the project download follow the main branch by default. A gallery packed with `--source-ref` links directly to the specified commit. Check the [asset notices](../../Unity/Assets/CoastalKit/SOURCES.txt) and [third-party terms](../../docs/TOUR-RANGE.md#third-party-assets) before redistribution.

## Reuse the grass on another layout

Start with [LinksTerrain](../../Unity/Assets/Tour/LinksTerrain.cs) for a mapped course or [TourGround](../../Unity/Assets/Tour/TourGround.cs) for a procedural one. The [layout comparisons](../range/layouts/README.md) show the two approaches in play.

1. Create the material with `LinksStyle.Land(layout)`. Upload canopy shade and extended rough distance in mesh channel 1 (UV2) and the original signed cuts in channel 2 (UV3). Keep the fourth cut specific to the layout. It carries tee boundaries on Pebble Beach and water boundaries on the practice grounds. [Links.shader](../../Unity/Assets/Tour/Links.shader) uses these inputs for the mowing pattern, green surround and distant texture.
2. For the native player, make a [TurfSurface](../../Unity/Assets/TurfSurface.cs) when building the terrain. Order columns eastward and rows southward, with the same triangle diagonal as the rendered mesh. Supply heights, water level and `cover.z` in scene units. The cut callback takes world X and Z and returns signed distances outside the green, bunker and maintained turf, then clearance from water, all in yards. Use 1 scene unit per yard on the ranges and 0.9144 on Pebble Beach.
3. Reuse one [CloseGrass](../../Unity/Assets/CloseGrass.cs) mesh under an unscaled world root at the origin. After positioning the ball and camera, set `_GolfBall` and call `Update(surface, eye, ball)` as in [GolfTurf](../../Unity/Assets/GolfTurf.cs) and [TourWorld](../../Unity/Assets/Tour/TourWorld.cs). Use the wide landing option when following from the Tour impact camera. Switch the surface when the layout or hole changes. Hide the grass when leaving and release the mesh and material at teardown. The Web player uses the shared turf material and planted scenery without this mesh.
4. Check the tee, landing, edge of the green, sand, shoreline and overhead map. Inspect the background while the camera moves. Check ball size with **SwingScope → Validate golf scale** and measure frame time on the phone with recording active. Keep the original contours and physics responsible for lie and shot outcomes.

## Daylight

The gallery shows the kit under the [game lighting](../../Unity/README.md#shared-scenery). In the full project, set Daylight Warmth on LinksStyle before starting the scene. The package alone defaults to neutral. To enable the same warm tint for its sky and vegetation in another project, call `Shader.SetGlobalFloat("_LinksWarmth", 1f)` when setting up daylight. Reset it to 0 when leaving the scene. The terrain shader and sun controller live in the full project.

## Maintain the library

1. Search the gallery before adding another variant. Keep editable sources, Unity `.meta` files and notices together. Save hand-edited variants outside `Generated` before rebuilding the kit.
2. Edit [catalog.json](catalog.json). For a prefab, use the exact prefab name and the filename of its editor builder without the extension. Assign the prefab in the Coastal Library and add [two isolated captures](../../docs/TOUR-RANGE.md#coastal-kit) in `views`. Keep earlier comparison frames under `views/previous`. For a project component, list its source and related files relative to `Unity/Assets`, plus two in-game views relative to `examples`. Add an optional `previous` pair in matching order for a comparison. Explain how to reuse the piece and any constraints.
3. From the repository or extracted project root, run these commands with stable Rust and Cargo.

```sh
cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --update
cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --check
cargo test --locked --manifest-path rust/course/Cargo.toml --bin kit
cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --json > SwingScope-assets.json
cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- > Coastal-Kit.html
```

4. Open `examples/kit/index.html` locally or use the packed HTML. Inspect changed views and test search. Commit [catalog.js](catalog.js) with the edited records, captures and sources. To distribute a gallery tied to a particular version, start from its clean, pushed checkout and run `cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --source-ref "$(git rev-parse HEAD)" > Coastal-Kit.html`. Before a prefab release, update the download version in the gallery and documentation. Validate the exported Unity package in an empty project and publish matching downloads.

The index records the primary Unity GUID and a revision derived from the listed sources, metadata and serialized kit dependencies. The test suite checks registered files, previews, prefab coverage, shared Links renderer coverage and stale indexes. New systems outside those paths need explicit registration. Review visual accuracy whenever the artwork changes.
