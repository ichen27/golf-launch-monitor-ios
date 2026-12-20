# Dimple indoor camera check

The next field question is whether the app can select the intended ball and confirm a strike when the club, another ball or a person enters the picture. A stored shot list misses events that never triggered. Start the log first.

## Two visits, three views

The [attempt log](Attempts.csv) plans 15 events per position per visit, 90 slots total. The [visit sheet](Visits.csv) records setup and observed idle time. These are blank templates. A suggested pilot of this size can expose major failures. It cannot certify generalization.

Start with Lead, where a matched real recording is missing. Use separate dates. For an independent evaluation, reserve an unused venue and participant set and keep recordings and labels out of model tuning. Use anonymous stable IDs in a private copy. A second recording of the same swing stays in its original family. Use the actual event time and saved file ID to match each attempt. Never fill the outcome from the model.

### Lead

In Play, select Shot Lab and Lead side. For the right-handed setup, the starting dimensions in the [Lead guide](../../../docs/STRIKE.md) are a lens about 1.6 m above the mat, 1 m across and 40 cm downrange. Aim down about 58°. Turn the top edge left with the long edge parallel to the target line. Check that play points right. Place the ball around one third across the preview. Check the lock and enter the measured lens height and tee gap. Keep the mount outside the swing and shot path. Record actual geometry and save the original bursts.

### Behind

Stand the phone upright behind the golfer. Include feet, the resting ball, the whole club at the top and initial flight. Set the hitting area and check that the target remains in frame. Keep the original portrait movie.

### Standard Trail

For the [right-handed starting position](../../../iOS/App/Review.swift), place the lens 1.77 m behind the ball and 57 cm right as you look downrange. Turn the top edge left. Frame the hitting area and early flight. Enter lens height and mark aim. Save the landscape movie. The higher Close Trail burst mode needs its own log and calibration. Do not combine the modes.

## At each mount

1. Keep the phone stable and clear of the swing, ball flight and neighboring bays. Use the rear camera and record the actual frame rate, lens and lighting. Recheck alignment after any move. Start an independent event log and record at least two minutes of monitored idle time. Log any spontaneous triggers.
2. Capture the planned ten normal shots and five controls. Vary the overlap of the club and ball at setup. For clutter, leave spare balls visible well outside play. Separate handling and walking controls from hitting. Record what actually happened, including skips, missed triggers, mistakes and no-reads. Add rows for unplanned events.
3. For a missed trigger, use **Keep last 6s** promptly while available. Preserve original videos, impact bursts and metadata from Sessions, including no-reads. A manually recovered clip remains a missed automatic trigger. Return to live and wait for Ready. Keep independent reference readings and timestamps if available.
4. Close the log before replay. Identify unknown visibility, occlusion, duplicates, omitted recordings, dropped frames and any manual intervention. Preserve the original full-resolution files. Keep phone data and the populated logs private. Report correct target and timed flight together per strike, false alarms per control, idle alarms per observed hour and failed captures. Follow the [measurement standard](../../../docs/MEASUREMENT-STANDARD.md).
