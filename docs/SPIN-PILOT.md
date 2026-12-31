# Club and strike spin pilot

This experiment measures how much of the shared simulator's spin can be recovered from progressively richer inputs. It uses 6,000 synthetic regulation-ball impacts. The pilot has its own seeds and leaves the existing `engine-v1` comparison unchanged.

## Reproduce the private records

From the repository root with Node 24, choose a fresh directory on a local volume with at least 400 MiB available.

```sh
node --test course/engine/spin-pilot.test.js
mkdir -p private
node course/engine/spin-pilot.js private/spin-pilot-v1
```

The generator refuses an existing output directory. It writes one evaluator JSONL per split and writes `manifest.json` last with version, counts and SHA-256 digests. Treat an output without that manifest as incomplete. Pin the same repository revision and Node runtime when checking exact digests.

| Split | Events | Use |
| --- | ---: | --- |
| train | 5,000 | Fit models and preprocessing |
| dev | 500 | Choose features, hyperparameters and thresholds |
| test | 500 | Reserve until evaluation criteria and candidates are frozen |

## Experimental design

Each block of 13 events shuffles all clubs. Each club draws without replacement from all of its preset and swing-mode pairs before reshuffling. The sand wedge alone supports the chip preset. Each split covers all 288 valid combinations. For each club the counts of any two pairs differ by at most one. The training split includes 2,501 direct deliveries and 2,499 torque-driven swings.

The `spin-pilot-v1` seed namespace separates club order, pair order and per-event perturbations by split. A single generation run checks every ID, family and seven-decimal delivered strike plus launch fingerprint across all files. A failure stops generation. Preserve the family and split across every camera view, augmentation and corresponding miss. Adding a new distribution or changing the solver warrants a new version before training.

Delivery varies in speed, face, path, attack, dynamic loft and horizontal and vertical offsets. Toe and heel presets extend the strike range. Heavy shots add pre-impact turf contact. Torque mode derives speed from the swing, with reduced effort on partial shots. Shaft flex and twist affect the torque model. Face moisture, grass, core and cover stiffness, head inertia, bounce, wind, atmosphere, terrain and landing surface vary. These ranges are engineering assumptions. Presets describe intended swings and may produce different outcomes after perturbation.

## Data boundaries

- `config` records the requested settings. `delivery` records the delivered center-face state after shaft and turf effects. `contact` gives the local face orientation at impact, applying wood bulge and roll once. Speeds use mph, angles use degrees and offsets use millimeters.
- `launch.spin` and `launch.axis` are the simulator targets in rpm and degrees. Trajectory rows record seconds, forward meters, rightward meters, clearance above the grade in meters and speed in m/s.
- All JSONL files are privileged. Use only an explicit feature list for each numeric comparison. Keep targets, solver diagnostics, flight, IDs, seeds and presets out of predictors. A result using true contact geometry is an experiment with perfect information. Test the phone pipeline separately using estimated quantities.
- [Video generation](../rust/lead/src/spin_evidence/dual/engine.rs) accepts these records. Keep answers outside the blind input tree and benchmark misses separately. Numeric generation creates no movies. It makes no claim about sensor timing, camera coverage or spin accuracy against independent TrackMan recordings.
