# SwingScope asset library

[Standalone 0.6.0 gallery](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/unity-golf-v0.6.0/Coastal-Kit.html) · [Unity package](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/unity-golf-v0.6.0/CoastalKit.unitypackage) · [Current project](https://github.com/ichen27/golf-launch-monitor-ios/archive/refs/heads/main.zip) · [Standalone 0.6.0 inventory](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/unity-golf-v0.6.0/SwingScope-assets.json) · [Checksums](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/unity-golf-v0.6.0/SHA256SUMS.txt)

Open the downloaded HTML in a browser. Search for a feature such as sand or a file such as `Cypress sprig.png`. Open a card for both views, setup notes and Unity paths. **Export list** saves the visible entries as JSON. **Keep** and **Revise** are personal review marks stored in this browser. Use **Export notes** before replacing the file or changing browsers. Browsing works offline. Source links and downloads need a connection.

![Library showing a tree, sculpted bunkers and water](library.jpg)

Open [index.html](index.html) from a checkout for the current inventory, including the [iPhone shot display](../../iOS/README.md#unity-graphics-in-swingscope). Version 0.6.0 predates the integration.

## Reuse a piece

* **Prefab** — Import the complete package into a Unity 6000.3.12f1 URP 17.3.0 project. Drag a model from `Assets/CoastalKit/Generated/Prefabs` into your scene. Its record lists the builder and the assets referenced by the prefab. One unit represents one yard. For metres, use a parent scaled uniformly to 0.9144. See the [placement guide](../../docs/TOUR-RANGE.md#coastal-kit) for sky, water, trees and terrain cutouts. Visual models alone do not supply gameplay or collision rules.
* **Component** — Extract the editable project and open its [Unity folder](../../Unity/README.md). These entries describe systems such as turf shading, surf and camera motion. Start with the indicated source and inspect its related files in the project. Those files are curated starting points, not a standalone dependency bundle. The full project already contains the prefabs.

Source links on cards follow the main branch. The [versioned release](https://github.com/ichen27/golf-launch-monitor-ios/releases/tag/unity-golf-v0.6.0) preserves the matching snapshot. Check the [asset notices](../../Unity/Assets/CoastalKit/SOURCES.txt) and [third-party terms](../../docs/TOUR-RANGE.md#third-party-assets) before redistribution.

## Daylight

The gallery shows the kit under the [game lighting](../../Unity/README.md#shared-scenery). In the full project, set Daylight Warmth on LinksStyle before starting the scene. The package alone defaults to neutral. To enable the same warm tint for its sky and vegetation in another project, call `Shader.SetGlobalFloat("_LinksWarmth", 1f)` when setting up daylight. Reset it to 0 when leaving the scene. The terrain shader and sun controller live in the full project.

## Maintain the library

1. Search the gallery before adding another variant. Keep editable sources, Unity `.meta` files and notices together. Save hand-edited variants outside `Generated` before rebuilding the kit.
2. Edit [catalog.json](catalog.json). For a prefab, use the exact prefab name and the filename of its editor builder without the extension. Assign the prefab in the Coastal Library and add [two isolated captures](../../docs/TOUR-RANGE.md#coastal-kit) in `views`. Keep earlier comparison frames under `views/previous`. For a project component, list its source and related files relative to `Unity/Assets`, plus two in-game views relative to `examples`. Explain how to reuse the piece and any constraints.
3. From the repository or extracted project root, run these commands with Python 3.13.

```sh
python3 examples/kit/pack.py --update
python3 examples/kit/pack.py --check
python3 -m unittest discover -s tests -p 'test_kit_catalog.py'
python3 examples/kit/pack.py --json > SwingScope-assets.json
python3 examples/kit/pack.py > Coastal-Kit.html
```

4. Open `examples/kit/index.html` locally or use the packed HTML. Inspect changed views and test search. Commit [catalog.js](catalog.js) with the edited records, captures and sources. Before a kit release, update the download version in the gallery and documentation. Validate the exported Unity package in an empty project and publish matching downloads.

The index records the primary Unity GUID and a revision derived from the listed sources, metadata and serialized kit dependencies. The test suite checks registered files, previews, prefab coverage, shared Links renderer coverage and stale indexes. New systems outside those paths need explicit registration. Review visual accuracy whenever the artwork changes.
