# Range, courses and saved sessions

The iPhone and Mac Catalyst apps share the same session history format. Each installation has its own local archive. Mac Catalyst supports recording review with example clips. Use iPhone or its simulator for gameplay. iPhone camera capture requires permission and a compatible device.

## Shared display

The app embeds a single Unity player. [GolfSurface](../iOS/App/GolfSurface.swift) puts the Metal view behind the accessible controls and restores the previous frame after a saved replay closes. The app pauses the player when no game is visible. [GolfRuntime](../iOS/App/GolfRuntime.m) loads only the framework in the signed app bundle.

The bundled session page still owns the physics clock, map taps, shot records, club colors and HUD. SwingScope registers the one-way `golfDisplay` handler and attaches Unity before loading the page. A failed launch leaves the page unloaded and reports the problem. WebGL is limited to standalone browser demos. [The display adapter](../course/display.js) sends the layout, viewport, aim and up to 199 positions ending at the current interpolated sample. The range and pin challenge use forward and right in metres. Pebble uses east and south in metres. [SwingScopePlayer](../Unity/Assets/SwingScopePlayer.cs) converts these to Unity coordinates and places the trace against the rendered terrain. The view and map rectangles are normalized from the upper left. The transparent overlay uses the same tee-to-pin axis, span and aspect ratio as the overhead camera. See [Golf scale](GOLF-SCALE.md) for dimensions and validation.

Only the existing session and camera handlers can persist a score or request a capture. Replays and Shot Lab receive a display handler and a readiness handler only. Returning to a saved round uses its existing stroke IDs, lie and checkpoint. The player never estimates a second launch or advances a saved round.

## Play and review

1. Choose **Range**, **Play a Course → Pebble Beach** or **Closest to the Pin**. From round setup, **Back** returns to the course list. Under **Position**, tap **Behind** or **Trail side**, then **Set up camera**. Leaving the setup screen before starting creates no session. Starting play saves the session even before the first swing. Back 9 begins on hole 10.
2. Follow [camera setup](../iOS/README.md#play-a-swing). For **Behind**, frame the body, set the square and start the selected game. For **Trail side**, position the square, enter **Lens height**, tap **Mark aim** and start the selected activity. Place one ball in the zone and wait for Ready. The game plays automatically from the analyzed clip. The simulator offers a labeled example. **Preview controls** opens the manual workflow with presets and, on the course, launch entry and CSV import.
3. In course play, accept the result to update the lie or complete the hole. A mulligan keeps the original video and marks the stroke as excluded. Replay never adds a shot. Only completed holes contribute to the scorecard. Automatic putts are part of the approach result.
4. Open **… → Review shots** at any time between shots. **Save & exit** leaves the session open. **Finish session** or **Finish round** closes it for play. Finishing directly on a completed hole also counts its automatic putts.
5. From **Sessions**, open any session for its summary and shot list. Select a shot to watch its video, inspect readings or export the JSON and movie. **Resume** restores the camera and unfinished session, including a course result awaiting a decision. Check alignment again before swinging. Recordings from before session support appear in **Earlier shots**.

## Saved course replays

Choose **Course replay** beside a shot in **Review shots** or **Sessions**, from its details, or while watching its camera clip. This opens the 3D map for the saved shot, including the original hole or target. Use the timeline, pause, restart or tap **Landing** to freeze at first contact. Scrubbing also moves the camera to the corresponding point in the flight.

The app saves the map ID and the original game stroke, including timestamped positions, aim, first landing time, carry and roll. Course shots also retain the lighting at launch. The 3D player reads those samples directly, so later physics changes do not recalculate an old result. The map uses the installed graphics. This is an interactive replay stored in shot.json. The original swing.mov stays separate.

Older shots with a game trace use their target field to identify the original map. Older course shots use sunset lighting. A shot that never played in the game has no course replay, even when camera analysis can recover a track later. A saved game trace can play without its movie. The read-only player has no camera or session messaging access and cannot change the score or lie.

## Video and shot tracer

**Replay last** pauses live shot detection between swings. **… → Replay last shot** also works while reviewing a course result. In **Review shots** or **Sessions**, tap the play icon for a recording or the rest of its row for details. Return with **Done** and wait for **Ready** before swinging again.

The green line follows timestamped ball centers on the video, starting at the calibrated ball position at estimated impact. The white ring marks the latest tracked point. The tracer stops at the last observation and leaves breaks across longer gaps. Play at ⅛, ¼, ½ or normal speed. **Simulated flight** separately animates the estimated regulation trajectory in still air from the side or above. The camera cannot observe the rest of the flight indoors.

When an older camera recording has no reliable flight, replay can retry analysis locally with the saved setup and current detector. A recovered trace is for viewing only. The saved result, shot count, score and original video stay unchanged. Clips without a reliable path still play as video. Virtual shots retain their rendered flight video.

## Automatic capture and playback

Drag the 200 × 200 placement square in the 960 × 540 live analysis view. The equipment menu’s **Reset ball zone** restores its default position. You can leave the square empty during setup. Yellow stripes mark areas outside the working range or locked aim tolerance. Tap two points on a straight mat edge parallel to your intended shot line, near end first. The dashed line previews the direction through the zone center or the nearest usable grid sample. This point never arms the camera. After **Start playing**, place one ball in the square. Two scans must agree within three pixels before a ball is confirmed.

Pale dots show a visual estimate of a level surface. The phone samples color and brightness below the center of the square, follows similar neighboring patches and projects a 15 cm grid using gravity, field of view and lens height. Shadows, uneven lighting and objects that match the mat can mislead it. The overlay does not measure elevation, slope or obstacles and does not alter flight physics.

The live view fades over the game while waiting. Once armed, the game returns to full opacity. The camera button brings the overlay back for inspection. For each new placement the app moves the shot origin and keeps both mat points fixed. Older recordings use the original ball and target markers. It freezes that placement through impact and saves it with the clip.

BallNet can miss colored balls against light floors. A separate check finds compact saturated disks by shape, color and contrast with their surroundings, independent of the white highlight mask. During analysis, this check can extend a track only after seeing a matching disk at the aligned tee. These geometric candidates rank below accepted network predictions. Similar round objects can still be mistaken for balls, and severe motion blur or low color contrast can suppress detection.

For colored balls, a second tracker follows motion blur after a confirmed color match at rest. It checks hue, shape and the direction of elongated streaks. The short dimension estimates ball width, scaled relative to the known resting diameter. The normal launch fit takes priority. The fallback needs at least eight tracked positions, a plausible size at rest and the same launch quality checks. Streaks cannot supply optical spin. Dim light, a similar background color or severe blur can still cause missed readings.

The phone checks for a stationary ball inside the square and at least 250 ms of stable color inside the ball marker. A large color change over three consecutive frames flags a possible departure. A visible rim of the same saturated ball color can veto a trigger when the shaft crosses the center. If the original appearance returns for three frames during post-roll, the app cancels the trigger and keeps watching. Long, complete occlusions can still trigger a recording. The encoder keeps about two seconds of compressed frames in memory and ends the clip 220 ms after the trigger. A short setup may produce a shorter clip. The tracker ignores stationary background candidates when starting a track. If the full flight fit fails after more than 80 ms, the solver retries the first 75 ms once, requiring at least ten observations spanning 40 ms and the same fit checks. This limits the effect of a later deflection. Spin may be optical or estimated. A no-read keeps the available clip and leaves the lie and score unchanged. Attempts that never trigger do not create a clip.

The map accepts the saved speed, elevation, direction, spin and axis. For foam it uses the projected regulation launch. Launch and spin errors affect the entire simulated flight. A single rear camera cannot independently verify the landing from an indoor net. The game interpolates the timestamped physics trace at normal speed. The tracer ends at the current ball position. On the course, the view pans from the tee before moving along the ball’s earlier path. A full shot gets a 0.7-second head start. The camera accelerates into a one-second delay, rises to one side of the arc, and settles at first contact to watch the roll. Short shots use a shorter delay and less lateral movement. On the range and pin challenge, it rises and travels downrange with the shot. The camera follows through bounce and roll in live play and saved replays. Range markers show first impact. Total distance includes bounce and roll.

When adding a renderer, check `window.swingScopeAuto`. Use [swingInput](../course/playback.js) with `window.webkit.messageHandlers.swingWatch` to wait for one capture while the map is ready. Pass its ID and launch values unchanged in a capture stroke. Await the shot acknowledgement before starting the animation. The app saves the stroke first and holds the reply for the chosen display delay. Keep preset controls hidden and rearm only when ready for the next stroke. No-read handling stays native. Preview controls continue to use the manual record event.

## What gets saved

New iPhone games record `cameraModel` as `swing` for **Behind** or `horizontal` for **Trail side**. Each shot keeps its own available analysis and calibration. For older rounds, `portrait: true` restores **Behind** and an absent or false flag restores **Trail side**. Older app versions could change the flag when continuing a round in portrait, so an old flag alone cannot establish the camera for every historical shot. Existing files are not rewritten on launch. [Lead side](STRIKE.md) and [Trail impact](TRAIL-IMPACT.md) are available in Range and Shot Lab. Their unscored attempts appear under **Sessions → Saved impacts**. **Keep last 6s** in either impact view saves a separate video in **Sessions → Clips**.

Guest retains the original Documents library. Each [signed-in golfer](../iOS/README.md#your-golf-profile) has a separate library under `Library/Application Support/Golfers/<golfer UUID>`. SwingScope records, FullSwings clips, Strike and Horizontal Close bursts stay with the recording owner. Records without a golfer ID belong to Guest. Editing a profile name leaves its library in place.

Inside each SwingScope directory, Sessions/&lt;session UUID&gt;.json holds the stable map ID, mode, title, start and optional end time, and latest game checkpoint. Each &lt;shot UUID&gt; directory holds shot.json and swing.mov. JSON writes use atomic replacement. Timestamps are ISO 8601. Shots refer to the session by roundID and have an independent sequence number, so incomplete swings and mulligans remain identifiable.

- Camera shots retain the original silent video. Example shots retain their synthetic source clip. Available calibration, frame times, tracking, launch, spin and its source, foam projection, manual references and errors stay with the same shot.
- A preset, manual entry or CSV launch gets a labeled four-second H.264 side view rendered from the saved flight trace. This shows the ball flight only. The app retries an interrupted render when you reopen the shot. A camera failure cannot be reconstructed this way.
- Map results include the launch used for play, conditions, club and power where supplied, flight, landing, roll, lie and scoring or target context. Flight distances and foam-to-regulation projections are simulations. Missing estimates stay unavailable. The importer keeps only the selected launch values from a CSV.
- Storage is local, with no automatic cloud sync or pruning. Videos consume device space. Export important shots before removing the app. A failed capture or full disk can prevent a movie or record from being saved.

## Add a map

1. Give the map a permanent ID and a unique HTML resource name. Bundle a self-contained offline file in [project.yml](../iOS/project.yml) beside the existing examples. Run `cd iOS && xcodegen generate` and commit the project changes. Keep older IDs resolvable so their sessions can resume.
2. Register a course in [GameMap.courses](../iOS/App/Games.swift) with its hole count and `.web(resource: "nameWithoutExtension")`. The launcher shows a chooser when multiple courses are present. To replace the practice view, keep the `range` ID and update its resource. The three home buttons each start their own session type.
3. Use [sessionBridge](../course/session.js) and [the bundled page host](../iOS/App/CourseView.swift). The host restricts navigation and accepts messages from the bundled top-level page. The renderer owns geometry, physics and scoring. Swift owns session selection, shot IDs for captures, file paths and media. A native renderer can use [Session.accept](../iOS/App/GameBridge.swift) with the same typed events. The standalone Unity scene and browser previews have no native archive.
4. At startup, read `window.swingScopeSession`. A new session has no snapshot. On resume, restore `state`, an optional pending course `shot`, and `marks` for earlier strokes. Each mark contains `club`, `hole`, and `end` in the same local metres as the trace. For pin games `end` is the scored first contact. The practice fields `miss`, `carry` and `target` use yards. Pending strokes and mulligans are excluded. The current hole filters the course history, and saved individual replays show only the selected stroke. Render these without sending a new stroke. See [course play](../course/app.js) and [range play](../course/range/play.js).

### Closest to the Pin

The app injects `window.swingScopeMode` at document start. Its values are `range`, `course` and `closest-to-pin`. Range and Closest to the Pin share the packaged range renderer until a dedicated pin map is available. The native host opens the selected game directly, without a second mode picker. A plain browser can continue to offer both practice options.

To plug in a dedicated pin map, bundle a self-contained **closest-to-pin.html** as a resource through iOS/project.yml and regenerate the Xcode project. The launcher automatically prefers it for new pin games. Earlier ten-flag sessions retain the cove-pins map ID and reopen on the packaged range renderer. The dedicated map gets the closest-to-pin ID. If its layout changes later, register a new map ID and preserve the old renderer for existing sessions.

- Send a checkpoint on target selection. Use number 1, an empty scores array, no pending stroke and a positive target in yards. Each yardage identifies one flag. Use the same target in each stroke and its checkpoint. Range uses target zero.
- Fill in `first` for the first impact in metres, `remaining` for horizontal distance from first impact to the pin in metres and `onGreen` for a hit on that target green. Roll is preserved separately. Distances are shown in feet. See [rangeStroke](../course/rangeSession.js) for the reference implementation.
- Keep landing and final position distinct. The ten-flag game uses the selected circle as a green and models the surrounding area as flat fairway. A ball that bounces off the selected green still qualifies. Rolling onto it after landing short does not qualify. For older saves, use onGreen to score because earlier versions wrote fairway for every landing.
- Restore the selected pin from state.target and prior attempts from marks. Count shots at the current target. The smallest on-green distance wins per target, with the earlier shot winning an exact tie. Misses, different pins and incomplete captures never replace that best. Sessions keep every shot and video regardless of eligibility.

![A 175-yard pin attempt in the iPhone simulator](../examples/ios/closest-to-pin.png)

Tap the trophy in [saved shots](../examples/ios/pin-history.png) to open the winning attempt and its video.

### Event contract

Use `sessionBridge(window.webkit?.messageHandlers?.swingScope)`. When active, await `bridge.send(action, state, shot)` before continuing. It sends a JSON string containing those fields. Serialize requests, handle rejection visibly and keep the round open for recovery. The authoritative shapes are [GameCheckpoint, GameLaunch and GameStroke](../iOS/App/Games.swift). The message size limit is 512,000 bytes.

| Action | Behavior |
| --- | --- |
| `record` | Send the current checkpoint without a pending stroke. The reply is null on cancellation or insufficient measurements, otherwise a shot UUID, club and five launch values. Simulate that launch and send a capture stroke with the returned UUID. |
| `shot` | Use a fresh UUID for preset, manual and CSV shots. Send the pre-shot state and complete stroke before animation. Course state has the same UUID in pending. Range has no pending stroke. The host writes the result and links the movie. |
| `checkpoint` | After accepting a result or changing holes, save the new position, scores and stroke count with no pending ID. |
| `mulligan` | Send the original pre-shot checkpoint with pending cleared. The host retains the stroke and marks it as a mulligan. |

The hole number is one-based (1 on the range). Scores has one entry per course hole, null until scored, or is empty on the range. The stroke number is the pre-shot count plus one. Aim and wind bearing are in radians, wind and ball speed in mph, launch angles and axis in degrees, spin in rpm. Positions are local horizontal pairs in metres. Each trace sample is [elapsed seconds, first horizontal coordinate, second horizontal coordinate, height in metres]. On the range the horizontal axes are forward and right. The range target is in yards, zero for the centerline, and the aim offset is in degrees.

### Verify a map change

For solver changes first [regenerate all engine bundles and fixtures](ENGINE.md#rebuild-and-verify). For map-only changes, rebuild the bundled maps and run the physics and bridge tests.

```sh
cd course
npm ci
npm run build
npm run range
npm test
```

Then run the [Xcode tests](../iOS/README.md#interpretation-and-tests). Verify a preset, a recorded or example shot, an incomplete reading, save and relaunch, and video playback. For a course also test a penalty, replay, mulligan and next hole. Use a physical phone to verify real camera timing and storage.
