#if UNITY_STANDALONE_OSX && !UNITY_EDITOR
using System;
using System.Collections;
using System.IO;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        // Opt-in checks run in the shipped Mac player with the actual shaders and assets.
        IEnumerator Start()
        {
            if (!Environment.GetCommandLineArgs().Contains("-rangeSmoke"))
                yield break;
            Application.runInBackground = true;
            var folder = Path.Combine(Application.temporaryCachePath, "RangeChecks");
            Directory.CreateDirectory(folder);
            Debug.Log($"Range checks at {folder}");
            yield return new WaitForSeconds(.5f);
            yield return Capture(folder, "pebble");
            bool courseOK = CheckCourse() && library && landMaterial.shader.isSupported &&
                            UsesTour(landMaterial) && seaMaterial.shader == style.finish && dome.activeSelf &&
                            ball.GetComponentInChildren<MeshFilter>().sharedMesh ==
                                library.ball.GetComponentInChildren<MeshFilter>().sharedMesh;
            yield return Inspect("seventh-green");
            daylight = false;
            ApplyLight();
            courseOK &= Shader.GetGlobalFloat("_LinksWarmth") == 0 && !dome.activeSelf;
            yield return Capture(folder, "sunset");
            daylight = true;
            ApplyLight();
            var originalPosition = round.pos;
            var originalHeading = heading;
            var originalNumber = round.number;
            yield return EnterTour();
            yield return new WaitForSeconds(1.4f);
            yield return Capture(folder, "tour");
            courseOK &= tour && !world.gameObject.activeSelf && HasDaylight(tour.style);
            yield return tour.CheckEmbeddedShot();
            yield return LeaveTour();
            courseOK &= round.pos == originalPosition && round.number == originalNumber &&
                        heading == originalHeading && world.gameObject.activeSelf && !tour &&
                        RenderSettings.sun == sun && HasDaylight(style);
            Debug.Log("Tour round trip " + courseOK);
            var wedge = Preset(10, 95);
            Debug.Log($"Seventh: {wedge.carry/PebbleCourse.Yard:F2} yd, {wedge.lie}");
            courseOK &= wedge.lie == "green" && (wedge.end - Hole.Pin).magnitude < 3;
            StartCoroutine(WatchShot(wedge));
            yield return new WaitForSeconds(1f);
            yield return Capture(folder, "coast-flight");
            while (flying)
                yield return null;
            yield return Capture(folder, "green");
            Accept();
            courseOK &= round.number == 7 && round.scores[6] > 0;
            yield return Capture(folder, "eighth");
            panel = Panel.Scores;
            yield return Capture(folder, "scorecard");
            StartHole(6);
            pending = Preset(0, 100);
            courseOK &= pending.Penalty;
            Accept();
            courseOK &= round.strokes == 2 && round.pos == Hole.Tee;
            StartHole(0);
            yield return Capture(folder, "first");
            round.scores = new int[18];
            int strokes = 0;
            while (round.scores.Any(score => score == 0) && strokes++ < 200)
            {
                if (round.strokes == 0)
                {
                    courseOK &= builtHole == round.number && holeMeshes.Count > 0 &&
                                terrain.HasVertexAttribute(UnityEngine.Rendering.VertexAttribute.TexCoord2) &&
                                UsesTour(landMaterial);
                    yield return Capture(folder, $"hole-{round.number+1:00}");
                    yardage.Check(flag.position);
                    yield return Inspect($"approach-{round.number+1:00}");
                }
                pending = Preset(club, power);
                Accept();
                if (panel == Panel.Scores)
                    break;
                if (round.strokes == 0)
                    yield return null;
            }
            courseOK &= round.scores.All(score => score > 0) && panel == Panel.Scores;
            Debug.Log($"Round simulation: {string.Join(",",round.scores)}. Shots {strokes}. Checks {courseOK}");
            Switch(Mode.Range);
            yield return Capture(folder, "tee");
            foreach (var spot in model.spots)
                yardage.Check(new Vector3(spot.x, 0, spot.z));
            yield return Inspect("range-green");
            courseOK &= UsesTour(lanes) && UsesTour(targets) && drillGround.vertexCount > 100000 &&
                        banks.vertexCount > 100000 && practiceSea.shader == style.finish;
            yield return EnterTour();
            yield return null;
            yield return LeaveTour();
            courseOK &= mode == Mode.Range && range.activeInHierarchy && !challenge.activeInHierarchy && !tour;
            aim = -1;
            StartCoroutine(Play());
            yield return new WaitForSeconds(1.3f);
            yield return Capture(folder, "flight");
            while (flying)
                yield return null;
            yield return Capture(folder, "landing");
            bool passed =
                attempts == 1 && Mathf.Abs(totalCarry - 159.06f) < .05f && Mathf.Abs(marks[0].x + 2.8f) < .1f;
            Debug.Log($"Range check: {result}");
            Switch(Mode.Pins);
            Select(model.pins.First(p => p.yd == 175));
            yield return Capture(folder, "pin");
            yield return Inspect("pin-green");
            yield return Play();
            passed &= hits == 1 && attempts == 1 && marks.Count == 1;
            Debug.Log($"Pin check: {result}");
            yield return Capture(folder, "pin-result");
            passed &= courseOK && Mathf.Abs(Best(175) - 3.865f) < .05f && !ScorePin(target.radius + 1);
            float before = Best(175);
            passed &= !ScorePin(before / 3 + .25f) && Best(175) == before;
            // Scoring probes above are not additional swings.
            ResetStats();
            foreach (var flag in model.pins)
            {
                Select(flag);
                yardage.Check(flag.Center);
                var projected = eye.WorldToViewportPoint(pinGround.At(flag.x, flag.z) + Vector3.up * 3);
                passed &= projected.z > 0 && projected.x > .1f && projected.x < .9f && projected.y > .15f &&
                          projected.y < .9f;
                yield return Capture(folder, $"target-{flag.yd:000}");
                passed &= model.shots.Any(s => Mathf.Abs(s.carry - flag.yd) <= flag.radius);
            }
            Switch(Mode.Range);
            passed &= attempts == 0 && marks.Count == 0 && Shot.club == "7 iron";
            Debug.Log(passed ? "Range checks passed" : "Range checks failed");
            Application.Quit(passed ? 0 : 1);
        }

        static bool HasDaylight(LinksStyle settings) =>
            Mathf.Approximately(Shader.GetGlobalFloat("_LinksWarmth"), settings.daylightWarmth);

        bool UsesTour(Material m) => HasDaylight(style) && m.shader == style.surface && m.shader.isSupported
                                     && m.GetTexture("_RoughNormal") == style.fescueNormal
                                     && m.GetTexture("_SandNormal") == style.sandNormal
                                     && m.GetTexture("_FairwayCut") == library.fairway
                                     && m.GetTexture("_RoughCut") == library.rough
                                     && m.GetTexture("_GreenCut") == library.green
                                     && m.GetTexture("_SandCut") == library.sand;

        IEnumerator Inspect(string name)
        {
            var seat = eye.transform.position;
            var rotation = eye.transform.rotation;
            ToggleGreen();
            yield return null;
            if (Mathf.Abs(eye.pixelRect.width - Screen.safeArea.width) > 1)
                throw new InvalidOperationException(
                    $"Green camera width {eye.pixelRect.width}, expected {Screen.safeArea.width}");
            yield return Capture(Path.Combine(Application.temporaryCachePath, "RangeChecks"), name);
            if (mode == Mode.Range)
            {
                for (int i = 1; i < model.spots.Length; i++)
                {
                    greenIndex = i;
                    FrameGreen();
                    yield return Capture(Path.Combine(Application.temporaryCachePath, "RangeChecks"),
                                         $"range-green-{i+1}");
                }
            }
            ToggleGreen();
            if (eye.transform.position != seat || eye.transform.rotation != rotation || inspecting)
                throw new InvalidOperationException("Green camera did not restore the shot");
            yield return null;
        }

        bool CheckCourse()
        {
            float maxError = 0;
            bool ok = coast.holes.Length == 18 && coast.clubs.Length == 13;
            string header = "ball_speed_mph,launch_angle_deg,launch_direction_deg,spin_rate_rpm,spin_axis_" +
                            "deg,reduced_accuracy";
            var samples =
                LaunchReadings.Parse(header + "\n78,31,0,9100,0,[]\n74,30,0,9100,0,flagged\n,30,0,9100,0,");
            ok &= samples.Count == 1 && samples[0][0] == "78";
            ok &= GolfFlight.Putts(.02f) == 0 && GolfFlight.Putts(1) == 1 && GolfFlight.Putts(10) == 2 &&
                  GolfFlight.Putts(22) == 3;
            // Physics Lab stock 7-iron launch on a level fairway. Test carry and
            // rest independently to catch a stale player or a different turf solver.
            var iron = GolfFlight.Launch(null, Vector2.zero, Vector2.down, 110.0514745f,
                                         20.6921565f, 4135.12866f, Vector2.zero);
            ok &= Mathf.Abs(iron.carry / PebbleCourse.Yard - 164.7631f) < .001f &&
                  Mathf.Abs(iron.total / PebbleCourse.Yard - 190.0724f) < .001f &&
                  Mathf.Abs(iron.path[iron.impact].z - iron.carry) < .001f &&
                  Mathf.Abs(iron.path[iron.path.Count - 1].z - iron.total) < .001f;
            foreach (var hole in coast.holes)
            {
                ok &= coast.Surface(hole.Tee) == "tee" && coast.Surface(hole.Pin) == "green";
                for (int i = 0; i < coast.clubs.Length; i++)
                {
                    var c = coast.clubs[i];
                    var shot = GolfFlight.Launch(coast, hole.Tee, hole.Direction, c.speed, c.loft, c.spin,
                                                 Vector2.zero);
                    float error = Mathf.Abs(shot.carry - hole.carries[i]);
                    maxError = Mathf.Max(error, maxError);
                    ok &= error < .1f && float.IsFinite(shot.total);
                }
            }
            Debug.Log($"234 tee shots, maximum carry error {maxError:F4} m. Checks {ok}");
            return ok;
        }

        IEnumerator Capture(string folder, string name)
        {
            yield return new WaitForEndOfFrame();
            var frame = new Texture2D(Screen.width, Screen.height, TextureFormat.RGB24, false);
            frame.ReadPixels(new Rect(0, 0, Screen.width, Screen.height), 0, 0);
            File.WriteAllBytes(Path.Combine(folder, name + ".png"), frame.EncodeToPNG());
            Destroy(frame);
        }
    }
}
#endif
