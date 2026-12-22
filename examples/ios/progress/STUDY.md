# Dimple Progress design study

The [combined design](progress-combined.png) puts the information from all three studies on one scrolling page. Flight paths and shot consistency share a club selector. Scroll down for the challenge, club averages, weekly goal, streak and practice calendar. The header shows the golfer’s self-reported handicap. Activity covers all clubs.

For an interactive preview, keep [prototype.html](prototype.html) next to [progress.png](progress.png). From the repository root, run the following command with Python 3.

```sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory examples/ios/progress
```

Open [the study](http://127.0.0.1:8080/prototype.html) in a browser. Scroll inside the phone or use **Shots** and **Clubs & practice** to jump within the page. These shortcuts belong to the preview. Select a club, change the date range or tap either chart for details. **Original** shows the simulator capture.

## Earlier studies and sample states

[View the three earlier layouts](progress-study.png) or open [the interactive comparison](http://127.0.0.1:8080/prototype.html?variant=all) in a wide browser window.

| View | Question | Preview |
| --- | --- | --- |
| A · Consistency | How often did my last ten shots carry within five yards of my average? | `?variant=A` |
| B · Flight paths | How do my recent flights and club distances compare? | `?variant=B` |
| C · Practice | How close am I to my weekly goal? | `?variant=C` |
| First session | What can I see with three shots or none? | `?variant=first` |
| Original | What does the [existing simulator capture](../README.md#play-progress-and-me) show? | `?variant=original` |

## Sample and limits

The [simulator fixture](../../../iOS/App/PracticeFixture.swift) supplies the sample distances, dates relative to a Monday and synthetic trajectories. The display is frozen on Saturday, December 19, 2026. The four weeks contain nine practice days. Longer periods include earlier empty weeks. Shots with equal timestamps use reverse fixture order in the oldest-first list. The first-session example isolates three shots.

With the 7-iron selected, verify an average of 158 yd over 20 shots. Within the same 153–163 yd band, the first ten have five hits and the last ten have nine. This small sample illustrates the display. It cannot establish improvement or five-yard measurement accuracy.

The sample challenge keeps its original club and target if you change the filter. Reloading clears it. The preview only covers Progress. It does not open the camera, navigate to other tabs, or access recorded sessions. The [app’s scoring rules](../../../iOS/App/PracticeProgress.swift) remain unchanged.
