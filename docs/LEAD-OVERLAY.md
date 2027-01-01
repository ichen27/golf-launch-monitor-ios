# Reading a 1× swing replay

The Rust `swing-overlay` command adds measurements to the [two-track replay](LEAD-IMPACT-REPLAY.md) and keeps the [strike estimate](LEAD-CONTACT.md). It uses the reviewed Main recording and the whole window around departure. The display updates with each recorded exposure. A full swing window includes later evidence that a live phone would still be waiting for.

## On the iPhone

**Play** uses Lead horizontal on the rear 1× Main camera. Set up the [ball, height and target line](LEAD-MAIN.md#on-the-phone) before playing. Open the last swing from the film button during a game or use **Sessions** and tap the play icon next to a saved shot. **Original** opens the companion movie separately, when one exists. Record only, Camera Lab and historical camera records keep their own formats.

The replay shows the recorded impact burst. Pause, drag the timeline, step one exposure at a time or tap **Impact** to return to the frame nearest estimated contact. If contact is unknown the button reads **Departure**. The eye button hides the drawing so you can inspect the pixels. The summary shows complete trails and the event readings. As the replay plays, rings, the shaft and speeds follow the recorded exposure times.

- Blue tracks the clubhead. White tracks the ball. Gold shows the observed shaft and its 2D angle relative to straight. The faint mat grid and 0° arrow use the saved alignment. They depend on the measured height, tee and aim.
- Club speed, attack and path use a regularized approach arc fitted to pre-contact rays. A short track, the assumed arc and a millisecond of contact timing error can substantially change these readings. The face angle uses five candidate templates spaced 8° apart. The strike crosshair shows estimated offsets in millimetres, including offsets outside the nominal face. These estimates assume a face strike and cannot identify the actual contact surface.
- Ball speed and launch angle require the app’s accepted 3D launch. An unsuccessful launch may still have visible ball positions and an independently timed club approach. Missing values appear as dashes. When the ball fit fails, the reason appears under **Recorded shot**.
- The native app fit uses the shot’s image planes, timing, calibration and detector output. It can differ from the offline Rust study below, which has a marked window and its own tracks. The app stores a small synchronized replay record with the burst. Existing Main archives can recover it in memory when the original 1080p frames and sufficient metadata survive. It never changes the original score, launch, carry or study labels.

## Reading the offline replay

- **Blue** follows the approximate center of the visible clubhead. **White** follows the ball. A ring marks the current observation. Short dashed connections bridge gaps. A trail can remain after the last observation.
- **Gold** follows the visible shaft. The angle runs counterclockwise from the projected forward line toward the grip. An angle of 90° means perpendicular to that line in the image. Camera perspective affects it. A true shaft lean or lie angle would require additional geometry.
- **Mint** marks the original address and the 0° target direction. The 10 cm grid uses the setup’s mat direction and a level reference plane one ball radius below the resting center. A tee, an uneven lie or a misaligned mat can shift the reference. There is no independent measurement of ground height or target azimuth here.
- **The clock** counts milliseconds from estimated contact, which can fall between frames. If unavailable the clock uses marked departure. The replay advances four recorded exposures per second. The final hold returns to the exposure closest to contact with a shaft reading within 4.2 ms, or to the nearest frame if unavailable. The clock and rings move back to that frame and the full trails remain visible.
- **Speeds** in mph are fitted velocities at supported exposures. The club switches to the estimated impact speed at contact. The ball switches to launch speed after the last supported exposure. A dash means unavailable. “Short fit” flags a speed based on just three supported exposures. The fit uses the original event times, independently of the playback rate.
- **Angles** are in degrees. Positive attack and launch point up. Positive swing path and face point to the golfer’s right of straight. Path is the clubhead velocity direction at contact. Face is the horizontal normal of the fitted template, limited to −16°, −8°, 0°, +8° or +16°. “Fit limit” flags a value at the edge of this search. The coarse face estimate should stay experimental.
- **Strike** uses the same signed toe and high offsets as the contact report. The crosshair has 10 mm ticks and expands for large offsets. The estimate assumes face contact. It cannot establish whether the ball hit the face, edge or shaft.

## Reproduce the replay

Use a locked Rust build, FFmpeg with libx264 and a readable scalable font with degree, multiplication and dash characters. Follow the [Main protocol](LEAD-MAIN.md) for the private reviewed field directory and [impact replay](LEAD-IMPACT-REPLAY.md) for the matching v2 tracks.

```sh
cargo build --locked --release --manifest-path rust/lead/Cargo.toml --bin lead
b="${CARGO_TARGET_DIR:-rust/lead/target}/release/lead"
"$b" contact-predict "$FIELD" "$TRACKS" "$CONTACT"
"$b" swing-overlay "$FIELD" "$TRACKS" "$CONTACT" "$FONT" "$NEW_DIR"
```

Use a new contact file or skip the prediction command if the matching file exists. The output directory must be new. The command checks the recording, reviewed shot set, exposure times, address, contact axes and track digest. Neither command takes TrackMan labels. Keep the recordings, derived videos and per-shot reports private.

Each `swing-ID.mp4` uses a native-scale crop in a 1600 × 900 layout. `metrics.json` contains 37 samples per series and both input digests. Frame times in seconds and event times in milliseconds share the marked departure origin. Index 12 is the marked departure. The stored face and strike hypotheses come directly from the matching contact run. The source tracks remain in the associated v2 file.

## What limits a reading

The shaft search tests moving ridges of either contrast polarity above the head. It excludes the ball and requires evidence across multiple heights. Adjacent frames can strengthen a candidate. An apparent turn greater than 11° between exposures triggers an image search among supported alternatives consistent with both adjacent lines. Unresolved conflicts are dropped. This is a heuristic for rejecting moving shadows. It may also reject a true fast rotation. The short shaft hint from the contact template only breaks close ties.

The club fit uses a regularized downswing arc with a 1.36 m radius prior. It uses the contact time independently of any flight fit so a questionable launch can retain a club estimate. The ball uses the short flight reconstruction with nominal lift, drag and gravity. Each fit needs at least three supported exposures. A launch also needs early evidence and, when contact is available, agreement on timing to within half a nominal frame. The initial tracks remain available on a rejected fit.

These diagnostics use one marked session with an uncertain mount, optical distortion and sensor row timing. An independent evaluation needs new sessions, a measured target line and separate references for shaft pose and face contact.
