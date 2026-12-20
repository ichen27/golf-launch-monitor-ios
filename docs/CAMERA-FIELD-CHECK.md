# Dimple camera field check

Use the [measurement standard](MEASUREMENT-STANDARD.md) for the attempt log and [export saved regulation comparisons](MEASUREMENT-SAVED.md) separately from gameplay.

Keep the existing app and its recordings until the recording archive has been copied and verified. Never uninstall to resolve an upgrade problem. Keep exports and completed logs outside Git.

## Freeze the comparison

1. Record the source commit, app build and executable UUID, Unity player UUID and data digest, device and OS, camera and mount, lens height and aim, selected club, ball and markings. Save checksums for the loaded camera packs. Log selected Study options, optical-only mode, actual detector, fallback, model version and confidence availability. Leave scoring on the original estimator.
2. Use new recording days and swing families. Separate indoor from outdoor and clean strikes from misses. Include fast woods, short irons and a whiff in each supported setup. Keep Close separate and use only Driver and 7 iron there. Use an independent target line, measured spin and axis, and independent strike marks if testing contact. A projected edge cannot validate physical impact location.
3. Synchronize all devices before the first swing. With one phone, test each position in its own session and label the comparison unpaired. Never assign the same attempt ID to different physical swings. Log all attempts before looking at the predictions. Preserve missing reference fields. Use the [scorer format](SHARED-VALIDATION.md) and the [empty roster](../examples/camera-field/attempts.csv).
4. Alongside the roster, record live trigger status, saved capture ID, dropped frames, shutter duration, ISO, readout, processing delay, thermal state, measured launch, failure stage, audio result and score change. Record true no-triggers separately from acquired clips that fail a fit. Do not infer a trigger from a successful offline replay.

## Verify before playing

- Deny camera access, grant it, then leave setup while a request is pending. Reopen each position. Verify permission errors leave playback accessible. Test low storage with an injected capacity and interrupted writes. The 256 MiB start check cannot reserve disk space.
- Start with a real shot, then open examples and presets. Verify separate histories, unchanged live results, a single Start tap and a live Resume shortcut. Reopen with a pending turn. Confirm the accepted shot and any penalty appear once even after retry. Repeat with mulligans off and on.
- Change aim during a watch. A committed swing must keep its original target. Check centered and offline shots at both aim limits. Compare the range result and speech against first contact relative to aim. Map markers stay in course coordinates.
- Try every supported foam club through the picker, scanner and voice. Check unsupported clubs leave the active equipment unchanged. Standard Trail needs a reliable club track to score foam. Lead and Close foam sessions are review-only. On a launch without usable spin verify speed and start direction, unavailable carry and no new score.
- Compare ordinary and short exposures under measured illumination. Record gain, noise, failed locks and motion blur. Keep the fixed 1/6000 s replay as a diagnostic control. Test real lighting changes before considering any camera default.

## Decide on scoring separately

Freeze release thresholds before collecting the evaluation panel. Report all-attempt passes and paired common returns by mount, club and lighting, with false scores, latency, coverage, bias and tail errors. Start with the development checks of 3 mph and 1.5° for both launch angles, and 300 rpm and 5° together for spin. Treat these as diagnostic thresholds pending a release decision. Any false score, material regression by mount or unexplained latency increase blocks promotion until investigated. Keep all review models out of game state until that review is complete.
