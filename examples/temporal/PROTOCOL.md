# Temporal measurement comparison

This round tests whether additional data helps a transformer correct a golf ball track. The question was chosen after the earlier scaling study. The plan below was recorded after a first development pass and before v1 test inference.

## Primary contrast

Use [launch benchmark v1](../../docs/LAUNCH-BENCHMARK.md) without changing any limits or panel membership. Compare the 96,000-clip transformer against the 4,000-clip transformer on the same 1,200 core shots. Report seed 417 first and 819 as a replication on the same data. Do not pool the two seeds as 2,400 attempts. Use the benchmark's paired interval and report stress, foam and whiffs separately. Check both against the unchanged measurement baseline and the temporal convolutional network (TCN) trained on 96,000 clips. Other comparisons are exploratory.

## Data and fitting

- The frozen front end is [DenseBall and PrecisionNet](../../docs/TRAJECTORY.md). It searches each full frame, associates detections and extracts the same features for every arm. No early stopping or recovery depends on a candidate's final launch. All heads work on existing tracks. A missed track stays missing.
- Use the first 4,000, 24,000 or 96,000 synthetic field bursts from seed 6,100,000 for fitting, and the final 4,000 from 6,196,000 for checkpoint selection. Source budgets count distinct bursts. A burst needs two eligible post-impact points to contribute. The validation tail is independent of the supervised fitting prefixes. Some prior CNN pretraining seeds overlap the larger fitting prefix. Neither v1 split enters the gradients.
- Use ten epochs, batches of 512, AdamW with 0.015 decay and cosine decay to 0.00005. Start the transformer at 0.0007 and other heads at 0.0015. Select the lowest sum of mean absolute x, y and diameter errors on the training study's validation tail. Data scale changes both diversity and optimizer steps.
- Train frame, blur, TCN, geometry, hybrid and transformer heads at 4,000 clips. Train hybrid and transformer at 24,000 and 96,000 clips. Include a high-data TCN to separate the effects of attention and training scale. Run both seeds for all 11 configurations. No ensemble or alternate thresholds.
- All arms retain the same Python camera model, timing, track, uncertainty scales and robust fit. The baseline and all learned candidates use the same configured-mass foam travel approximation. The original regulation-only solver is an additional control. Foam scores concern initial foam launch only.
- Use the M4 Mac mini with 16 GB shared memory. Measure cold-start-excluded timings on 50 development clips after three warmups. Add each candidate's CPU refinement and fit time to the shared GPU front-end time of the same shot. Memory refers to the whole timing process. No iPhone inference or thermal claim.

Publish the source and checkpoint hashes before testing. Store all predictions before reading test scores. Do not select a new checkpoint or change the method after seeing test results.
