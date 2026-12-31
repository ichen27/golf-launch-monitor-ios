# Club and ground interaction

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[The contact model](../vision/omni_contact.py) asks when the rendered club crosses the simulated surface. It leaves the ball flight, delivered club state, player movement and shot labels unchanged. An impact with the ground does not prove a strike. A practice swing can brush or cut turf beside a stationary ball.

## How the effect works

The sampler examines the club every 0.25 ms from 80 ms before to 80 ms after nominal contact. For irons and wedges it projects the standard blade and rear rim. For woods it uses the lower half of the truncated shell. The equipped driver uses the same 460 cm³ shell scaling as the scene. These proxies omit the hosel, wear, sole accents and localized bounce patch. The head dimensions have not been measured on the player's equipment.

A level plane through the tee base defines zero height. Assumed compressed pile heights are 1.5 mm on a mat, 3 mm on tee grass, 6 mm on fairway, 19 mm in rough and zero on sand. The algorithm keeps the deepest connected crossing, interpolates entry and derives a contact strip from the penetration-weighted center and width of the immersed vertices. Grass contact below 1 mm of soil overlap and all mat touches produce transient brush marks. Deeper grass cuts and sand entries eject fragments. These thresholds are visual assumptions.

The optional `interaction` record contains onset in seconds and a path of time, center X and Y, half-width and depth in metres. `overlap` always measures maximum intrusion below the zero plane. The visible effect is local, from 12 cm behind to 20 cm ahead of the path point closest to the ball's downrange coordinate. Its first visible sample can be later than the geometric onset. Fragment origin and birth time follow the passing club. Speed and depth control their launch and count. Gravity and seeded rotation control the short flight. The animation cannot predict soil failure, rebound, turf loss, divot volume or a real strike location.

## Geometry screen

**Only 125 of 252 scheduled attempts passed this check.** The original swing trajectory has no ground constraint. On mats, 125 of 140 sweeps went below zero, 91 by more than 10 mm. The largest overlap was 38.72 mm. Better shading cannot correct this error.

Flag `mat_overlap` above 2 mm, `soil_overlap` above 25 mm or `sand_overlap` above 40 mm. Add `contact_window_clipped` when the modeled contact extends to either end of the sampling interval. These are proposed screening thresholds, not calibrated material limits. Reject records with any of these reasons from fitting. Passing the check does not make a development or test record eligible for training. The [measurement standard](MEASUREMENT-STANDARD.md) and all other scene checks still apply.

| Surface | Attempts | Clear | Brush | Divot | Sand spray | Passed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Mat | 140 | 10 | 130 | 0 | 0 | 24 |
| Tee grass | 31 | 2 | 2 | 27 | 0 | 26 |
| Fairway | 54 | 0 | 2 | 52 | 0 | 52 |
| Rough | 23 | 0 | 0 | 23 | 0 | 19 |
| Sand | 4 | 0 | 0 | 0 | 4 | 4 |

Across the [published roster](../examples/omniverse/scenes/schedule.jsonl), 111/216 strikes and 14/36 whiffs passed. By split, 84/168 training, 21/42 development and 20/42 test rows passed. The 127 rejected rows include 116 excessive mat overlaps and 11 excessive soil overlaps. The earlier ±25 ms window clipped 13 crossings including all four sand cases. At ±80 ms no crossing was clipped and all four sand cases passed the same depth limits. All four are in the training split, leaving no independent sand coverage. These counts use the equipped bag, including the 460 cm³ driver, and the [measured timing profile](OMNI-MOTION.md) on all 16 seven-iron attempts. No ground constraint was applied. No images or field shots entered this count.

## Reproduce the ground audit

Install the [vision dependencies](VISION.md) and prepare an [Arc Lab](https://github.com/ichen27/arc-lab) checkout with its Node dependencies installed. Set `ARC_LAB_ROOT` to the checkout. Run from this repository's root with a fresh output filename.

```sh
mkdir -p private
node vision/omni_events.mjs > private/ground-events.jsonl
python -m vision.omni_ground_audit private/ground-events.jsonl private/ground-audit.json --arc "$ARC_LAB_ROOT"
python -m unittest discover -s tests -p 'test_omni_ground_audit.py'
```

The [audit](../vision/omni_ground_audit.py) verifies that the ordered assignments match the published roster. It prepares each club and trajectory without rendering. The JSON summarizes passes, rejections, clipped crossings and responses by split and surface. Each row gives the synthetic scene index, ground response, onset in milliseconds relative to the scheduled impact, overlap in millimetres, clipping flag, `ground_ok` and exclusion reasons. A null onset means no crossing. A true `control` marks a whiff. Keep this diagnostic outside any blind inference inputs. It excludes event IDs, subject details and full paths.

## Inspect individual cases

Rows use zero-based indices in the original roster. Onset is relative to the nominal impact time.

- Row 17, low driver, clears the mat. A high pass alone cannot confirm a thin strike.
- Row 38, 5 iron, makes a shallow 1.75 mm cut starting 0.23 ms after impact.
- Row 89, heavy 9 iron, cuts 17.49 mm starting 2.02 ms before impact.
- Row 11, a 9-iron whiff, scrapes rough about 14 cm to the side at entry.
- Row 25, sand wedge, enters sand 6.71 ms early. The exit is near 26 ms after impact, with a maximum sand overlap of 20.87 mm.

Run `python -m unittest discover -s tests -p test_omni_contact.py` for controlled thin, grazing, late, heavy and whiff passes. OpenUSD enables the optional animation test. To review new attempts, pass the swing and matching roster row to `make_interaction(swing, row)` after fitting the club geometry. Keep the resulting plan separate from blind RGB inputs. Plans without the field retain the earlier effect.

Before revising the arc, collect synchronized high-speed side and down-the-line video with measured turf height and a marked sole. Compare first ground contact, ball departure, exit and debris direction on reserved shots. A correction to the head path must also preserve club speed, face, hand contact and the measured ball timing.
