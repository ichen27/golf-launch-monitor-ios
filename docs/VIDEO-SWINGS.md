# Using video swing animations

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

A motion ID selects a body movement independently of the character, environment, lens and light. The [timing study](OMNI-LIBRARY.md) changes the clock on an existing swing. This path instead fits each visible golfer to a common 21-joint skeleton. It does not modify the iPhone tracker, physics model or training inputs.

For paired hands and a moving club on the reference rig, use the [club animation and comparison workflow](VIDEO-CLUBS.md).

## Review a motion

In a private export, pick an ID from `roster.csv`, check its `index.csv` row and open `motions/ID.usdc`. Play from zero to `frames - 1` at the file's own rate. The Y-up stage uses metres. The skeleton is at `/Swing/Skeleton`, the local animation at `/Swing/Animation`, and the optional line display at `/Swing/Preview`. A BVH with the same ID uses centimetres, absolute pelvis translation, intrinsic ZXY rotations and Y up. Blender import settings are scale 0.01, forward -Z and up Y. Preserve the file frame rate.

A single ordinary video cannot establish the true 3D path. Each angle is a separate observation. Do not blend tracks as synchronised cameras without a common timebase, shot identity and camera calibration. Names, recording views and source families are private index fields. The body files contain a standard rig, with no face or image textures.

### Apply the motion to a compatible mesh

From the repository root, install stable Rust, FFmpeg with ffprobe, and the OpenUSD `usdcat` command. Supply new output paths.

```sh
cargo install --locked --path rust/lead
lead video-swing-bind character.usdc motions/G0995.usdc address.usdc
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib video_club::
```

The target must be skinned with one skeleton under a SkelRoot, in Y-up metres. Match the export's hierarchy, joint paths, order, unrotated T-pose axes and bone directions. Bind and rest transforms must agree. The overlay references the model by relative path, copies the local rotations and uses target offsets. It scales pelvis translation by the ratio of leg lengths. Keep the character file and its dependencies in place. Arbitrary characters, including rigs with extra bones or a different rest pose, need a separate retargeting pass. Recheck foot plants and wrist separation after changing proportions. The exports contain no articulated fingers, club, ball or collision event.

## Rebuild from an authorised archive

Keep the source, labels, observations and exports outside Git. Tracking uses the native MediaPipe Tasks 1.4.0 C library. Set `LEAD_MEDIAPIPE_LIB` to the shared library and `LEAD_SWSCALE_LIB` to the matching FFmpeg libswscale 10.1.102 for the original YUV conversion. The two Pose Landmarker task files are [Full](https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_full/float16/1/pose_landmarker_full.task) and [Heavy](https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_heavy/float16/1/pose_landmarker_heavy.task). On four archived takes the native tracker preserved presence at all 253 sampled keys. One take had late tracking drift with a maximum world landmark difference of 0.1885 m. Keep the archived observations for exact historical comparisons.

```sh
lead video-swing-pose "$SOURCE" "$OBS" full.task golfdb --annotations "$LABELS/golfdb.csv" --heavy heavy.task
lead video-swing-pose "$SOURCE" "$OBS" full.task hd --annotations "$LABELS/hd.csv"
lead video-swing-pose "$SOURCE" "$OBS" full.task comparison --annotations "$LABELS/comparisons.csv"
lead video-swing-library "$SOURCE" "$LABELS" "$OBS" "$EXPORT"
```

- `SOURCE` contains `Golf-Swings-HD/Index.csv` and `GolfDB-Swings-160px/Index.csv`, each with paths relative to its own folder. Keep the original index and annotation row order. The HD comparison films are split into annotated player windows. The chapter compilation is excluded.
- `LABELS/hd.csv` maps H plus the one-based three-digit source row to start, top, impact, end, left, top_px, right and bottom. Keys are zero-based and inclusive. Use -1 for an absent top or impact. Crop right and bottom are exclusive. Optional review, view, handedness and notes annotate the observation.
- `comparisons.csv` uses the same ranges plus filename, golfer, view and optional replay_group. C IDs follow this table's one-based row order. An explicit space-separated frame_map selects ordered poses for edited sequences with holds and reversals. Those play at an arbitrary 12 fps.
- G IDs use four-digit GolfDB IDs. The [GolfDB](https://github.com/wmcnally/golfdb) index supplies zero-based events. `golfdb.csv` contains only crop overrides and optional estimator choice. Credit for the source event labels goes to McNally, Vats, Pinto, Dulhanty, McPhee and Wong, *GolfDB, A Video Database for Golf Swing Sequencing*, CVPR Workshops 2019.
- Use an empty export directory per revision. Keep the optional private observation caches separate. They contain hip-relative XYZ in metres with converted axes, original pixel XY, visibility and presence per landmark. The tracker samples up to 72 evenly spaced keys plus the four frames on both sides of the top and impact, except for explicit playback maps. The fitter interpolates skipped frames, holds missing endpoints and smooths the motion. Resampling adds no evidence.

## Interpreting the index

All tracks start as `private_review`. The archive's source attributions do not document permission to train or redistribute. Keep rights decisions outside the pose score. Never count a new angle, playback edit, body or environment as a new independent strike. Keep every `split_group` together, including indirect links through shared source URLs. This can group unrelated attempts conservatively and cannot identify reuploads under different URLs. Confirm source identity independently before freezing splits.

`first_review` picks one candidate per golfer, even when only a partial exists. Check `manual_review`, `notes`, `speed` and `flags`. A missing event, an edited frame map, visibility below 0.5, coverage below 95%, more than two consecutive misses, hand excursion below 0.38 m, depth adjustment over 0.25 m, wrist fit error over 0.08 m RMS or a joint step over 100 degrees triggers review. These cutoffs are diagnostic choices. A chip may legitimately have little travel. Playback labels do not establish true speed.

The fitter normalises stance and proportions, constrains the two wrist centres to 105 mm separation, adjusts the pair around a nominal torso and solves two-link limb reach. It estimates neutral shoe pitch from the beginning, assumes level ground and pivots the reference shoe around its front edge. These assumptions can be wrong on slopes, partial clips and jumps. `max_clearance_shift_m` is the largest requested forward displacement of the paired target. The wrist and ankle errors compare against the adjusted targets. Neither those errors nor cross-format agreement measure accuracy relative to the recorded athlete. Review the skinned result independently before selecting a clip.
