# Measuring shot capture

Use the [capture controls](../iOS/README.md#capture-and-recovery) on a fixed iPhone. Logging starts automatically with each live watch, even before Ready. Playing a demo, opening setup and browsing old shots do not start a watch. During practice there is nothing to mark after a miss.

## What happens to each swing

| What Dimple sees | What it keeps | Effect on play |
| --- | --- | --- |
| An automatic trigger with a valid result | Shot video, measurements, source, timing and shot ID | First playable result ends the turn |
| A trigger without a usable result | Shot video when the write succeeds, shot ID and analysis status or error | No score, monitoring can continue |
| A likely swing with insufficient evidence for a measurement | A review-only clip if the camera has the event in its buffer and the write succeeds | No score or change of turn |
| No trigger, but sudden motion, lost lock, a rejected impact or a returning ball | A possible-miss entry and a short silent video when encoded frames and storage permit | No shot or score |
| No signal at all during live monitoring | A time-stamped grayscale view of the selected zone, including quiet periods | No shot or score |
| A pause, alignment failure or unavailable camera | Watch boundaries and available reasons for stopping | No footage during the gap |

A possible miss can be a waggle, pickup or shadow. The app cannot confirm a physical strike from an empty log, a dark frame or a camera gap. The separate evidence archive never enters the shot history. **Keep last 6s** optionally puts a longer video in the regular review library.

## Review videos in history

The camera can preserve evidence without assuming that a strike occurred. Count independently verified strikes, saved videos and usable measurements separately. An unconfirmed video could be a pickup or a practice swing.

- **Trail** uses the existing motion signal from the zone timeline. Two recent scans must agree on one stationary candidate within the box or one grid cell beyond it. An isolated pulse must be followed by at least two clear scans. A return, replacement, normal recording or stale scan cancels the request. After 700 ms the recorder can copy compressed frames into the session as a review video. This check never changes the calibration or arms the launch tracker. A confirmed departure retires the old tee position so a follow-through cannot reuse it.
- **Lead** can keep a landscape movie if the ball stays absent through the 120 ms return check, the mat is exposed and multiple outgoing sightings support motion away from the ball. A valid burst takes priority. The movie uses the last stationary ball time as a playback hint. The alignment requirements for live capture still apply.
- **Behind** can keep a review video for a gap longer than 60 ms and at most 350 ms if the last confirmed ball disappears and the mat stays clear. A fresh lock is required for the next measurement. A gap in the video is still a gap in the evidence.

These checks apply to live regulation capture. They use no extra microphone access. Review videos in session history are separate from the rotating diagnostics below.

## How the recorder works

1. **Placement and departure.** Two scans within three analysis pixels establish a candidate. The trigger requires a stable ball for 160 ms. A change of at least 35 in any RGB channel for three frames starts a possible departure. It checks for a visible rim, obstruction and three return frames to reject brief occlusions. A verified placement survives gaps up to 100 ms. Before lock, the limit is 40 ms.
2. **Visual backup.** For up to 1.5 seconds after the last armed position, Dimple looks for a brief movement on a 30 × 29 grid around the ball. A sample changes when any color channel differs by more than 45. Each changed sample contributes four area units. A peak needs at least 250 units and at least three times the larger of the surrounding median levels. The comparison spans 21 frames at 240 fps or 11 at 120 fps.
3. **Optional sound.** A visual peak of 140–249 units can qualify if an impulse occurs within 90 ms. This requires microphone permission and starts off. Audio samples stay out of the files.
4. **Buffer and timing.** The encoder keeps up to six seconds in memory. At 240 fps that can approach 54 MB of compressed data plus encoder and write buffers. The recorder gives a simultaneous departure priority and suppresses overlapping triggers within 300 ms. It trims from a decodable keyframe to about 220 ms after departure or 230 ms after a backup event, for at most two seconds. It keeps watching while earlier clips are written and analyzed.
5. **Scoring and capacity.** Backup fits more than 55 ms from the expected impact are withheld. The usual launch, spin and foam club-quality checks still apply. Three analyses may be outstanding. Two additional review writes can run before a full queue pauses capture. Manual and overflow saves have no scoring path.

## Driver capture

Select Driver before the swing and check the displayed gap under the ball. The camera records the selected club and tee clearance in millimeters. A height change clears the old placement and preserves the video buffer. The shot retains its selection even if another club is selected during analysis.

- During live regulation driver placement, a shadowed lower edge can leave a short white patch. After checking its shape and contrast, Dimple ignores a second candidate directly beneath it. This prevents a colored tee from winning the placement scan.
- At 240 fps a regulation driver departure needs a motion peak within 90 ms. A slow obstruction alone logs `driver departure unconfirmed` and enters the automatic possible-miss check. It leaves the analysis queue open for the strike. Recovery can watch the last verified tee for up to 2.25 seconds after the last confirmation, until a new placement supersedes it. A swing without a visible pulse can still be missed. Other clubs, foam and 120 fps keep their existing trigger.
- The [driver launch check](PHONE-ACCURACY.md#driver-launch-recovery) can rescue a missing or implausibly slow ball reading. The log distinguishes `driver launch recovered`, `launch unscored` and `no read`. A valid ball launch can survive an unavailable club estimate.
- On a failed driver club reading, the tracker may use one more frame strictly before contact. It checks the sensor row time, requires at least six samples and limits predicted speed error to 8 mph on the retry. The model's uncertainty estimate is experimental. Both ball types use this retry. Foam still needs an accepted club simulation to score.

For a live check, use a continuous reference or a time-stamped launch monitor export. Include ordinary swings, slow takeaways, a few deliberate pauses, waggles without impact and changes back to irons. Record the gap and light level for each block. Count real strikes, saved impacts, usable launches, club readings and scored shots separately. Include missed strikes and count extra clips and false scores. A saved-clip replay cannot estimate how often a live camera misses the entire impact.

## Automatic evidence

- **Zone timeline.** Independently of the triggers, the camera samples the 200 × 200 square marked in 960 × 540 analysis coordinates. It stores a 100 × 100 grayscale view about 60 times a second. Each JPEG contains up to 120 tiles in 12 columns, left to right and top to bottom. Ending a watch flushes the partial sheet. Small, fast objects can vanish between samples.
- **Activity markers.** A pixel change of 32 grayscale levels counts as movement. A change in at least 50 of 10,000 pixels and more than three times the moving average creates a searchable marker, at most once per 300 ms. This sensitive marker helps find events even when no video qualifies.
- **Possible misses.** A separate nine-sample check looks for a central three-sample peak of at least 50 changed pixels and more than three times both surrounding three-sample medians. This or a tracker failure can request video. After up to 700 ms, a normal trigger within 300 ms suppresses the duplicate. Otherwise the app logs the event and tries to save up to two seconds of full-frame silent video ending about 450 ms after the signal. It only copies packets already encoded. A late encoder, pause or missing keyframe can shorten or prevent the video.
- **Storage.** The local **Dimple Diagnostics/Zone** and **Dimple Diagnostics/Possible misses** folders rotate their own oldest files at 768 MiB and 512 MiB respectively. This folder is excluded from device backup. The writer reserves 512 MiB of free space and limits pending work to three sheets and one clip. Busy queues or storage failures can leave gaps. Dimple logs failures where possible and warns during active play. It never deletes a shot to make space for diagnostics.

## Investigating a miss

In **Files → On My iPhone → Dimple**, the JSON lines in **Dimple-capture.jsonl** and **Dimple-previous.jsonl** form a rotating index. Keep both with the diagnostic folder. No uploads are performed by the recorder. Older entries can reference files that have rotated out.

1. Match a reference strike to the watch interval, accounting for the clocks' offset. Each row has a round, watch, event and UTC logging time. For delayed writes, use `frameUTC` estimated from the nearest preceding camera clock report. Frame delivery latency affects this estimate. Use `cameraSeconds` for ordering within the watch.
2. Follow `queued` through `video saved`, `analysis started` and the final result by shot ID. A no-read has different evidence from a missing trigger. A write failure can leave only a partial shot. Check trigger type, queue depth, stalls, frame and encoder drops, thermal readings, and disarm reason.
3. Find nearby `zone activity`, `possible miss` and `miss clip` rows. The clip's `value` is the signal offset in seconds from its first frame. For a silent interval find the `zone timeline` file and add each `offsetsMS` value to its first frame time in milliseconds. Review adjacent sheets when the event falls at a boundary.

## Reproduce the checks

Run the iOS suite with the player and fixtures described in the [recorder instructions](../iOS/README.md). FlightTests covers short stalls, overlap, audio agreement, limited history, delayed trimming, clip decoding, automatic logging without a placement, quiet and partial timelines, duplicate suppression, storage limits and existing foam and practice cases. RecorderTests/testStartWithEmptyZone checks the live recovery button in the simulator.

Use stable Rust from the repository root. The [original impact comparison](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/CAPTURE.md) records the earlier test command.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- anchored_threshold_and_fit_see_only_the_training_block
bash ci/run.sh
```

For the offline comparison in [the Rust impact signal module](../rust/lead/src/venue/flight_study/movie/acquire/sweep/native/signal.rs), center a 120 × 120 crop on the tee with the resting ball at (60, 90) in 960 × 540 analysis coordinates. Supply the final 116 frames of each saved 240 fps clip as flattened RGB or BGR bytes. Call `changes(&crop)` for each clip and `compare(training_traces, binary_labels, evaluation_traces)` for a chronological split. Keep evaluation labels outside fitting. The function returns binary flags for the pulse, logistic regression and a 64-tree ensemble. Only the pulse is used on the phone.

In one private development session, fitting on the first 67 clips and scoring the next 68 retained all 13 time-matched impacts with each method. The pulse and logistic model flagged one additional clip each. The tree model flagged none. On 35 previously readable foam examples the pulse retained 29, logistic regression 13 and trees 19. Those examples test retention only. The existing departure trigger stays active for soft shots. No experimental classifier weights or private recordings are distributed.

The Swift pulse alone flagged all 51 time-matched impacts and one other clip when scanning the final 116 frames of all 135 recordings. This test supplied the stored ball position. It cannot measure initial lock, camera interruptions or the 26 reference swings absent from the movies. The new capture rate on live swings remains unknown.

## Replay of the independent zone logger

A development replay used all 135 full-length saved videos from the same session. The test gave the logger each stored ball position as a proxy zone center and withheld all normal capture signals. The original zone centers were unavailable. It decoded every JPEG and counted 14,947 tiles across about 248 seconds, totaling 43.2 MB. The candidate test evaluated the signals only. Separate simulator tests checked silent movie writing and file retention.

| Signal within 300 ms of the expected event | Matched clips | Unmatched clips |
| --- | ---: | ---: |
| Sensitive activity marker | 51 of 51 | 40 of 84 |
| Isolated burst eligible for a diagnostic video | 49 of 51 | 0 of 84 |

The expected event was 220 ms before the last frame. Two unmatched clips had bursts elsewhere in the video. The two matched clips that missed the stricter check retained their activity markers and zone images. Searching all live footage will produce more opportunities for false alarms. This development replay cannot establish how many missing shots would be recovered, the live write rate, or the effect on heat and camera frame delivery.

## Field protocol

1. For a reliability study, use a separate continuous reference video or time-stamped launch monitor export. Check the block boundaries and clock offsets. Include every intended swing, even before Ready. Match by time before inspecting speed or club values.
2. Alternate wedges, irons, hybrids, woods, drives and soft foam shots. Include waggles, blocked balls, rapid replacements, deliberate misses and noise from nearby bays. Compare sound off and on in separate blocks. Change only one setting at a time.
3. Join log events by watch and shot ID. Use estimated frame UTC for reference matching and camera seconds for frame spacing. Camera and encoder drops are cumulative per watch. Record time spent waiting, stalled, paused, writing and analyzing. Verify that each claimed capture contains contact and enough outbound frames to inspect.
4. Report automatic video captures per intended strike, manual recoveries separately, valid launches, false clips per hour, duplicate or false scores, and maximum queue depth. Split by setup and club. Preserve no-reads. Retest a frozen configuration on new days before reporting a reliability target.
