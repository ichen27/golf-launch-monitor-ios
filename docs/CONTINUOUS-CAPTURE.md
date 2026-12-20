# Continuous capture with a hidden ball

A club can fill the camera's view of the ball before the strike. Dimple needs a stable sighting before the club arrives. The trigger chooses a recording window. An independent ball track and the existing gameplay checks determine whether to score it.

## What to do on the phone

Select the club and measure the gap under the ball. Keep the camera still. Place a ball in the selected zone and give the camera a clear view while it acquires the ball. Bring the club behind it after the camera is ready. After a practice swing the same ball should still be ready or become ready again. After moving a ball, changing the club or changing the tee height, check that the camera has acquired the new position.

It is possible to save a clip without a flight. A ball hidden throughout setup has no reliable reference. A ball hidden throughout its visible flight may leave too little evidence to fit its path. An entirely hidden impact has no directly measured contact time. A physical camera, a synchronized reference and a complete attempt count are needed to establish field performance.

## How it works

| Camera | During a cover | When the spot becomes visible again |
| --- | --- | --- |
| Behind | Keep the verified center and a delayed reference for the local surface. Check both the center colors and the perimeter. | A returning ball cancels the candidate. Sustained empty ground can request video. On a long cover, save the interval back to the last sighting. |
| Trail | Preserve placement while monitoring ball-colored motion around it. A local obstruction can last up to 350 ms. A broad obstruction has a shorter timeout. | Outgoing motion can retime the clip. A persistent white rim can confirm a partial return after 40 ms. A return cancels old motion evidence, including an audio-assisted peak. Three verified bright center samples can refresh a shadowed reference. |
| Lead | Check brightness and texture around the last stationary ball. A recent local cover allows the first moving observation up to 100 ms after that sighting. | Require the spot to clear and at least two outbound samples after a recognized cover. Discard stale pixels on rejection. Abandon the cover at 120 ms. A sample gap over 18 ms still invalidates the launch fit. |

Behind uses a stable lock in automatic regulation captures. The first image in the 16-frame burst can show the clubhead. Four consistent high-confidence pre-impact detections are required to refine the lock. For covers over 40 ms, search from the last confirmed sighting through the reveal, with 50 ms of margin on either side. The reveal is a timing hint only. A short cover or older clip keeps the original ±50 ms search. Rank eligible transitions before choosing the strongest three.
When the club passes over the address, arrival or reveal can look stronger than impact. Automatic regulation analysis searches a bounded sequence of up to 128 frames using the existing ball detector. It requires a stable early address and at least three outward observations to propose a different burst. The initial segment can point back up to four frames without additional evidence. Longer extrapolations require corroboration and are limited to six frames. Search margins include all six pre-impact and nine post-impact frames, even at an interval edge. The 16-frame launch fit still checks the actual movie clock and trajectory. A long cover requires a supported outward proposal before a launch can be returned. A clip without enough evidence stays available for review.

If the trigger and chosen burst disagree by more than one frame after rounding, or a prolonged cover was recorded, keep the trajectory for review only. The game, projected flight and shared delivery ignore those estimates. This is a conservative scoring rule chosen during development. The trigger is evaluated separately with a two-frame tolerance around the optical movement interval.
Behind can also estimate a fractional contact time from the early ball track. The fit uses sensor timestamps, row readout and a range of possible depth changes. The approaching club silhouette is a separate projected cue. A disagreement can leave a track available only in Review. The estimated uncertainty describes how sensitive the fit is to these assumptions. It has no field calibration yet.

In regulation Behind setup, **Impact sound timing** is optional and starts off. It requests microphone permission and stores peak timing only. A missing microphone leaves the optical method available. Sound includes travel time to the phone. Verify camera and microphone alignment with a separate synchronized reference before relying on this feature. Manual analysis and foam keep their own reference paths.

The native timing logic uses existing detector weights. The [temporal study](TEMPORAL-CAMERA.md) trains a separate offline classifier that does not control iPhone scoring. The separate [all-club burst experiment](ALL-CLUB-REGISTRATION.md) has a known impact window and cannot measure continuous event detection.

## Regression checks

Follow the [iOS build guide](../iOS/README.md) with matching private player and model assets. Run the regular SwingScope scheme on one simulator. Include these XCTest suites.

- `PortraitTriggerTests` exercises returns, localized dark and bright covers, glints, stale locks, camera gaps, club changes and consecutive shots.
- `PortraitAnalysisTests` exercises the bounded departure search, agreement before moving the address and archive compatibility.
- `FlightTests` exercises delayed departures, controls, ring-buffer timing and pending motion cancellation.
- `StrikeTrackerTests` and `StrikeCaptureTests` exercise continuous Lead acquisition, delayed flight, practice passes and rejected covers.

For a device comparison, record a separate attempt roster before starting the session. Include empty setup, practice passes, partial and full covers, foot traffic, successful strikes and misses. Record each position, club and height, including a driver off grass and a teed iron. Log idle time. Keep all variants of one swing together. Count captures, extra triggers, missed strikes, no-reads, onset error, actual decision latency and game launches separately. See the [measurement standard](MEASUREMENT-STANDARD.md).
