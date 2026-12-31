# Can five clubhead positions predict delivery?

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The full seven-output regressor remains an offline diagnostic. [Motion estimates](PORTRAIT-MOTION-PREDICTION.md) test a bounded contribution to attack and horizontal strike in replay. On archived phone video, the club-only estimate reduced attack angle error and increased errors in club speed, dynamic loft and path. A successful track tells us where the head appeared in the image. It cannot establish impact, face orientation or the full three-dimensional velocity.

## What the model sees

The [delivery experiment](../vision/portrait_club_delivery.py) starts with a frozen locator's five pre-impact positions in a calibrated upright crop. It uses the address mark, tee height, camera pose, focal length, crop origin and sensor readout. The network receives no club selection, player history, launch, spin, post-impact pixels or reference measurements. Locating the time window is still a separate dependency. These results do not test the trigger.

Each point projects onto the plane through the ball perpendicular to the address ray. A quadratic fit accounts for the reversed row scan along upright x. The 25 inputs are distance, the three-component view direction, tee height, six quadratic coefficients, their three vector magnitudes, fit residual norm and ten plane coordinates. Depth variation is unobserved.

The model standardizes inputs and outputs, uses two ReLU layers of 48 and 32 units, and returns seven estimates in [engine order](../vision/engine_video.py). Training used 4,130 accepted synthetic strikes. Early stopping used a subset of the training sample. On 492 qualifying development strikes, mean absolute errors were 2.29 mph for speed, 0.83° for path and 0.68° for attack. The exported network matched the fitted model on development inputs. It was frozen before scoring the test and phone data. The locator saw these training images, so training traces may be easier than new ones.

## Held-out simulated delivery

Each view shares the same 240 new strike events. These are repeated views of 240 swings. Each error uses all returned tracks for that view. Speed is in mph, angles in degrees and strike offsets in mm.

| View | Tracks / 240 | Speed | Path | Attack | Dynamic loft | Face | Across | Height |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Inward Low | 233 | 1.71 | 0.65 | 0.60 | 6.28 | 1.54 | 3.54 | 4.21 |
| Inward Level | 234 | 1.65 | 0.62 | 0.59 | 6.28 | 1.53 | 3.57 | 4.20 |
| Original | 232 | 2.22 | 0.66 | 0.62 | 6.41 | 1.56 | 3.96 | 4.01 |
| Varied placement | 203 | 3.16 | 1.10 | 0.81 | 6.54 | 1.53 | 4.53 | 4.18 |
| Training medians on the same Low tracks | 233 | 10.23 | 3.02 | 2.19 | 9.18 | 1.59 | 5.61 | 4.41 |

Face angle and strike height barely improved over a constant. The model can exploit correlations specific to the simulated swing. Of 96 whiff views, 75 produced a club track. Those tracks are excluded from delivery errors. A whiff contains real club motion and must still fail the independent ball-contact check.

## Archived TrackMan comparison

One of 18 attempts had no clip. Of the remaining 17, a locator trained only on synthetic images returned seven tracks. Adapting the locator on other clips from the same session gave 13 tracks using four folds grouped by complete swing. The older motion tracker supplied three more where the adapted locator abstained. No approach qualified on 14 separate control windows. This is one repeatedly reviewed session, without an independent aim line or timing sweep. A new session is needed to validate the adapted locator.

Each pair below shows **current camera-aim estimate → offline club estimate** on identical rows. The model weights for delivery were unchanged. The columns cover different subsets and cannot be compared directly. Counts in parentheses exclude missing TrackMan fields.

| Mean absolute error | Adapted locator | Adapted first with motion fallback | Independent visual centers |
|---|---:|---:|---:|
| Club speed, mph | 4.25 → 6.08 (11) | 4.21 → 5.89 (13) | 4.63 → 6.57 (14) |
| Path, ° | 1.70 → 2.81 (13) | 1.83 → 2.78 (16) | 2.06 → 2.74 (17) |
| Attack, ° | 6.80 → 3.52 (6) | 5.78 → 3.38 (8) | 5.95 → 3.42 (9) |
| Dynamic loft, ° | 3.98 → 8.11 (13) | 3.91 → 8.45 (16) | 3.76 → 9.35 (17) |
| Face, ° | 2.16 → 1.91 (13) | 3.22 → 3.14 (16) | 3.12 → 2.97 (17) |
| Across, mm | 11.73 → 12.12 (13) | 13.37 → 11.02 (16) | 13.33 → 8.90 (17) |
| Height, mm | 7.04 → 5.99 (13) | 6.55 → 5.94 (16) | 6.16 → 6.21 (17) |

On seven swings shared by both neural locators, six had a reference speed. With the same delivery model, speed error fell from 11.93 mph with synthetic-only localization to 7.96 mph after adaptation. Substituting visually annotated centers gave 5.06 mph, close to the current 5.07 mph. Path error rose from 2.41° to 2.65° after adaptation. The annotated points estimate the visible midpoint of the head and have their own uncertainty. This substitution is a diagnostic. It shows why improving center location alone may leave large delivery errors.

Prioritize more independent sessions with measured timing and aim, explicitly annotated approach frames and a wider range of club speeds. Check strike offsets against a center-strike baseline. Require paired gains on new dates before changing any displayed delivery, spin or gameplay.

## Reproduce privately

Use Python 3.13 and the repository requirements. Arrange the native locator replay files as `train.jsonl`, `dev.jsonl` and `test.jsonl` under the study directory. The synthetic generator writes `extended/{train,dev,test}/answers/` and the base locator writes `cnn/fit.json`. Use a fresh destination. Keep all weights, clip-level predictions and labels private.

```sh
D=private/club-study
python -m vision.portrait_club_delivery fit "$D" "$D/delivery"
python -m vision.portrait_club_delivery score "$D" "$D/delivery"
python -m unittest discover -s tests -p test_portrait_club_delivery.py
```

The optional field comparison uses five files in order. Supply out-of-fold native traces including controls, a JSON object with `shots` containing numeric `clip` or null and a `ref` object keyed by delivery field, a native camera-aim replay with `id` and `values`, a center CSV with `id,k,x,y,extended_visible`, and a text file with one control ID per line. IDs use zero-padded clip numbers such as `04-0`. Missing measurements are null. Use the same camera metadata for both locators.

```sh
python -m vision.portrait_club_delivery score "$D" "$D/delivery" \
  --phone "$D/adapted/crossfit.jsonl" "$D/score.json" "$D/current.jsonl" \
    "$D/labels.csv" "$D/controls.txt" --alternate "$D/phone.jsonl"
```
