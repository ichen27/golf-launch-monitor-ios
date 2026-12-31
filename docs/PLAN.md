# SwingScope plan

Last updated: 2026-12-12

## Goal

An iPhone app that tracks golf shots with the camera, reports launch-monitor
numbers, and drives a simulator. TrackMan is the benchmark and the source of
training data.

See [model design and validation](MODELS.md) for the current three-metric prototype, its synthetic benchmark and the remaining work on setup, club speed and spin.

## How the pieces fit

1. **Recorder.** The phone captures 240 fps video around impact.
2. **Launch model.** Video in; ball speed, launch angle, launch direction and
   club speed out. Spin rate and spin axis are estimated, not measured.
3. **Flight model.** Launch numbers in; carry, height, curve and landing out.
4. **Simulator.** Range, games and later courses, shown on a second screen,
   because the phone is busy being the sensor.

The five launch numbers (ball speed, launch angle, launch direction, spin rate,
spin axis) are the contract between the layers. Anything that produces them can
drive the flight model and the simulator: typed-in values, a TrackMan export, or
our own launch model.

## Decisions so far

### Camera position

The preferred position is directly behind the ball. Indoor nets and outdoor
ranges have equal priority. A single rear view makes speed hard to distinguish
from vertical launch. Test short and long tracks separately, including missed
reads. Overhead and side-on views remain useful as comparisons. Two views of
ball position alone cannot establish rotation.

See the [research protocol](RESEARCH.md) for the initial simulation assumptions.
Nothing in these experiments establishes real-device accuracy.

### Everything else

- **LiDAR is for setup only** (phone height, ground plane). It cannot track the
  ball: depth updates at 60 Hz at most and range is about 5 m. Phones without
  LiDAR use the ball's known diameter for scale.
- **Two stages, not one.** Video to launch numbers, then physics to flight. We
  do not train video straight to distance.
- **Spin is estimated.** At 240 fps a wedge shot turns more than half a
  revolution between frames. Spin rate and axis are predicted from speed, launch
  angle and club delivery, subject to validation. Reference devices can measure or estimate spin differently.
- **Three kinds of training data.** A maths simulation for the geometry, a
  rendered simulation (Blender first, Omniverse optional) to pre-train ball and
  club detection, and real footage beside a TrackMan for truth. Accuracy is only
  ever reported from real footage.
- **Languages.** The [original proposal](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/PLAN.md) described training in Python. Use Rust for modeling, training, evaluation and tests, with Swift for iPhone integration.

## Phases

| # | Phase | What gets built | Needs |
|---|---|---|---|
| 1 | Flight model | Physics of ball flight in 3D, tuned to TrackMan's published tour averages, then to our own data | Nothing |
| 2 | Spin estimate | Spin rate and axis from speed, launch angle and club delivery; cleanup of mislabelled TrackMan shots | TrackMan export |
| 3 | Launch maths | Code that turns ball positions in the image into speed and angles, for any tripod height or lens | Nothing |
| 4 | Rendered simulation | Labelled synthetic footage, using the flight model for ball paths, to pre-train detection | Phases 1 and 3 |
| 5 | Recorder app | 240 fps capture, impact trigger, setup calibration, saved clips with metadata | Mac with Xcode |
| 6 | Real data | Sessions recorded beside a TrackMan, rear view in both environments | Phase 5, TrackMan time |
| 7 | Accuracy | Fine-tune on real footage, measure against TrackMan, move the models onto the phone | Phase 6 |
| 8 | Simulator | Range view, bounce and roll, games, then courses and putting | Phase 1 for a first version |

Phases 1 to 4 need no hardware. Phase 5 can run in parallel.

### Phase 1 in detail

The flight model steps the ball forward in small time slices under gravity,
drag, and lift from spin, with spin decaying during the flight. Inputs are the
five launch numbers plus temperature, altitude and wind. Outputs are carry,
side, peak height, landing angle, hang time and the full path.

How strong drag and lift are depends on the ball's speed and spin through a
handful of adjustable numbers. The plan is to start from published formulas,
tune them so the model reproduces TrackMan's PGA Tour averages (12 clubs, each
with launch numbers plus carry, height and landing angle), check the result
against the LPGA averages, then re-tune on our own shot-by-shot data.

## Starting from scratch

The earlier prototype (13 Swift files under `SwingScope/`) was removed on
2026-12-12, and every phase is built new. The old files remain in git history
at commit `f5c30c9` if anything from them is ever wanted.

## Rules for TrackMan sessions

- Set the club correctly and hit in blocks by club. With the wrong club
  selected, TrackMan's estimated spin, carry, height and landing angle for
  those shots are wrong, not just mislabelled.
- Use compatible balls and verify the measurement status of spin rate and axis separately.
- Record whether normalisation was on, the ball type, and indoor or outdoor.
- Screen speed and angles for measurement flags independently of club labels.
- Record a player code for each shot. A single session may include multiple golfers.

## Still open

- **Club detection.** A fixed distance ladder was rejected. The current
  suggestion is to infer the club from ball speed, launch angle and smash
  factor and let the user correct it. Parked until the flight model is done.
- **Indoor or outdoor.** Both are required. Evaluate them separately.
- **Launch angle from overhead.** Workable in the geometry model; unproven on
  real footage.
- **Ultra-wide at 240 fps.** Needs checking on each iPhone model we support.
- **Indoor lighting.** Short exposures need bright, flicker-free light.
- **TrackMan's terms.** Check them before relying on its output to train a
  competing product.
- **Phone safety.** A low overhead phone must stay out of the path of high
  wedge shots, and a side-on phone sits where a shank goes.

## Status

The first flight simulator, spin baseline and [rendered rear-camera tracking experiment](VISION.md) are implemented. The phase order above is the original proposal. The [iPhone recorder and Mac replay](../iOS/README.md) support target alignment, frame inspection and paired shot export. The next feasibility test is physical iPhone capture against synchronized reference measurements indoors and outdoors.
