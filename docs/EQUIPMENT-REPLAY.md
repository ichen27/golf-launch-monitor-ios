# Equipment in TrackMan and OpenUSD reviews

Start with the [verified release and pinned Arc Lab checkout](OMNI-FULL-SCENE.md#individual-trackman-flights-in-omniverse). The private library has the single top-level field `setups`, an array of complete equipment configurations. Arc Lab validates all entries and computes every contact, flight and roll. These replays are for review only. Keep the library, row map, measurements and review outputs outside Git and training directories.

## Choose equipment before examining outcomes

Each setup identifies a specific head, shaft and ball. Use unique, stable setup IDs. Keep component IDs and the `evidence` categories accurate. `measured`, `fitted` and `illustrative` are declarations by the person preparing the setup. Dimple records them without validating the physical measurements. A matching club name alone cannot identify which head or ball was used.

The pinned Arc Lab checkout supplies two fictional drivers in `examples/equipment.json`. For a sensitivity check, use these IDs with two eligible Driver rows from one export. Replace the example row numbers with the one-based data rows in your source file. This declares a hypothetical assignment.

```sh
mkdir -p "$OUT"
cat > "$OUT/equipment.csv" <<'CSV'
source,row,setup_id
1,9,wide-soft
1,11,compact-firm
CSV
lead trackman-replay "$SCENES" "$ARC_LAB" "$OUT/driver-check" "$EXPORT" \
  --golf-study "$ARC_LAB/examples/equipment.json" --setup-map "$OUT/equipment.csv"
```

- Source is the one-based export number in command-line order. Row is the one-based stroke or CSV data row within that file. Keep export ordering fixed. Use the original row even if earlier attempts failed.
- An explicit map selects the listed eligible rows. Other eligible rows appear in `Excluded.csv` as `no_setup_assignment`. Missing, duplicated, ineligible, unknown and club-mismatched assignments fail. A missing club delivery can still have a launch path when the normalized record and club are valid.
- Without a map, Dimple uses the unique setup for each club name. Multiple matches require explicit IDs. Other clubs appear as `unsupported_setup_club`. The export requires at least one eligible match.
- The optional six-column header is `source,row,setup_id,normal_rad_s,toe_rad_s,up_rad_s`. Enter all three rates or leave all three blank. Use independent **pre-contact** head rotation in rad/s from [calibrated markers](IMPACT-MEASUREMENT.md#keep-observation-and-prediction-separate). Transform the measured rate into the head's center-face normal, toe and up axes before writing it. Blank rates use the setup's shaft assumptions. Values of zero explicitly specify zero rotation. Never add post-contact rotation, ball readings, smash factor or endpoint corrections.

[TrackMan reports face angle and dynamic loft at the strike](https://www.trackman.com/blog/club-data-definitions). On the TrackMan path, Dimple therefore sets `curvature.frame` to `strike` on a compiled copy of the selected setup. The solver can then recover the center frame without adding the face curvature a second time. A raw launch uses the selected ball and any air or ground settings, skipping the head and shaft. The club path uses only delivery data and the chosen setup.

A delivery outside the supported domain, including a normal load beyond the supplied compression curve, retains a no-read in the club column. The independent launch replay still requires a supported ball and ground contact. Unsupported flight-only inputs or invalid profiles stop the export.

## Inspect the output

- `Replay.csv` retains the setup ID, simulated radius in meters, face frame and pre-contact rates when supplied. Each path starts tangent to the same mat, including when the library contains multiple ball sizes.
- `Review.json` records the engine, profile and optional map hashes, component IDs, evidence and counts per setup. A mixed-radius collection has a null overall radius. Check `excluded` and `club_status` before reporting coverage.
- For an equipment library, `ClubContact.json` maps shot numbers to `setupId` and the complete simulated club `event`. Inspect the normal rebound, compression estimate, angular response and energy budget separately. Only shots with an accepted club simulation are included. The exported velocities and loss are simulator results.

For the fixed seven-iron release swing, use a library containing a compatible `7 Iron` setup. This review respects the setup's chosen face frame. Its input is a scene delivery. A driver setup cannot be substituted into the seven-iron animation.

```sh
lead material-review "$SCENES" "$ARC_LAB" "$OUT/iron-check" \
  --golf-study "$LIBRARY" --setup-id "$IRON_SETUP_ID"
```

To run the routing, impact and OpenUSD checks with those dependencies installed, use the following commands.

```sh
ARC_MATERIAL_CHECKOUT="$ARC_LAB" node --test tests/material_replay.test.mjs
ARC_MATERIAL_CHECKOUT="$ARC_LAB" LEAD_PACKAGE="$(dirname "$SCENES")" \
  cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- flight::indoor::material:: --include-ignored
```
