# Paired camera development replay

Run the real Mac replay executables on three projections of each of 500 [spin pilot](SPIN-PILOT.md) development swings and 50 stationary-ball whiffs. The corresponding IDs and sensor conditions stay paired. Use the same signed build for all three sets of private resources. Keep all exports, renders, recordings and private results outside Git. Close Trail has its own calibration and is excluded.

## Reproduce on macOS

Use the Python 3.13 vision environment, FFmpeg with x264, Node, Xcode, an OpenGL 3.3 context and about 12 GB of scratch space. Set APP to a signed Dimple .app with complete Portrait, Fixtures and Experimental folders and OUT to a new absolute directory. Run from the checkout. Use the host build queue for heavy commands on a shared machine.

```sh
mkdir -p "$OUT/native" "$OUT/render/events"
cp -R "$APP/Portrait" "$APP/Experimental" "$APP/Fixtures" "$OUT/native/"
(cd "$OUT/native" && find Portrait Experimental Fixtures -type f -exec shasum -a 256 {} + > ../packs.sha256)
bash vision/paired_build.sh "$OUT/native"
node --input-type=module - "$OUT/render/events" <<'JS'
import {spinEvent} from './course/engine/spin-pilot.js'
import {writeFileSync} from 'node:fs'
for (let i=0; i<500; ++i)
  writeFileSync(process.argv[2]+'/'+i+'.json', JSON.stringify(spinEvent('dev',i)), {flag:'wx'})
JS
python -m vision.paired_render "$OUT/render" --workers 2
python -m vision.paired_native "$OUT/render/data" "$OUT/native" "$OUT/results"
python -m vision.paired_score "$OUT/render" "$OUT/results" "$OUT/report"
python -m vision.paired_render "$OUT/render" --short
python -m vision.paired_native "$OUT/render/short" "$OUT/native" "$OUT/short" --views Lead
python -m unittest tests.test_paired_score
```

Use fresh output folders. For a three-attempt smoke test add `--stop 3` to the runner and give it a separate results directory. Record the code revision, engine digest, asset hashes and settings with each run. The scorer requires every prediction. A process failure cannot count as a no-read. Only the renderer and scorer need labels. The runner reads camera metadata and JPEG packets, excluding the roster, truth and trajectory.

## Interpretation

Behind uses the 16-frame calibrated portrait crop and native setup, detector and solver. Trail encodes 40 sensor frames at 240 fps and holds the last frame to match the automatic movie window. ImpactViews uses the standard trajectory and fallback estimators plus a separate pre-impact club audit. The selected-club driver retry and optional Study paths are outside this baseline. Lead uses 46 frames and the native burst processor with the private fit and neural pack, optical markings off. Recording triggers for Behind and Trail, live exposure, true readout timing, sensor noise, portrait full-swing review and game state are outside this experiment.

The output includes one row per view per attempt in attempts.csv. A launch passes within 3 mph and 1.5 degrees on both angles. No-reads stay in the denominator and whiffs are counted separately. The JSON reports signed bias, mean and 95th percentile absolute error on returned values. Angles are degrees, speeds mph, spin rpm, contact millimetres. Edge displacement has a separate origin from toe offset. A center-only sensitivity run must hold the same track fixed. The short Lead control uses 1/6000 s without simulating the extra sensor gain a real camera may need. These development diagnostics do not replace the four locked launch panels or independent phone sessions.
