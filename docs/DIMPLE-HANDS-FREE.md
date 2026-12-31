# Voice and club detection in Dimple

Open **More → Settings** or tap the waveform in camera setup or during play. Your choices carry across Behind, Trail and Lead and persist when you leave the app. Try **Hear sample** in Settings to check volume and direction before hitting a ball. Each switch works independently. Existing spoken-result preferences are preserved. The other features start off.

| Switch | What it does |
| --- | --- |
| Speak shot results | Hear the first ready cue, club confirmations, no-reads and valid carry estimates. **Options** controls left and right. Tap **Repeat last result** to hear the most recent valid result in the session. |
| Detect club markings | Point a legible club marking at the camera before addressing the next ball. Hold it upright, centered, sharply focused and steady for about a second. |
| Voice commands | Allow microphone and speech recognition access. When the orange mic appears, say “Dimple, seven iron”, “Dimple, fifty-six degree wedge”, “Dimple, repeat” or “Dimple, mute”. Mute turns off spoken output. The command switch stops listening. |

## Choosing a club

Dimple reads text such as **7i**, **5H**, **3W**, **PW**, **56°** and **Driver** in the live preview. Three consistent observations are required. It cannot infer the model of an unmarked club. Scan before putting a ball in the zone to avoid obscuring a locked ball. Reflective, worn or very small stamps can be difficult to read.

A bare **7** prompts for club type. Turn on **Options → Bare numbers are irons** if you prefer. A bare **6** or **9** still prompts for confirmation. Dismiss the prompt to keep the current club. Manual selection stays available. Check the displayed club and tee height before playing, especially when switching to a driver. Standard Trail remembers the last driver tee setting and starts at 35 mm without one. Leaving driver returns to the mat.

## Coverage and scoring

- Behind, standard Trail, [Lead](STRIKE.md) and [close Trail](TRAIL-IMPACT.md) support Range, Course, Closest to the Pin and Shot Lab. Tap the waveform in setup or during play.
- Close Trail accepts Driver and 7 iron. Lead and close Trail require a regulation ball for play. Foam remains a replay check on those mounts. A saved launch without a playable flight has a separate spoken cue and leaves the turn open.
- Club changes are gated during capture and analysis. Commands pause while Dimple speaks. Backgrounding, leaving capture and opening review retire live requests. Saved replays and sample shots do not announce new results.
- Game announcements follow an accepted capture at first landing or on advance after skipping. The first contact point relative to aim determines the side. Roll and distance to the pin are excluded. A result is spoken at most once automatically. Missing or rejected readings never substitute another ball or club estimate.
- Dimple rounds to whole yards. It omits side when unavailable, below half a yard or above 100 rounded yards. A carry rounding to zero gets a short-shot cue. Invalid carries and values above 400 rounded yards stay silent.

## Audio and privacy

Camera text recognition runs locally on a throttled preview. Voice input uses on-device English recognition when available. It shares one microphone tap with impact detection. Speech recognition receives no audio during playback and the short echo guard. Impact audio is also suppressed during that interval, so let the prompt finish before swinging. Dimple does not save command audio or send it to a speech service. Speaking results and scanning clubs do not require permission to recognize speech.

The private Matilda pack has 39 club names, 12 status prompts including `state.launch_only`, 400 carry phrases and 200 side phrases. A build can use local iOS speech when a recording is missing. The full result uses one voice. No runtime API key or internet connection is needed for playback.

## Developer checks

Run `cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- voice-pack` to print the filename stems and scripts. To check an existing private voice directory with FFmpeg installed, run `cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- voice-pack "$DIMPLE_VOICE_DIR"`. Pass `DIMPLE_VOICE_DIR="/absolute/path/to/clips"` to the regular SwingScope Xcode build. The staging phase copies MP3s only and removes stale audio on builds without the option. Keep private audio and synthesis credentials outside source control.

Run the SwingScope unit suites `HandsFreeTests`, `ClubScannerTests`, `ClubCommandsTests`, `StrikeCaptureTests` and `StrikeGameTests`. Run `RecorderTests/testHandsFreeOptionsFollowCameraChanges` on an iPhone simulator. For game event routing, run `node --test course/session.test.js`.

At the range, test each camera with and without voice. Compare club changes, missed shots, false triggers, late announcements and dropped frames. Include shiny and worn stamps, 6/9, two different club families with the same number, noisy speech and a deliberately unsupported club. Verify a real swing keeps its original club, a replay stays quiet and a skipped flight speaks only once. Simulator checks cannot establish recognition accuracy or capture performance on a phone.
