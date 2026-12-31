# Golfers for recorded swings

Three generic adult golfers share the 21-joint Dimple swing rig. Each has a left-handed and a right-handed version. The material maps and fitted facial and limb geometry come from MakeHuman. Garments, hair, the visor and caps, footwear, cuffs, hands and club are modeled separately in Dimple.

| Asset name | Outfit |
| --- | --- |
| `coral` | Red polo, black cap, long dark trousers, black shoes |
| `blue` | Navy striped polo, white cap, beige shorts, white shoes |
| `pine` | Red polo, white visor, ponytail, dark skirt, white shoes |

## Open a golfer

Extract the whole archive and keep `examples` beside `assets`. Open `examples/blue_R.usdc` in an OpenUSD viewer that supports UsdSkel and UsdPreviewSurface. Go to time 0, frame the scene and enable the viewer's default lighting. The six example stages each show a **single synthetic address pose** holding a 7-iron. No recording or player motion is needed for those poses.

For an animated comparison, work on a copy of a [paired-grip library](VIDEO-CLUBS.md). Put the six golfer layers and four PNGs in its `assets` directory, preserving the existing club files and `animated` directory. Open a stage in `animated`, retaining both `/Golfer` and `/Equipment`. A golfer layer alone is in its rest pose and ends at the cuffs. The rigid hands travel with the equipment. Match the `_L` or `_R` suffix on both layers. A replacement preserves animation keys, metres and Y-up coordinates. Recheck each take for intersections after changing clothes or equipment.

## Rebuild from the upstream files

From the project root with stable Rust and OpenUSD `usdcat`, choose an empty output directory. The system archive is about 268 MiB. Only three skin maps from it are read. The script verifies source hashes before fitting. The optional `--grasp` argument adds the 7-irons and posed examples to the output.

```sh
cargo install --locked --path rust/lead
git clone --no-checkout https://github.com/makehumancommunity/makehuman.git makehuman-core
git -C makehuman-core checkout --detach a8bc2d54ff0ac92e78ff71431b1023eda42bf482
curl -fL https://files.makehumancommunity.org/asset_packs/makehuman_system_assets/makehuman_system_assets_cc0.zip -o system-cc0.zip
lead omni-grasp grasp.npz
lead video-detail-golfer makehuman-core system-cc0.zip Golfers/assets --grasp grasp.npz
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib video_club::
```

The second argument may also point to a directory with the original, unmodified skin maps named `blue.png`, `coral.png` and `pine.png`. This permits a rebuild from a local copy without fetching the upstream archive.

## Source record and scope

- The [MakeHuman graphics license, sections C and D](https://github.com/makehumancommunity/makehuman/blob/a8bc2d54ff0ac92e78ff71431b1023eda42bf482/LICENSE.md) and [CC0 text](https://github.com/makehumancommunity/makehuman/blob/a8bc2d54ff0ac92e78ff71431b1023eda42bf482/LICENSE.ASSETS.md) cover the [base mesh, seven shape targets, default weights, high-poly eyes, eye attachment data and brown eye map](https://github.com/makehumancommunity/makehuman/tree/a8bc2d54ff0ac92e78ff71431b1023eda42bf482/makehuman/data). The builder reads the data files directly. No MakeHuman application code runs or ships in the golfer pack.
- The [official system pack table](https://static.makehumancommunity.org/assets/assetpacks/makehuman_system_assets.html) lists the skin sets `middleage_african_male` (coral), `young_asian_male` (blue) and `young_caucasian_female` (pine) under `makehuman_system` with CC0. These are upstream asset identifiers. Each texture and source data file has a pinned SHA-256 digest in [`golfer/sources.rs`](../rust/lead/src/video_club/golfer/sources.rs).
- CC0 is a general copyright dedication. The source records do not include a separate AI training warranty. Dimple's geometry and code have their own ownership. The graphics licenses give no clearance for recordings, likenesses, audio or motion derived from recordings.

The anatomical surfaces stop under the clothing. Skinning uses at most two influences per vertex. The grip is a fixed model shared between outfits. When writing the paired stage, the coral texture selects a darker hand material using the approximate median colour of the last 110 mm of forearm. The shared equipment remains unchanged. The bare hand uses a constant colour and can still show a seam. Re-export the pair after a texture change. Hair and fabric follow joints without dynamics. Garment intersections and wrist seams can appear, particularly at large rotations. A matching wrist position alone cannot establish finger contact or biomechanical accuracy. The three looks share skeletal dimensions, so these variations do not establish coverage of different body proportions.
