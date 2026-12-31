# Does a closer landscape mount help?

Keep the original position as a control. Test the small move before going closer. For a right-handed player, stand behind the ball and look downrange. The control lens is 1.77 m back from the ball and 57 cm right of the target line. The trial moves it 12 cm toward the ball and 3 cm farther right, keeping it 89 cm above the mat. Stay inside the bay, clear of the swing and ball path. Recheck aim after moving.

## Matched simulation

Each row uses the same 12 driver and 12 seven-iron strikes plus two whiffs. Both whiffs stayed unscored at every mount. The replay returned a launch on all 24 strikes per view. A pass requires speed within 3 mph and both launch angles within 1.5°. A path means the tracker assembled a pre-impact clubhead track and the delivery model’s input checks accepted it. The last column counts strikes with both a launch pass and a path.

| Mount | Back / right (m) | Ball (px) | 10 mm (px) | Travel, bright / dim (px) | Passes | Paths | Both |
|---|---|---:|---:|---:|---:|---:|---:|
| Control, 18° | 1.77 / 0.57 | 28.7 | 6.5 | 9 / 38 | 23 | 11 | 11 |
| Small move, 20° | 1.65 / 0.60 | 30.2 | 6.8 | 10 / 43 | 24 | 9 | 9 |
| Closer only, 18° | 1.53 / 0.50 | 32.4 | 7.4 | 11 / 47 | 24 | 7 | 7 |
| Closer and farther right, 25.8° | 1.45 / 0.70 | 32.5 | 7.1 | 13 / 53 | 24 | 4 | 4 |
| Closer and nearer the line, 12° | 1.58 / 0.33 | 32.3 | 7.6 | 10 / 42 | 23 | 9 | 9 |
| Original guide, 45° | 1.77 / 1.77 | 22.2 | 3.8 | 11 / 44 | 23 | 8 | 8 |

Pixel values are medians at 1920 × 1080. Ball is the projected 42.67 mm diameter. The 10 mm column projects a heel-to-toe segment on the face plane. The clubhead travels farther across the image during one shutter interval as the phone moves closer. Travel is a geometric proxy for blur over an exposure ending at contact. The three closest views share a 1.61 m ground radius. Only the old 2.5 m guide uses 90 cm height.

No mount saw the front of the modeled face plane at contact. No optical spin readings occurred. A larger image can help follow the head, but contact and spin still require inference. The small move lost two qualifying tracks and gained none against control. The paired 95% bootstrap interval spans −21 to 0 percentage points. On 18 common spin estimates, rate error went from 1,436 to 1,446 rpm and axis error from 11.79° to 11.67°. Keep the control until paired phone tests with measured aim, independently marked strikes, TrackMan and all misses establish a benefit.

**Why count paths?** The delivery model failed to load for 16 iron clips. The frozen [analysis code](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/a8a2b556949063a7e7ad9569f5db43b3bc62102d/iOS/App/Experimental/ClubLab.swift#L133-L147) checks model availability only after the path passes its input checks. Those clips retain their path and launch data. A fresh replay process returned a club estimate on all 16 rerendered cases. The table and saved data retain the first pass. A tracked path can still be inaccurate.

## Reproduce

Run `cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib portrait::views::tests::horizontal` to score the [synthetic readings](../examples/impact-views/horizontal.json). The paired error arrays compare spin rate and wrapped axis on shared reads.

To regenerate, build the [frozen analysis tool](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/a8a2b556949063a7e7ad9569f5db43b3bc62102d/iOS/Tools/build-impact-views.sh) from revision `a8a2b55` with the private weights in [Impact views](IMPACT-VIEWS.md#how-to-reproduce). On macOS with OpenGL and FFmpeg, call [render::replay](../rust/lead/src/portrait/views/render.rs) with the frozen binary, then [horizontal::score](../rust/lead/src/portrait/views/horizontal.rs) on its six-view rows. Only the first complete 26-swing block is reported. A second block was stopped because of host load. The simulator uses trials 104–129, shared 240 fps timing, exposure, optics and lighting, and the existing aim rule at each angle. The analyzer receives a clip, club and ideal calibration. This screens camera placement with one fixed version of the tracker. The current live trigger, calibration errors, updated app tracker, other clubs, foam and real bay clearance remain untested.
