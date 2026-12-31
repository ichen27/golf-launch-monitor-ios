# Delivery-dependent impact response

Use this optional calibration to compare a single equipment study against
a bounded response to speed, obliquity and strike position. It operates on
the detached head and face compiled by Arc Lab. That engine still resolves
one collision with its friction and energy constraints, then flies the ball.
This is private, offline range analysis. Keep every input file, coefficient
set and generated layer out of Git, training, evaluation and app builds.

## Compare the same deliveries

Use a trusted checkout matching the material engine fingerprint and the
verified source scene. Run from the repository root with the [Rust CLI](RUST-IMPACT.md)
and Node. Choose two new output paths.

```sh
lead trackman-replay "$SCENES" "$ARC" "$BASE" "$EXPORT" \
  --golf-study "$STUDY"
lead trackman-replay "$SCENES" "$ARC" "$TEST" "$EXPORT" \
  --golf-study "$STUDY" --impact-response "$RESPONSE"
```

The second review writes the version and original file hash to
`Review.json`. Compare the Club rows of `Replay.csv` including no-reads.
Launch and Matched do not use the impact response. If evaluating
[normalized range air](RANGE-AIR.md), use the same air setting on both
sides. Reserve entire recording sessions before choosing coefficients.
A better comparison with normalized range landings provides no direct
validation of head geometry, turf or the motion of a real ball.

## File format

Supply an object with exactly these fields.

- `version` is `impact-response-v1`.
- `studyDigest` is the lowercase SHA-256 hex digest of Node's UTF-8
  `JSON.stringify(study)` after parsing. Preserve property order. Use
  `studyDigest` from `vision/impact_response.mjs` to compute the binding.
  This binding is separate from the hash of the original file bytes.
- `byClub` has exactly the club names from the base study's
  `impact.byClub`. Each contains only `referenceLoft` (degrees, 0 to 70)
  and `coefficients` (five rows of 17 finite numbers, magnitudes at most 5).
  Specify a single mapped study with direct normal response, tangent,
  pressure and shear for every head. Family fallbacks, equipment libraries
  and optional-geometry routing cannot be combined with this format.

A zero matrix is a neutral control. Each row is dotted with the basis from
`terms` in the module. In order, the rows modify normal restitution, vertical
tangential restitution, symmetric shear coupling, toe pressure position in
mm and upward pressure position in mm. Maximum absolute changes are 0.14,
0.36, 0.18, 1.2 mm and 1.2 mm. Further bounds limit the response and reject
any final pressure offset above 4 mm in magnitude.

The basis is computed only from the named club and the seven delivery
fields. The module defines exact offsets and scales. Its terms in order are
a constant, five hyperbolic tangents (attack, relative loft, toe velocity,
normal velocity, strike height), attack, relative loft, their product,
normal speed, obliquity, downward speed, two centered squared strike
coordinates, toe offset, the strike coordinate product and strike height.
Each is clipped to ±2.7. No launch label, session, spin, endpoint, lie or
swing radius selects the response.

## Test

`cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- response_profile` exercises a synthetic file
and malformed inputs. Set `ARC_MATERIAL_CHECKOUT` for the engine checks.
Set `COUPLED_SCENES` too and install OpenUSD for the review receipt test.
