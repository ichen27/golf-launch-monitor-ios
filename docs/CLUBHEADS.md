# How much does a measured clubhead change launch?

This opt-in [impact model](../vision/clubheads/model.py) tests the Titleist TSi3, a TaylorMade Stealth Plus scenario and the Mizuno Pro 241 **7-iron** on the same club deliveries as the [hybrid control](HYBRID-IMPACT.md). The driver scenarios are alternatives for the same observations. Neither the club label nor the measured delivery identifies a particular retail head. Keep the underlying shot records, fits and CT viewer captures private.

[Contact response and solver comparison](CONTACT-RESPONSE.md) · [Lead horizontal generation and prospective scoring](LEAD-PHYSICS.md)

## Try a strike

Use the [project environment](../README.md) and run this from the source root. It uses the mechanical prior without fitted weights. Outputs are ball speed in mph, launch and direction in degrees, spin in rpm and spin axis in degrees. The two drives have identical deliveries.

```sh
python - <<'PY'
from vision.clubheads.model import PROFILES, prior
for key, head in PROFILES.items():
    delivery = dict(club_mph=88, attack_deg=2, path_deg=0,
                    face_deg=1, loft_deg=14, toe_mm=12, high_mm=4)
    if head.club == "7Iron":
        delivery.update(club_mph=72, attack_deg=-4, loft_deg=27)
    shot = dict(club=head.club, hand="Right", delivery=delivery)
    print(key, prior(key, [shot])[0].round(2))
PY
```

## Measurements and limitations

| Head | Mass (g) | Depth (mm) | Yaw / pitch inertia (g cm²) | Face radii, heel–toe / crown–sole (mm) |
| --- | ---: | ---: | ---: | ---: |
| TSi3 driver | 202.5 | 40.4 | 4,895 / 3,089 | 295 / 250 |
| Stealth Plus driver | 202.4 | 38.0 | 4,364 / estimated | 282 / 380 from a related scan |
| Pro 241 7-iron | 265.5 | 0.8 | 2,122 / estimated | Planar assumption |

- **Titleist.** [Golf Kihon](https://golf-kihon.com/tool/ドライバー/tsi-series-driver-shot-golf/) lists the 9° sample, including 56.6 mm face height and a sweet spot 35.2 mm high. The pitch value comes from a [separate PCM Lab sample](https://www.alba.co.jp/articles/category/gear/post/column-17057/) with a different yaw measurement of 4,991. The [ATI 425 titanium face](https://mediacenter.titleist.com/en-AU/192380-titleist-introduces-new-tsi-drivers-featuring-ati-425-aerospace-titanium-face-technology/) is welded to a hollow body. The scan and physical measurements concern separate specimens.
- **TaylorMade.** [Golf Digest Japan](https://www.golfdigest-minna.jp/_ct/17301422) measured a 10.5° Stealth Plus sample with 56.4 mm face height and a sweet spot 34.1 mm high. [TaylorMade](https://www.taylormadegolf.com/Stealth-Plus-Driver/DW-TA024.html?lang=default) documents a 60-layer carbon face and 10 g slider. [Lumafield](https://www.lumafield.com/scan-of-the-month/golf-equipment) identifies its sample as Stealth Plus but describes lateral adjustment as an upgrade. The displayed sole reads Stealth and shows no clear lateral track. Use the scanned curvature as a **Carbonwood proxy**. The flat variant uses the published Plus mass properties without transferring curvature.
- **Mizuno.** [Golf Digest Japan](https://www.golfdigest-minna.jp/_ct/17665166) and its [measurement table](https://d1uzk9o9cg136f.cloudfront.net/f/16782728/rc/2023/11/05/aa12131aa3053cc874b8046559d920ac33d57b7d.jpg) distinguish head mass from the 441.5 g assembled club and yaw inertia from the 4,513 g cm² neck-axis value. Depth here is reported from the face. No verified CT, head height or pitch inertia was available for this 7-iron. The 33.8 mm CG distance is not a face-centered strike coordinate.

Use the published depths as proxies for perpendicular center-face lever arms. Measurement axes across sources may differ. When pitch is unavailable, assume yaw times the original squared radii ratio (38/50)². Treat the reported yaw and pitch axes as local principal axes. The model does not resolve rotation about the face normal. It retains the same regulation ball, dry response, and measured delivery for every head. Static loft, shaft flex label, lie, sleeve setting, alloy density, foam and layer count do not supply a second launch angle or an empirical speed bonus. Neither displayed X-ray intensity nor a nominal alloy provides a local elastic law, friction map or damping coefficient.

## Section measurements

These are approximate local fits to **calibrated public viewer sections**, with no raw volume or factory CAD. They represent curvature near the face center. They do not register the strike origin or establish a face outline. No strike is rejected by an estimated face boundary.

1. [TSi3 viewer](https://voyager.lumafield.com/project/e575c174-a977-4e14-9b21-73f5351f622f). Use Overview, aligned X section, 1400 × 1000 display at unit device scale, ROI 1, stepped map, 55 pixels per 10 mm. Read 14 sections at approximately 4.217 mm intervals from X = 39.64 through 94.46 mm. Center the fit near X = 64.94 mm and display column 446, row 550. Trace the leading bright edge against black. Estimate the projected long axis from the principal direction of the near-face point cloud across 23 sections (about 70°). Fit a quadratic height surface by least squares on elliptical neighborhoods, rejecting residuals above 0.32 mm iteratively. In the surface tangent plane project the Hessian divided by the gradient normalization onto orthonormal heel–toe and vertical directions. Reciprocal normal curvatures give the two radii. At low cutoffs 0.36 and 0.48, and patch semiaxes 30/14, 36/17 and 41/20 mm, results span 286–304 mm and 235–257 mm. Use rounded 295/250 with ±25 mm sensitivity.
2. [Carbonwood viewer](https://voyager.lumafield.com/project/76d7e070-71d1-4f05-bc85-06c80a554308). Use bookmark 3, Club Face Isolated. On the 2550 × 1880 display the 6 mm scale spans 73 pixels. On Z = 37.04 mm trace the outer right edge from row 349 to 1491. On Y = 71.41 mm trace the outer left edge from row 738 to 1362. Threshold the brightest channel above 120 on the 0–255 scale and fit a circle by least squares on radial residuals. Chord and sagitta are about 93.86/3.93 mm and 51.29/0.87 mm respectively. Varying thresholds, zoom, span and neighboring sections motivates 270–285 and 360–405 mm trials. These ranges describe sensitivity to measurement choices.

## What changes in the solver

[TrackMan's face and loft conventions](https://www.trackman.com/blog/club-data-definitions) describe the local impact orientation. The model uses surface curvature **only to map the strike lever**. The forward coordinate of the local paraboloid is depth minus half the sum of squared offsets divided by their respective radii. Rotate the CG-to-contact vector into the surface tangent basis. Let its components in metres be depth d, toe s and height h.

For head mass M, yaw inertia Iz and pitch inertia Iy, the contact mobility (velocity change per impulse) is

    K = identity / M + a aᵀ / Iz + b bᵀ / Iy
    a = (s, −d, 0)       b = (h, 0, −d)

Its first diagonal element is the inverse effective normal mass. The cross terms transfer off-center rotation into tangential motion. Solve for a prior impulse per unit ball mass and incoming speed with 0.80 normal restitution, 0.78 of the sticking response and 0.23 initial tangential ratio cap. This replaces the legacy gear offset for the modeled club. Refit the control's robust local residual on all supported training deliveries, changing only the named head's target residuals.

The shared contact projection constrains direction, angular impulse and friction. Then check the two-axis recoil budget along that same impulse ray. With incoming velocity U, ball mass m, launched velocity v, effective contact normal n and spin w, define q = v + m K v in common coordinates. Multiply speed and spin together by the closest feasible scale t to one satisfying

    U·n ≤ t (q·n) ≤ 2 U·n
    t (v·q + 0.4 R² |w|²) ≤ 2 U·v

The first inequality bounds normal restitution. The second includes translation, yaw, pitch and ball rotation under zero external work. An empty interval returns a no-read. This remains a reduced contact model. It cannot identify shaft material properties, sliding history or the complete inertia tensor.

## Reproduce on private evidence

Supply the [frozen hybrid run](HYBRID-TRAINING.md) using the original control choices, a text list of the same source paths in order, and a fresh private directory outside the checkout.

```sh
python -m unittest tests.test_clubhead_impact tests.test_clubhead_study tests.test_hybrid_impact
python -m vision.clubheads.study /private/hybrid-run /private/paths.txt /private/head-replay
```

The [replay](../vision/clubheads/study.py) verifies the input, reference, fold and code hashes and reproduces the baseline development score. Earlier folds exclude whole dates. Each later scenario loads the same frozen flight model, pairs complete launches with the same normalized launch, and reports coverage, paired changes, tails, activity, date and strike region. Landing miss is the horizontal distance to the reference first landing, including lateral error. A negative paired delta is better. Inspect both the error and the number of readings. Do not sum the two driver samples.

| Trial | Question |
| --- | --- |
| `contact_gear`, `swap` | What does the original control predict, and what changes if the new head replaces its prior without fitting the residual again? |
| `inertia` | What changes with only the measured normal mass, retaining legacy gear and scalar recoil? |
| `flat`, `profile` | What does rotational recoil contribute, and what does adding the measured curvature change? The iron has identical geometry in both. |
| `pitch_low`, `pitch_high`, `radii_low`, `radii_high`, `registered` | Vary pitch inertia by ±25%, vary scan estimates, or test a midpoint origin with vertical displacement of 6.9 mm or 5.9 mm for the two drivers. The midpoint is an assumption. |
| `restrained` | Fit yaw and pitch mobility fractions from 0 to 1 inside each training fold. Use soft L1 on two normalized angular residuals with scale 0.008 and weak regularization toward free rotation. [Shaft impact research](https://www.mdpi.com/2504-3900/2/6/245) motivates this test. Near-zero mobility could absorb omitted mechanisms or systematic measurement differences. |
| `speed`, `speed_flat` | Use the restrained model's speed and the old model's proposed angles and spin, then redo both impulse projections. Compare with and without curvature. |

The last two rows are exploratory follow-ups to the historical replay. A later score on data already inspected cannot establish prospective improvement. Check an exact head and ball ID, loft and weight setting, measured face origin and independent strike marks on new dates. Keep the current benchmark for comparison. No camera, simulator, app or scene defaults change.
