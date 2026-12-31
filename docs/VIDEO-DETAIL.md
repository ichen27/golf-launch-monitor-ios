# Review a swing on a textured golfer

This offline extension produces three outdoor comparisons and a separate indoor phone study. The private delivery includes the edited 21-joint OpenUSD animations, the sampled contact report, camera choices, rig examples and movies. No player build, model training or live tracking changes are involved.

For the separate one-swing skeleton, detailed finger chains and optional skin binding, see [Review one iron swing as a skeleton](SWING-AXIS.md).

## Prepare a swing

Use the Rust and OpenUSD tools, body tracks and equipment from [the paired-club export](VIDEO-CLUBS.md). Preserve an unchanged earlier copy. Replace the six body files and add the four PNGs from [the golfer build](VIDEO-GOLFER.md). Read [the fitting guide](VIDEO-REFINE.md) for motion and arm controls. The shared skeleton is metrically identical across the three appearances. A different body shape needs its own reach, clothing and socket checks.

1. Run the paired export and geometry review with the new clothes. Put the sorted union of the flagged handle and exposed shaft keys into an optional space-separated CSV column named `detail_keys`. Check the strike separately. The corrective pass rejects strike keys.
2. Export into a new folder. The local search ranks changes to wrist position, club orientation and elbow swivel. It tests up to 256 candidates per marked key against skinned upper-body triangles. It retains the previous pose if no candidate passes. Re-run the independent validator after every swap. A clear centreline can still leave clipping between the shaft surface and skin or during interpolation.
3. Use [the contact screen](VIDEO-PHONE.md#geometry-checks) to check a chosen ball location. For an early overlap at setup, try a small `address_backoff_mm` and inspect the full swing. Preserve the strike. Retain a correction only after checking attachment, body clearances, timing and reversals again. Treat the remaining contact flags as a review queue.
4. Keep recordings, group identifiers, marks, comparison videos and all recorded-motion derivatives in private storage. Treat the status of each source and its derivatives separately from the [graphics licenses](VIDEO-GOLFER.md#source-record-and-scope). Keep all views and derivatives of a common golfer, recording or swing together when designing a future test.

## Recreate an outdoor render

The render directory contains only the necessary `animated` and `assets` files, `views.json`, `maps` and the runtime modules. The camera fits the original square crop at a reference plane through the golfer. The distances are chosen priors. Depth, camera roll, lens distortion and exposure remain uncertain. Each camera uses a 36 mm square aperture with focal length set to match that crop. See [project scale](GOLF-SCALE.md) for physical conventions. The 201 × 190 mm rectangular course blocks approximate tournament signage in these shots. They are separate from the round course markers used in the game.

The sky uses [Limpopo Golf Course](https://polyhaven.com/a/limpopo_golf_course) by Dimitrios Savva and Jarod Guest under [Poly Haven's CC0 license](https://polyhaven.com/license). Put the [8K HDR](https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/8k/limpopo_golf_course_8k.hdr) in `maps/limpopo_golf_course_8k.hdr`. Verify SHA-256 `37756099ba97728a0ef82cd5dcd647e8a8a0842da636f42da0b77e6e736f177b`. Copy the two Grass001 maps from the [surface set](../examples/omniverse/fidelity/maps/SOURCES.md). Dome intensity includes the [earlier RTX daylight gain](OMNI-RTX.md). The three settings vary the orientation, light, boundaries, turf and props. Backgrounds approximate a venue type. No surveyed course or spectators are reconstructed.

Starting from the original comparison camera dictionaries, write the new views locally. All distances are metres. The velocities are illustrative initial speeds in m/s. The 42.67 mm ball is tangent to a fitted face plane at the indexed strike. This construction can miss actual head geometry. Check the mesh and never substitute these launches for shot measurements.

Call [`render::course_view`](../rust/lead/src/video_club/render.rs) with the path to `animated/<ID>.usdc`, the original camera JSON and the corresponding options object below. Save the three returned views keyed by ID in `views.json`. Set `sky_pitch` to −6 for H005 after fitting.

```json
{
  "H069": {"setting":"green","seed":11,"distance":12.5,"azimuth":84,"light":1.04,"tint":[1.22,1.07,0.71],"speed":48,"launch":18},
  "H064": {"setting":"practice","seed":21,"distance":11,"azimuth":24,"light":0.92,"tint":[1.07,1.26,0.91],"speed":51,"launch":16},
  "H005": {"setting":"tee","seed":26,"distance":9,"azimuth":-146,"light":1.08,"tint":[1.21,1.36,0.82],"speed":66,"launch":11}
}
```

The [indoor study](VIDEO-PHONE.md) also requires a room package. Run beside an approved local Kit `render.run` service with distinct output folders. To prepare stages offline, replace `--kit-port "$PORT"` with `--prepare`.

```sh
lead video-club-render /in /out/test --kit-port "$PORT" --venue course --probe --spp 10
lead video-club-render /in /out/outdoor --kit-port "$PORT" --venue course --spp 20 --size 800
lead video-club-render /in /out/detail --kit-port "$PORT" --venue course --probe --grip --spp 28 --size 800
```

Inspect the probe before the full capture. The optional grip inspection centres a 48 cm window at the animated grip. Changing the viewpoint can expose wrist seams and occlusions. It provides a geometric inspection only. The fixed hands move with the club throughout.

Copy the frames and capture manifests back before ending the rental. Follow the [comparison instructions](VIDEO-CLUBS.md) locally. Match the source key, version, camera and crop in each panel. Keep the indoor film separate because it compares **different swings** aligned at their respective estimated strikes.

## Validation

Run the project checks with `bash ci/run.sh`. With OpenUSD installed also run `cargo test --locked --manifest-path rust/lead/Cargo.toml --lib video_club::`. The private run uses the projection audit with 30 development marks across three swings and 13 marked head locations. Head checks heavily favour one driver clip. Weak perspective isolates motion changes. Pinhole scores include the selected camera distances. Neither score establishes 3D accuracy. Use fresh, synchronised views and independent club measurements for that test.
