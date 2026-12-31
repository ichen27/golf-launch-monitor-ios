# Checking visible club motion in portrait video

Use this offline check to find clips where a waggle, a passing clubhead or a shadow could be mistaken for contact. It searches an entire down-the-line clip for a moving shaft near a supplied ball center. Its output is a candidate frame and a projected line in image pixels. It cannot estimate club speed, club path, face angle, impact location or distance. The iPhone analyzer runs separately at 240 fps.

## Run privately

Install Rust, FFmpeg and ffprobe. Supply the local gallery containing `Clips.csv` and its MP4 paths, and the companion starter annotations. Use a fresh output path. Keep the JSON with the private footage.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- club-library /path/to/Swings-by-Club /path/to/Range-Swings/starter.csv /path/to/audit.json
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib video_club::library
```

The input join uses `shot_id`. Both CSVs must supply `shot_id,event_id,starter_set,view`. The gallery supplies `golfer,club,file`. The starter table supplies `source,group_id,portrait_width,portrait_height,ball_x_px,ball_y_px,clip_impact_frame,clip_frames`. Coordinates refer to the decoded upright portrait frame, with a zero-based approximate impact index. Each starter event may appear once. Keep alternate views of the same event together in any later training split. Reserve entire source videos for future confirmation.

Only the decoded patches enter detection. The supplied center determines where to crop. The visual marker is used for scoring. Club and source group the results. Neither the name of a golfer nor a published average, yardage range or club speed range is used in prediction. The reorganized gallery repeats prior range footage. Counting both collections would inflate sample size.

## Method

1. Scale each portrait frame to the equivalent of a 360-pixel width. Sample a 200 × 200 patch with ball center at (164, 176). The search expects the shaft to extend up and left from the turf.
2. Look for a line that changes against both neighboring frames, with evidence in each third of the line. Select the strongest frame above a minimum support of 1.5. The exported intercept is the line's x coordinate at y = 176. The slope gives leftward pixels per pixel upward.
3. Compare shaft evidence alone with a second rule that also requires the bright center to fade against the surrounding grass or mat. The final rule also checks local stability in the three frames from −5 to −3 and the three from +1 to +3. This uses future frames and cannot time a live trigger.
4. Count the top candidate as timely within one frame of the approximate mark, about 33 ms. Count missing readings as failures. Separately, check for any candidate at least six frames early, so the three-frame lookahead ends before contact. A clip may have both an early candidate and a timely peak.
5. Vary the ball-contrast probe by two pixels left, right, up and down with the shaft search fixed. A stable result must be timely at all five positions. This checks probe sensitivity only.

## Development replay

The library contained 199 views of 190 event IDs. The starter selection included 106 distinct events across 18 club sections in three approximately 30 fps sources. All 106 clips decoded. The following results count clips.

| Rule | Timely peak | Any early candidate |
| --- | ---: | ---: |
| Moving shaft alone | 19 | 106 |
| With ball disappearance | 75 | 32 |
| With disappearance and patch stability | 87 | 6 |

The stability check recovered 12 timely peaks and lost none. It returned 16 no-reads and three mistimed peaks. Of the 87 timely peaks, 84 had no early candidate and 86 stayed timely under the probe shifts. Results varied by source (31/45, 23/24 and 33/37). The audit found 10/10 timely 7-irons, 9/14 drivers, 2/8 2-irons and 0/2 5-woods. These small, uneven samples confound club selection and camera setup.

Frame inspection showed a dark clubhead hiding the ball at address on one source. Motion and fading brightness alone could incorrectly flag that moment. Some driver shafts were barely visible at the marked strike. The stability rule was added after reviewing these errors, so this is a development comparison. Verify on new sources with independent shaft and clubhead annotations before treating a well-timed peak as a correct track. Test delivery and flight on separate high-speed recordings with shot-specific reference measurements.
