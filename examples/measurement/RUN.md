# Dimple experiment record

Copy this [measurement standard](../../docs/MEASUREMENT-STANDARD.md) template to the private run directory. Complete the design before fitting, freeze the submission before scoring, then append results. Use explicit unknowns for historical runs.

## Design

- Run ID, date, task, scope (detector, conditional refiner, tracker, reconstruction or whole system), baseline and intended improvement
- Views, calibration, allowed inputs, deployment device, ball types, clubs and known exclusions
- Primary endpoint and denominator, diagnostic limits, minimum useful gain, regression limits, resource budget and decision rule
- Panels and versions, independent sampling unit, fixed strata, confidence interval method, prior exposure and who holds the answer key
- Per source and split, record generator or visit revision, manifest SHA-256, groups, attempts, controls, labelled counts per target, sampling weight, augmentation, omissions and reference quality
- Upstream weights, pretraining, calibration and cross-fitting assignments, input features, target definitions, masks and loss

## Frozen submission

- Commit, environment, commands, training seeds, optimizer, steps, batch size, compute, hardware and checkpoint selection rule
- Weights and exported artifact SHA-256, model size, input manifest and prediction file hashes, model ID, build and camera pack IDs
- Window, proposals, tracker, solver, fallback, thresholds, evidence mappings and changes relative to baseline
- Inventory report, label access history, model parity and successful run completion for all IDs

## Results and decision

- Score files, roster SHA-256, stage, split, units and source-stratified counts for each panel
- Attempts, controls, missed triggers, false triggers per monitored hour, false launches, rejection reasons and missing reference counts
- Detection, tracking, timing, conditional errors and all-attempt success. Report field coverage, common-read errors, gained and lost cases and uncertainty
- Device latency, memory, frame drops, thermal conditions, failure review, decision, limitations and next independent validation
