# Club clearance and alternative tee lies

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

**166 of 252 synthetic attempts pass the ground check on their original lies.** The earlier equipment passed 125. For the other 86 attempts, the scene builder can render separate shots off a tee in a recessed mat strip. These variants all pass this geometry check. They change the setup and must stay separate in comparisons that require the original lie.

The check uses the [published schedule](../examples/omniverse/scenes/schedule.jsonl), the [fitted equipment](SCENE-FIDELITY.md) and the grouped [measured motion profile](OMNI-MOTION.md) for seven irons. It does not establish real contact accuracy, a correct launch model or eligibility for training.

## What changes

The former rear wall extended along the face normal. At address this placed the rear of a lofted club too far below the face. The review geometry keeps the face, ball, socket, grip, shaft, delivered velocity and event timing fixed.

- For irons and wedges, the blade and rim extend back along the nominal sole, using the reference loft less the bounce angle. Bounce defaults to an assumed 4° where the profile lacks a value. The separate cosmetic bounce patch is omitted.
- For three and five woods, the [revised shell](../rust/lead/src/venue/omni_stage/equipment.rs) follows a level rearward axis at the reference loft. The face plane and widths stay fixed. The original elliptical cross sections retain their heel-to-toe curvature, with an assumed gradual reduction in height of up to 16% toward the tail. The weight follows the local surface normal. Driver geometry stays unchanged.
- The [lie check](../rust/lead/src/venue/omni_stage/lie.rs) runs the [swept sole audit](OMNI-CONTACT.md) again with that geometry and the original surface. Only a remaining mat overlap can trigger a separate tee variant. The club trajectory and ball center stay in world coordinates throughout.

The original thresholds still apply at 0.25 ms intervals from −80 to +80 ms. Reject more than 2 mm of mat intrusion, 25 mm of soil intrusion or 40 mm in sand, and reject clipped contact intervals. The sampled proxy covers the blade and rim or lower shell. It omits small details such as the port rim, grooves and hosel. The approximate profiles and thresholds need validation with real equipment.

## Separate teed shots

A 720 mm wide replaceable hitting strip occupies the center of the mat. The stance stays on the original plane. The strip, backing, tufts and brush mark move together. A tee reaches from the new surface to the original bottom of the ball. The tee is a static support approximation. The simulation does not solve flex, collision forces or rebound.

The minimum insert depth in 5 mm steps must leave no more than 1.75 mm predicted overlap, allowing 0.25 mm below the mat threshold. The assumed maximum depth is 10 mm for wedges, 15 mm for irons and 25 mm for fairway woods. A driver starts on a 35 mm tee and allows up to 10 mm extra. Reject a variant if any low sole sample comes within 5 mm of the insert boundary, if no allowed setting suffices or if a fresh sweep fails. Never substitute an insert on grass or sand. These settings describe a proposed practice mat, without measurements from a real bay.

Of the 86 alternatives, 57 used a 5 mm insert, 22 used 10 mm, three used 15 mm and four used 20 mm. The maximum remaining intrusion across the 140 final mat scenes was 1.747 mm. The 86 corresponding flat-mat attempts are still excluded. A different lie can change real impact conditions even if the synthetic delivery stays fixed. A later study should collect independent shots on matched supports before comparing launch or strike estimates.

## Results

| Surface | Attempts | Earlier geometry | Revised, same lie | Separate teed alternatives |
| --- | ---: | ---: | ---: | ---: |
| Mat | 140 | 24 | 54 | 86 |
| Tee grass | 31 | 26 | 31 | 0 |
| Fairway | 54 | 52 | 54 | 0 |
| Rough | 23 | 19 | 23 | 0 |
| Sand | 4 | 4 | 4 | 0 |
| Total | 252 | 125 | 166 | 86 |

The revised geometry passed 111/168 train, 29/42 development and 26/42 test attempts on the original lies. This covers 144/216 strikes and 22/36 whiffs. The alternate tees account for 57 train, 13 development and 16 test attempts. All four sand shots are in training. Three produce spray and one clears the sand. Ground effects come from the swept geometry independently of the strike label.

Rows use zero-based indices. Rows 71 and 72 now brush the fairway with no soil overlap, even though one is a whiff. Row 25 enters sand by 6.35 mm and row 89 cuts 8.91 mm into the fairway. Row 0 brushes a mat with 1.37 mm overlap and row 80 clears it. Rows 7 and 8 fail the level mat by reaching 9.12 mm below it. The alternate 10 mm insert lets the club brush the pile with no overlap below the new plane.

## Reproduce

Set `ARC_LAB_ROOT` to an [Arc Lab](https://github.com/ichen27/arc-lab) checkout with its Node dependencies installed. To write a fresh fitted-lie report, use the original synthetic event roster. The command refuses to replace an existing report.

```sh
mkdir -p private
node vision/omni_events.mjs > private/lie-events.jsonl
cargo run --locked --manifest-path rust/lead/Cargo.toml -- omni-lie \
  private/lie-events.jsonl private/lie-audit.json --arc "$ARC_LAB_ROOT"
```

Run this local geometry check to compare all 252 assignments against the two stored reports.

```sh
LEAD_GROUND_AUDIT=1 cargo test --manifest-path rust/lead/Cargo.toml --locked --release --lib venue::omni_stage::scenes::ground:: -- --nocapture
```

The audit requires the exact scheduled assignments. `before_ok` refers to the original equipment, `profile_ok` to the revised equipment on the same lie, and `ground_ok` to the actual rendered choice. `variant` identifies the alternative scenes. Overlaps and insert depths are in millimetres. Keep the report separate from blind image inputs. OpenUSD enables the optional geometry tests. The six review examples and the alternate pair use the event and Arc Lab paths above.
