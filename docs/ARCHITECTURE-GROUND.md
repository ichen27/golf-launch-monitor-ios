# Comparing ground response architectures

The [four candidates](../vision/architecture/ground.py) predict how much the ball's radial distance changes between first landing and stopping. They share the [existing planar response](HYBRID-GROUND.md), including a dissipative bounce impulse, bounded friction, signed skid and roll. TrackMan's normalized total minus its normalized carry, in yards, supervises the net distance. This calculated target cannot identify a true surface or separately validate any of its contact events.

## Shared interface

Each row contains five normalized launch values, five flight summaries and the terminal speed in m/s from the upstream air model. For development comparisons, the air fit must exclude the same validation dates as the ground fit. Predictions ignore carry, carry side and peak height. The models receive no total, date, hardware identity or activity label. Missing terminal speeds and unsupported flight states produce missing predictions in the original order. Scoring on supplied launch and flight differs from scoring the full pipeline.

All four use 13 scaled features. Seven describe terminal speed, descent angle, signed rim speed, launch speed, elevation, time aloft and absolute tilt. The rest describe spin rate, absolute side spin, the ratio of terminal to launch speed, vertical launch speed, a speed–descent interaction and squared descent. Scaled features saturate at ±4. Spin tilt contributes nothing at zero spin. Reflecting a shot left to right leaves its rollout unchanged in this level, longitudinal approximation.

Each model outputs adjustments to the logits of effective tangential damping, sliding friction and speed-dependent rolling resistance. Four fitted intercepts include the constant deceleration. A bounded logistic map gives the same parameter ranges as the original hybrid. The resulting parameters remain fixed through a shot's contacts. The model cannot add a learned offset to the final distance.

## Architectures

| Candidate | How it estimates contact parameters | Randomness |
| --- | --- | --- |
| `turf_mlp` | A five-unit tanh hidden layer with fitted input weights, biases and output weights. The output layer starts at zero, so every seed starts at the fairway control. | Gaussian initialization of the hidden layer, standard deviation 0.55 |
| `turf_experts` | Two affine experts with a softmax gate. The gate uses scaled descent plus 0.3 times the sum of scaled terminal and rim speed. Shallow and steep experts overlap. | Deterministic |
| `turf_kernel` | A linear path plus Gaussian similarities to up to 12 training landmarks. Start at the feature median and add the farthest point from the current set until full or covered. Use squared Euclidean distance divided by 15 in the negative exponent. | Deterministic for a fixed training order |
| `turf_skip` | A shared linear path and a second linear correction gated toward shallow descents. Both gates here and in the expert pair use negative squared distances to −1 and 1, scaled by a width of 1.4 before squaring. | Deterministic |

The learned landmark vectors are private model data. Their number and every model's parameter count are bounded as the archive grows.

## Fit and validation

All candidates use SciPy trust-region least squares with soft L1 loss at a 1 yd scale. Append weight residuals multiplied by 3 for the gated models and 2 for the other two. This regularizes toward the shared control. Four forward differences through the physical response, each of size 0.00001 in logit space, supply local sensitivities. The remaining chain rule includes backpropagation through both layers of the MLP. Record convergence and the number of function evaluations with each fit. A run reaching the 320-call limit without convergence needs review.

Run `python -m unittest tests.test_architecture_ground tests.test_hybrid_ground` for synthetic checks of contact invariants, gradients, deterministic replay, symmetry, physical bounds and invalid input handling. Compare repeated seeds and whole held-out dates before promotion. A single shot can represent a date in the date-averaged metric, so examine date counts and the pooled, median and tail errors together. Test alignment on newly recorded normalized launches before refitting. Real ground validation still requires observations of the incoming and outgoing ball, surface and stopping point.

The tilt feature also fades continuously between zero and 100 rpm using the [flight convention](ARCHITECTURE-AIR.md#limit-at-negligible-spin). Signed rim speed is calculated before this transformation. For the incumbent ground fit the extension applies only inside the new combined pipeline. Compare the original model separately on identical inputs.
