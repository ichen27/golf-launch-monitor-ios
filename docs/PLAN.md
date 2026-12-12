# SwingScope plan

Last updated: 2026-12-12

## Goal

An iPhone app that tracks golf shots with the camera, reports launch-monitor
numbers, and drives a simulator. TrackMan is the benchmark and the source of
training data.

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

- **Default: overhead.** The phone sits on a tripod arm above the target line
  and about 0.5 m ahead of the ball, pointing straight down, with the long side
  of the frame along the target line.
- **Height is adjustable.** 3 to 4 ft works with the ultra-wide lens; 2.5 to 3 m
  works with the main lens. The app measures its own height and adapts, and
  tells the user how many frames of a drive that setup will catch.
- **The tripod cannot straddle the ball.** It stands on the far side from the
  golfer with a horizontal arm reaching over, so the legs stay out of the swing.
- **Second supported setup: side-on**, on a ground tripod facing the golfer.
  It is the easiest rig and the portable option.
- **With two phones:** overhead plus side-on. Between them every number is seen
  directly by one camera.
- **Not behind the ball.** That position suits radar units such as TrackMan and
  Garmin, which measure speed toward or away from themselves. A camera measures
  movement across its image well and depth poorly, so behind the ball it loses
  ball speed.

Why overhead: the lens has to sit at right angles to the target line so ball
speed stays in view. Along that arc one number always falls into depth, either
direction (side-on) or launch angle (overhead). A geometry model puts the two
close together, with overhead slightly ahead, and overhead also sees club path
and face angle, gets a plain mat as background, and can track putts.
Diagram: https://claude.ai/artifact/5D5nJBk7fNjeRxM6ff3qTQ

These rankings come from a geometry model under ideal conditions (half-pixel
tracking error, known ball start, no blur). They have not been tested on real
footage.

### Everything else

- **LiDAR is for setup only** (phone height, ground plane). It cannot track the
  ball: depth updates at 60 Hz at most and range is about 5 m. Phones without
  LiDAR use the ball's known diameter for scale.
- **Two stages, not one.** Video to launch numbers, then physics to flight. We
  do not train video straight to distance.
- **Spin is estimated.** At 240 fps a wedge shot turns more than half a
  revolution between frames. Spin rate and axis are predicted from speed, launch
  angle and club delivery, the same way TrackMan estimates them indoors.
- **Three kinds of training data.** A maths simulation for the geometry, a
  rendered simulation (Blender first, Omniverse optional) to pre-train ball and
  club detection, and real footage beside a TrackMan for truth. Accuracy is only
  ever reported from real footage.
- **Languages.** Models are built and tuned in Python, then ported to Swift.

## Phases

| # | Phase | What gets built | Needs |
|---|---|---|---|
| 1 | Flight model | Physics of ball flight in 3D, tuned to TrackMan's published tour averages, then to our own data | Nothing |
| 2 | Spin estimate | Spin rate and axis from speed, launch angle and club delivery; cleanup of mislabelled TrackMan shots | TrackMan export |
| 3 | Launch maths | Code that turns ball positions in the image into speed and angles, for any tripod height or lens | Nothing |
| 4 | Rendered simulation | Labelled synthetic footage, using the flight model for ball paths, to pre-train detection | Phases 1 and 3 |
| 5 | Recorder app | 240 fps capture, impact trigger, setup calibration, saved clips with metadata | Mac with Xcode |
| 6 | Real data | Sessions recorded beside a TrackMan, overhead and side-on together | Phase 5, TrackMan time |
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

## What is already in this repo

13 Swift files from an earlier prototype. There is no Xcode project file and no
tests, and the code has not been built in this plan's work.

| File | What it does now | Plan |
|---|---|---|
| `Services/CameraService.swift` | 240 fps on the main lens, 1/2000 s exposure, half-second frame buffer, impact trigger from the motion sensor with sound as an alternative | Starting point for the recorder. Make sound the default trigger, shorten the exposure, add the ultra-wide lens and height calibration, save clips with metadata |
| `Services/BallTracker.swift` | Finds the ball with Vision circle and contour detection; scales from ball diameter in a single flat view | Replace the maths with the 3D fit from phase 3 and the detection with the trained detector from phases 4 and 7 |
| `Services/BallFlightCalculator.swift` | 2D flight with constant drag and hand-set lift; spin from a per-club lookup; roll as a percentage of carry | Replace with the phase 1 flight model and the phase 2 spin estimate |
| `Models/`, `Views/`, `Services/DataStore.swift` | Sessions, shot history, stats and settings screens | Keep |

Known problem: `ShotData` and `ClubType` are each defined twice, in `Models/`
and again in `BallFlightCalculator.swift`, so the files will not compile
together as one target.

## Rules for TrackMan sessions

- Set the club correctly and hit in blocks by club. With the wrong club
  selected, TrackMan's estimated spin, carry, height and landing angle for
  those shots are wrong, not just mislabelled.
- Use Titleist RCT balls or hit outdoors, so spin is measured and not estimated.
- Record whether normalisation was on, the ball type, and indoor or outdoor.
- Ball speed, launch angle and launch direction stay trustworthy even when the
  club was set wrong.

## Still open

- **Club detection.** A fixed distance ladder was rejected. The current
  suggestion is to infer the club from ball speed, launch angle and smash
  factor and let the user correct it. Parked until the flight model is done.
- **Indoor or outdoor.** Indoor into a net is assumed and not yet confirmed.
- **Launch angle from overhead.** Workable in the geometry model; unproven on
  real footage.
- **Ultra-wide at 240 fps.** Needs checking on each iPhone model we support.
- **Indoor lighting.** Short exposures need bright, flicker-free light.
- **TrackMan's terms.** Check them before relying on its output to train a
  competing product.
- **Phone safety.** A low overhead phone must stay out of the path of high
  wedge shots, and a side-on phone sits where a shank goes.

## Status

Planning is done. Phase 1 has not started.
