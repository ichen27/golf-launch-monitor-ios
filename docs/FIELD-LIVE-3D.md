# Check a live 3D field session

Follow [the setup guide](LIVE-3D.md) and log every intended swing in order,
including practice swings. After capture, link a row to a recording only if
you can verify its UUID. Leave the last column empty for an untriggered or
uncertain attempt. Keep extras in a separate log. Pair TrackMan exports
separately.

Start with the [33-attempt sheet](../examples/benchmark/live-3d-attempts.csv).
It schedules five 7-iron shots, five driver shots and a practice swing
per position. Keep missed triggers. Remove any scheduled swings that you
did not attempt and add rows for extra swings.

Alternatively, save a UTF-8 CSV like this one. Example UUIDs are fictitious.

```csv
attempt,position,outcome,capture
1,lead,strike,5A544233-5AA7-4144-83F3-7722EA0ED915
2,trail,strike,
3,behind,control,
```

Use one local library at a time. Supply the guest `Documents` directory
or one `Library/Application Support/Golfers/<UUID>` folder. Preserve the
original Swift uppercase UUID folder names. Only JSON metadata is read.

```bash
cargo run --locked --manifest-path rust/lead/Cargo.toml -- field-live3d "$library" attempts.csv
```

Read each position and outcome separately. Omitted counts are zero.

- **attempts** includes every roster row. **unlinked** has no assigned
  recording. **missing_metadata** has an ID without exported metadata.
- **saved_metadata** counts linked records once, including saved misses.
  Behind can have a FullSwings sidecar, Lead a Strike burst and a
  matching FullSwings review video, and all three
  positions a SwingScope shot. Duplicate roster matches and conflicting
  evidence stop the audit. A metadata file cannot prove video survived.
- **live3D**, **ball_setup** and **weights:** followed by a SHA-256 digest
  count native reports, reported Ball calibration and detector versions.
  **missing_weights_id** counts native reports without a fingerprint.
  Compare the digest to [the build record](NATIVE-SWEEP.md).
- Of saved records, **read** requires an explicit native launch or an
  automatic Behind launch triple. **no_read** requires a native issue.
  **unknown** includes incomplete exports and Lead bursts with only a
  computed fit. The audit ignores manual Behind reanalysis. A control
  with a read needs inspection for a false launch.
- **committed** counts captured game strokes with matching IDs and no
  mulligan. A pending stroke needs the matching session receipt. A missing
  session for a pending stroke yields **game_unknown**. Other records
  lacking a committed score give **no_commit_evidence**. An estimated
  flight or saved launch can exist without a score.

This measures coverage against a roster. It cannot determine launch error,
detect unlogged events or establish why a trigger was missed. Keep this
report separate from [the standard launch benchmark](LAUNCH-BENCHMARK.md).

## First session with Main

Use [the 1× Lead guide](LEAD-MAIN.md) and the Lead rows of the [attempt sheet](../examples/benchmark/live-3d-attempts.csv). Include an impact-free practice swing. Keep every miss and no-read in order. Recheck friction on the stand and repeat setup after any movement.

## First session with the Ultra Wide camera

> Historical 0.5× procedure for the archived build. The remaining Ultra Wide instructions and checks below apply only to old recordings.

Use this [24-attempt roster](../examples/benchmark/lead-ultrawide-attempts.csv)
for a first comparison. It schedules five shots and one practice swing per
setup. Log only attempts actually made. Record the actual club, tee gap,
ball, lighting, device orientation and TrackMan order separately. Leave
every untriggered swing on the roster with an empty capture field.

1. Choose **Play → Shot Lab → Lead side → Set up with ball**. Select **Regulation**. Check for **Ultra Wide · 240 fps · Experimental**. AR mat scan switches to Main.
2. Mount the phone across from you, slightly ahead of the ball and clear of the swing. Turn the top edge left, aim about 45° down and level the long edge within ±1.5°. Use bright, even light. Leave two thirds of the view open toward the target.
3. Place one white ball directly on the mat. Tap its center if needed and let the height lock. Tap **Align target** and mark the two ends of one long mat edge in order toward the target. Select 7 iron and **On mat**. Tap **Start Shot Lab**. Check **0.5× · 240 fps** and wait for **Ball locked · Ready** before each shot.
4. After the first shot, use the session menu to save and exit. Check **Sessions → Saved impacts** for the burst and **Clips** for a playable movie. Repeat ball setup and target alignment on return. Keep the mount fixed. Check the lens again after any interruption.
5. Finish the 7-iron block. Then try Driver at 35 and 40 mm if available and finish with 7 iron on a low tee. Choose the club first. Reopen the club picker and select **Tee → Apply** with the actual gap from mat to bottom of ball. Use **On mat** for zero. Dimple remembers each club’s gap. Rename the attempt if you use a different height.
6. For each practice control, leave the ball still and swing clear. Record any false read. Repeat with a second color or light level only after the baseline. Use new attempt IDs for extra swings.

This first set measures feasibility. It cannot establish performance across players.
Use an independent session for accuracy claims after tuning. Keep test sessions
out of the training archive until their predictions and evaluation are frozen.

## Pair Lead attempts with TrackMan

For the [0.5× Play setup](../iOS/README.md#lead-at-05-and-240-fps),
keep the Strike directory and the matching FullSwings directory under
the same library root. To check movies, install FFmpeg with ffprobe on
your path. Run the optional check against the original attempt roster.
Use a fresh output filename so a later check cannot overwrite labels.

```bash
cargo run --locked --manifest-path rust/lead/Cargo.toml -- field-live3d "$library" attempts.csv \
  --lead-pairing private/lead-pairing.csv
```

The CSV keeps every Lead row in roster order, including controls, no-reads
and missed triggers. The last two columns are blank. Use the original
TrackMan session and measurement IDs only when an independent event log
or video confirms the pair. Leave ambiguous matches blank. A recording
timestamp alone cannot establish a match. Keep the worksheet private
and separate from model inputs.

For each 0.5× burst the check compares the size of frames.gray with the
burst timestamps. It checks the movie's UUID, session, lens, encoded
packet times and saved clock. The last stationary sighting anchors both
clocks. It can precede contact. **aligned** means each burst timestamp
matches a movie packet within 0.5 ms. **partial** means one or more
matching times are missing. Check gaps separately even with aligned
video. These tests do not check image quality or prove ball visibility.

**not_requested**, **missing**, **interrupted**, **unreadable** and
**missing_clock** leave the shot in the coverage counts. A movie alone
cannot establish a launch. A mismatched identity, conflicting lens data
or a clock that disagrees with its own movie stops the check.

## Replay the Lead trigger on synthetic training clips

Use a completed Lead render export with its manifests and full-range
H.264 videos. This reproduces the historical 0.5× study. Use the
[1× Main protocol](LEAD-MAIN.md) for current Lead work. From the
repository root, with Swift, FFmpeg and the Rust `lead` command on PATH, run

~~~bash
mkdir -p /tmp/lead-check
bash iOS/Tools/strike-audit.sh /tmp/lead-check/strike
lead lead-trigger-audit "$RENDER_ROOT" /tmp/lead-check/strike \
  /tmp/lead-check/train-trigger.json --split train
~~~

Use a new output path for each snapshot. The audit checks the split and
asset hashes, then replays each eligible clip twice through the live
Swift trigger. The default box is centered at (320, 270) on the 960 × 540
grid. The centered run uses the projected resting ball rounded to a pixel
to approximate a successful tap. It excludes Home. Reserve the test split
for a locked candidate.

Both runs use a square search zone, a fixed 45° tilt and zero roll. Each
37-frame clip gets 33 copies of the first frame for lock and 18 copies of
the last for release. Chroma is upsampled from the smaller training video.
The report counts triggers, stationary false alarms and availability of
12 frames before departure and 24 after. The distinct_source_ticks field
shows how many of the 37 output ticks came from the original clip. These
counts describe acquisition with simulated setup and timing. They cannot
establish live camera readiness, launch accuracy or the app's read rate.
