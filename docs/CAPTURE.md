# Measuring shot capture

Use the [setup and recovery controls](../iOS/README.md#capture-and-recovery) on a fixed iPhone. Enable diagnostics before starting a comparison. Include every intended swing during the collection block, even if the app never showed Ready.

## What the recorder does

The compressed history covers up to six seconds. Trimming starts at a keyframe. At the configured 240 fps target bitrate the payload alone can approach 54 MB. Actual memory also includes encoder buffers and pending writes. Monitor sustained throughput on the intended phone.

The original departure trigger checks a resting ball for a color change. It can now retain an armed placement through a gap of up to 100 ms. Establishing a new lock still requires stable samples. A separate detector samples a 30 × 29 grid near the last armed ball for up to 1.5 seconds after losing confirmation. Rapid local change with quieter frames before and after proposes a second window. With sound assist, a quieter movement needs an impulse within 90 ms. These experimental thresholds have no independent accuracy guarantee.

Signals within 300 ms are treated as one event. A normal departure takes priority when both agree. A motion candidate does not cancel primary tracking. Each saved automatic window ends about 220–230 ms after its own event, even if the decision was delayed. A backup fit more than 55 ms from the expected impact is withheld from play. Normal spin and foam rules still apply. Manual and overflow recordings have no scoring path.

## Reproduce the checks

Run the iOS suite with the player and fixtures described in the [recorder instructions](../iOS/README.md). FlightTests covers short stalls, overlap, audio agreement, limited history, delayed trimming, clip decoding and existing foam and practice cases. RecorderTests/testStartWithEmptyZone checks the live recovery button in the simulator.

With the project's Python development dependencies installed, run:

```sh
python -m unittest discover -s tests -p 'test_impact_signal.py'
bash ci/run.sh
```

For the offline comparison in [vision/impact_signal.py](../vision/impact_signal.py), center a 120 × 120 crop on the tee with the resting ball at (60, 90) in 960 × 540 analysis coordinates. Supply the final 116 frames of each saved 240 fps clip as RGB or BGR byte arrays. Call `changes(crop)` for each clip and `compare(training_traces, binary_labels, evaluation_traces)` for a chronological split. Keep evaluation labels outside fitting. The function returns binary flags for the pulse, logistic regression and a 64-tree ensemble. Only the pulse is used on the phone.

In one private development session, fitting on the first 67 clips and scoring the next 68 retained all 13 time-matched impacts with each method. The pulse and logistic model flagged one additional clip each. The tree model flagged none. On 35 previously readable foam examples the pulse retained 29, logistic regression 13 and trees 19. Those examples test retention only. The existing departure trigger stays active for soft shots. No experimental classifier weights or private recordings are distributed.

The Swift pulse alone flagged all 51 time-matched impacts and one other clip when scanning the final 116 frames of all 135 recordings. This test supplied the stored ball position. It cannot measure initial lock, camera interruptions or the 26 reference swings absent from the movies. The new capture rate on live swings remains unknown.

## Field protocol

1. Record a separate continuous reference or have an observer mark every intended strike and practice swing. Mark block boundaries and clock offsets. Match by time before inspecting speed or club values.
2. Alternate wedges, irons, hybrids, woods, drives and soft foam shots. Include waggles, blocked balls, rapid replacements, deliberate misses and noise from nearby bays. Compare sound off and on in separate blocks. Change only one setting at a time.
3. Join log events by watch and shot ID. Use UTC seconds for reference matching and camera seconds for frame spacing. Camera and encoder drops are cumulative per watch. Record time spent waiting, stalled, paused, writing and analyzing. Verify that each claimed capture contains contact and enough outbound frames to inspect.
4. Report automatic video captures per intended strike, manual recoveries separately, valid launches, false clips per hour, duplicate or false scores, and maximum queue depth. Split by setup and club. Preserve no-reads. Retest a frozen configuration on new days before reporting a reliability target.
