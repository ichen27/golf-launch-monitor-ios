# Comparing physics-informed shot architectures

Which model should turn a club delivery into launch, propagate the ball through air and estimate the distance after landing? Each of those questions has its own training targets. Measure errors both at the individual stages and on connected shots. The package is for offline research. App inference, the camera, the previous study, Arc Lab and the rendering pipeline stay unchanged.

## The experiment

The comparison uses the [hybrid study](HYBRID-TRAINING.md) input contract, date map, units and scaled loss. It reuses the impulse projection, flight integrator and planar ground solver. A model can estimate unknown terms only within that stage's constraints.

| Stage | Incumbent | Alternatives | Target |
| --- | --- | --- | --- |
| [Impact](ARCHITECTURE-IMPACT.md) | Robust local correction with a gear prior | Multiscale kernels, Gaussian process, extremely randomized trees, MLP, residual network, gated experts | Raw speed, elevation, direction, spin and axis |
| [Air](ARCHITECTURE-AIR.md) | Radial basis function ridge | Static and dynamic splines, neural and six-expert differential equations | Normalized landing, height, time and descent from supplied launch |
| [Ground](ARCHITECTURE-GROUND.md) | Conditioned effective turf with soft L1 | MLP, experts, kernel and gated residual | Normalized total minus carry given the launch and landing state |

Use complete targets for each stage, preserve unsupported inputs in coverage and keep course play eligible. The previous study's partial-label comparison is separate. Exclude every shot on a held date from fitting all components for that fold. The incumbent air law is recalibrated within the fold, then held fixed for all impact-to-landing comparisons and all isolated ground fits. The full pipeline propagates each model's predicted launch and terminal state. A compatible raw and normalized launch is required to score the connected result.

Rank completed candidates by fewest missing predictions across their worst seed, then by lowest mean score across fits. Train randomized models with seeds 11, 29 and 47. Score their errors separately, without averaging launch angles. Deterministic fits run once. Neural training budgets are fixed. Use 50% pooled mean shot loss, 35% mean of date means and 15% 90th percentile. See the [metric definitions](HYBRID-TRAINING.md#read-the-results) for scales. Scores are comparable within a stage. Also retain the impact architecture with the best mean development landing error after coverage as a secondary diagnostic. The diagnostic was added after inspecting development rankings. It cannot replace the primary choice.

Within each date, compare the objective to the incumbent on shared reads, averaging over seeds. Resample these paired date differences 5,000 times with replacement to show the middle 95% of their mean. Negative favors the alternative. This is a sensitivity check on equally weighted dates. The interval does not account for architecture search, overlapping training sets or future conditions. Report the number of contributing dates. A single shot can represent a date. Historical replays already inspected during project development cannot establish prospective accuracy.

## Reproduce and update

Use the repository's Python 3.13 environment and requirements. See the [evidence protocol](IMPACT-EVIDENCE.md) for the export formats. Keep inputs, reports, centers and fitted states in private storage outside Git. Set a separate new output folder per run. The following example assumes the parent directories exist.

```sh
python -m pip install -r requirements-dev.txt
python -m unittest discover -s tests -p 'test_architecture*.py'
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 VECLIB_MAXIMUM_THREADS=1
python -m vision.architecture train --sources /private/exports/paths.txt \
  --reference /private/runs/first --holdout 2026-12-20 --out /private/runs/comparison
python -m vision.architecture predict --run /private/runs/comparison /private/example-delivery.json
python -m vision.architecture score --run /private/runs/comparison \
  --out /private/runs/new-date /private/exports/next-round.json
```

The optional reference is an existing original hybrid run on the identical archive with the three incumbent choices above. The comparison checks its source and artifact hashes, the date map, inventory and all three incumbent scores and coverages. Omit that option when rebuilding on an expanded source list. Use the [sample delivery](HYBRID-TRAINING.md#predict-and-update) for prediction. The scorer rejects reused training keys, earlier dates and mismatched model or implementation digests. Score each genuinely new date first. Preserve the result before adding the export to the source list, setting a new cutoff and training into a new folder.

* The three stage JSON files contain development rankings, per-seed errors, coverage and paired differences. The impact file also contains landing errors with a common downstream solver. The choice and pre-cutoff fits are written before replay.
* The transfer report covers the chronological block. For stochastic alternatives, use the fixed seed 11. Each named change in the connected comparison varies one stage against the original pipeline. The selected pipeline combines the primary stage winners. The optional landing comparator uses the secondary impact fit with the chosen downstream stages. Ground calibration always uses the training fold's incumbent air model. Changing terminal speed at inference can introduce a distribution shift.
* The candidate and control files hold the full-history fits for future dates. The candidate includes a separate secondary impact state when distinct from the primary and incumbent. Prediction uses the primary. Source and artifact hashes live in the manifest. Preserve the source revision with the run.
* Treat the zero-spin limit explicitly. The new air and ground models reduce the influence of statistical tilt features below 100 rpm with a smoothstep. The selected pipeline also applies that boundary extension if it retains the incumbent ground model. Isolated incumbent and archived control results keep their original convention. This extrapolation rule preserves the actual spin vector, including the rim speed used by contact physics. The threshold is an engineering assumption.

Additional examples can shift both the learned corrections and the preferred architecture. Evaluate new players, equipment, shot types and angles separately. Monitor agreement on normalized data is a simulator comparison. Test physical claims using independent strike marks, measured trajectories and surface contacts.
