# What changes when we specify the equipment?

This offline experiment asks whether measurements of a reference set and construction-specific response curves improve launch predictions. It uses the [existing impulse solver](HYBRID-IMPACT.md) and keeps its control, input checks, downstream flight model and app defaults intact. The profiles represent a hypothetical set. Club labels and ball categories alone cannot establish the equipment used on a shot.

## What enters the calculation

The [catalog](../vision/equipment/reference.py) binds the following assumptions to club labels supported by the current reader. Construction groups let the data change a response curve. A material name alone supplies no numeric speed or spin advantage.

| Reference | Evidence | Treatment |
| --- | --- | --- |
| Titleist Pro V1, 2025 standard | [Titleist](https://mediacenter.titleist.com/en-US/245600-titleist-introduces-new-pro-v1-and-pro-v1x-golf-balls/) describes a gradient core, flexible casing and cast urethane cover. [Ball Lab](https://mygolfspy.com/labs/titleist-pro-v1-ball-lab/) measured 36 balls averaging 1.6091 oz and 1.6805 inches in diameter. | Use the sample means of 45.617 g and 21.34235 mm radius for impact only. Keep the uniform-sphere inertia approximation. The 388 dimples do not set collision coefficients. Air and scene dimensions remain fixed for comparison. |
| 2024 standard TaylorMade Qi10 driver | [Golf Digest Japan, Qi10 table](https://www.golfdigest-minna.jp/_ct/17301422) reports a 200.5 g head and 5,242 g cm² horizontal-twist inertia for one 10.5° specimen. [TaylorMade catalog, p. 9](https://www.taylormadegolf.jp/on/demandware.static/-/Sites-TMaG-JP-Library/ja_JP/v1795237851425/images/catalog/TaylorMade_24_CATALOG.pdf#page=9) describes the coated carbon face. | Use the head mass and yaw inertia as sample priors. No substitution of Max or LS specifications, sleeve angle or face perimeter. |
| Standard Qi10 fairways and Rescue | [TaylorMade catalog, pp. 14 and 19](https://www.taylormadegolf.jp/on/demandware.static/-/Sites-TMaG-JP-Library/ja_JP/v1795237851425/images/catalog/TaylorMade_24_CATALOG.pdf#page=14) lists C300 for the 3-wood and 450SS for the 5-wood and hybrids. [US Rescue table](https://www.taylormadegolf.com/Qi10-Rescue/M1403909.html?lang=en_US) starts at 3. | Fairway and Rescue use separate structural groups. The 450SS surface group is shared as a hypothesis. A 2-hybrid stays generic. Head masses and inertias here remain estimates. |
| 2025 TaylorMade P·790, 4 through PW | [Construction table](https://www.taylormadegolf.jp/taylormade-irons/P790-%2725-%E3%82%A2%E3%82%A4%E3%82%A2%E3%83%B3/DW-TH323.html?lang=ja_JP) and [design notes](https://www.taylormadegolf.com/clubhouse/936231-p790-irons-news-release.html?lang=en_US) describe hollow construction, SpeedFoam Air, tungsten and a face-steel transition. [GolfWorks, p. 1](https://www.golfworks.com/content/PDFs/Head_MPFs/MPF_TAYLORMADE.pdf#page=1) measured a 255.8 g 6-iron head. | Group 4–7 with tungsten and 4340M, then 8–PW with 4140. Apply that mass to the 6-iron only. A pitching wedge in this scenario belongs to the iron set. Keep the original residual model's club categories fixed. |
| Titleist Vokey SM10 | [Titleist engineering description](https://mediacenter.titleist.com/en-CA/233660-titleist-introduces-new-vokey-design-sm10-wedges/) places the CG change at 54° and the groove change at 56°. | Map even 48–62° labels. The 54° shares its structure group with the 56° and its narrower groove group with the 52°. Generic wedge labels keep generic head priors. No assumed grind, wear or wetness. |

The Japanese material tables define the reference here. A different market, year or build needs verification. A generic head still hits the reference ball in the equipment experiment. The reader uses delivered loft and face angle directly. Adding nominal loft or a second curvature correction could count the same effect twice. No strikes are dropped on the basis of assumed clubface shape.

## Contact physics and learning

For toe and height offsets $s,h$ in metres and head mass $M$, the reduced mass at contact obeys

$$1/M_{eff}=1/M+s^2/I_{yaw}+h^2/I_{pitch}.$$

This assumes the observed origin coincides with the projected center of gravity and the axes are principal axes. Where measurements are missing, use the original radii of gyration of 50 and 38 mm. This is a normal-response approximation, applied as a scalar in the reduced collision. It cannot resolve the full head, shaft or turf. The locked solver uses the mass ratio and angular coordinate $R\omega$. Scaling its head parameter by $m_{old}/m$ and rpm labels by $R/R_{old}$ preserves both. Reverse the rpm conversion on output. The ball inertia remains $0.4mR^2$.

The [response model](../vision/equipment/model.py) learns two dimensionless terms. With incoming unit vector $u$, local face normal $n$, and $a=u\cdot n$, the prior velocity per unit club speed is

$$v_0 = n (1+e)a/(1+m/M_{eff}) + g (u-a n)/(3.5+m/M_{eff}).$$

- Normal restitution $e$ starts at 0.80. Fit the outgoing normal velocity. The prior is bounded to [0, 1] with a nonpositive slope in normal closing speed. [USGA and R&A, R22-04, Table 3](https://www.usga.org/content/dam/usga/pdf/Equipment/R22-04%20Effects%20of%20club%20flexibility%20at%20different%20swing%20speeds.pdf#page=9) motivates testing speed dependence. These are different drivers. The pooled bound of 0.05 loss per 15 m/s is a sensitivity assumption, especially outside drivers.
- Tangential gain $g$ starts at 0.78. Fit the component of angular impulse along the rotation predicted by a sticking contact. Bound the gain to [0, 2] and the initial tangential impulse to 0.23 times the normal impulse. [Cross and Dewhurst](https://digitalcommons.uri.edu/mcise_facpubs/166/) motivate testing a ball-dependent tangential response. The fitted gain combines cover, face, strike and other effects. It cannot identify a friction coefficient.
- Both fits use soft L1 loss in normalized impulse coordinates with fixed shrinkage toward the prior. The robust local residual model and original gear correction then operate inside the same [final impulse, recoil and energy bounds](HYBRID-IMPACT.md#contact-assumptions). The slope constraint applies to the prior. Residuals can alter the final speed dependence.

| Comparison | Change from the original learned control |
| --- | --- |
| `specimen` | Only the sample-based ball and head parameters. |
| `generic_response` | Original masses and radius with fitted curves by generic club family. |
| `reference_response` | Specimen parameters plus a shared speed slope and offsets for the reference construction groups. |
| `pooled_response` | Specimen parameters with separate slopes and intercepts shrunk toward the same dry prior. An unseen group gets the dry prior for that channel. |
| `reference_rebound`, `pooled_rebound`, `reference_grip`, `pooled_grip` | Fit only the named prior component, then refit the same local residual. |

## Reproduce the comparison

Use the Python environment from the [training guide](HYBRID-TRAINING.md). Run synthetic checks without private files.

```sh
python -m unittest tests.test_equipment_impact tests.test_equipment_study tests.test_hybrid_impact
```

For a historical replay supply a completed hybrid run using the [baseline models](../vision/architecture/study.py), the same ordered list of original exports (one path per line), and a new private output directory outside the checkout.

```sh
python -m vision.equipment.study /private/hybrid-run /private/paths.txt /private/equipment-run
```

The study checks the source, reference outputs, shot inventory and fold map. It reproduces the control score, fits inside development folds and records coverage, tails, paired errors and groups. For the later replay it saves the development states, reloads them and uses identical frozen air physics on shared launches. Landing error is the horizontal distance between predicted and reference first landings, including the lateral miss. Report no-reads alongside errors. Keep the states and reports private. Comparing alternatives after inspecting a replay is exploratory.

For a physical test, independently log the exact ball version, radar setup, club head, loft setting, measured face coordinates, surface, moisture and wear. Compare matched deliveries at several speeds while alternating one equipment variable at a time. Hold out whole new dates and measure strike marks and launch independently where possible. A single standardized set can characterize its combined behavior. Separating a cover effect from a groove effect requires varying them independently.
