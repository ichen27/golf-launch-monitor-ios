# Dimple models

Use the [model environment and export table](../../docs/ENVIRONMENTS.md) for training, evaluation and app builds. The only synthetic source is the verified `coupled-7i-1` release and its approved variants. The regulation spin prior uses real data only.

| Current model | Training code |
| --- | --- |
| Main 3D observations | [Detector](../native_detector.py) and [sweep](../native_detector_sweep.py) |
| Lead Ultra Wide ball and club proposals | [Temporal model](../lead_temporal.py) |
| Regulation spin prior v2 | [Real-only fit](active/ios_spin.py) |

## Deprecated models

The directory names `active`, `experimental` and `deprecated` reflect the historical source layout. Except for the v2 spin export above, all models in those folders are deprecated. This includes BallNet, DenseBall, PrecisionNet, Delivery, ClubNet, SpinNet, the optical ranker, translation networks and launch correction models. Retain old code and results for archive interpretation and regression fixtures. Keep them out of current training and builds.
