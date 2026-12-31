# Score saved regulation comparisons

Use a private, frozen copy of the phone’s records. Each saved shot lives at `RECORDS/<UPPERCASE-UUID>/shot.json`. Prepare a blind index from the complete attempt log, including controls and attempts with no saved shot. Keep reference readings and outcomes in a separate [scoring roster](MEASUREMENT-STANDARD.md). Give both files the same dataset, version, split, event IDs and views.

```json
{
  "schema": 1, "dataset": "session-a", "version": "1",
  "mode": "live", "split": "dev", "stage": "saved",
  "rows": [
    {"event_id": "1", "view": "trail", "shot_id": "D9CA7900-DC33-43B5-8C52-E4593ABEAD47"},
    {"event_id": "2", "view": "trail", "shot_id": ""}
  ]
}
```

Use `dev` or `test` and one row per event and view (`behind`, `trail`, `lead`, `close`). Replace the example UUID with the actual shot ID. An empty ID means no saved shot. A supplied ID must resolve to a matching regulation record. The export refuses duplicate IDs, extra index fields, demo or foam captures, and existing output files.

```sh
M=rust/ios-tools/Cargo.toml
cargo run --locked --manifest-path "$M" -- measurement-saved private/Records private/inputs.json private/saved.json --run build-1
cargo run --locked --manifest-path "$M" -- measurement-score private/roster.json private/saved.json
cargo test --locked --manifest-path "$M" -- blind_
```

Only the original [sharedImpact snapshot](../iOS/App/SharedImpactCapture.swift) contributes readings. Candidate predictions, separately saved optical checks, editable analyses, reference notes and game values stay out. Recorded estimated spin is inferred. Only Trail and Lead can supply recorded optical spin. Lead projections use `projected_face_deg` and `edge_mm`. Behind delivery marked inferred stays inferred. Other Behind delivery has unknown support because the frozen snapshot lacks `visibleClubFrames` and confidence can be nominal.

`no_shot`, `no_shared_impact`, `missing_launch` and `partial_launch` describe availability in this export. A missing comparison leaves trigger and gameplay outcomes unknown. The scorer checks completeness against the independent roster. Keep all files private.
