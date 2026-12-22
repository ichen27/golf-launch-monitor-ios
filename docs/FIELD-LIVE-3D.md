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
python -m vision.field_live3d "$library" attempts.csv
```

Read each position and outcome separately. Omitted counts are zero.

- **attempts** includes every roster row. **unlinked** has no assigned
  recording. **missing_metadata** has an ID without exported metadata.
- **saved_metadata** counts linked records once, including saved misses.
  Behind can have a FullSwings sidecar, Lead a Strike burst and all three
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
