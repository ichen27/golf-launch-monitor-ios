#if UNITY_STANDALONE_OSX && !UNITY_EDITOR
using System;
using System.Collections;
using System.IO;
using UnityEngine;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        // Optional deterministic frame sequence for checking motion and camera cuts.
        bool filming;
        IEnumerator RecordFrames(string folder)
        {
            string directory = Path.Combine(folder, "Film-" + DateTime.UtcNow.Ticks);
            Directory.CreateDirectory(directory);
            Debug.Log("Tour film at " + directory);
            Time.captureFramerate = 24;
            filming = true;
            int frame = 0;
            var pixels = new Texture2D(Screen.width, Screen.height, TextureFormat.RGB24, false);
            while (filming)
            {
                yield return new WaitForEndOfFrame();
                pixels.ReadPixels(new Rect(0, 0, pixels.width, pixels.height), 0, 0);
                File.WriteAllBytes(Path.Combine(directory, $"{frame++:D4}.jpg"), pixels.EncodeToJPG(92));
            }
            Destroy(pixels);
            Time.captureFramerate = 0;
        }

        internal IEnumerator CheckEmbeddedShot()
        {
            muted = true;
            Hit();
            while (live)
                yield return null;
            if (shots.Count != 1 || !last.hit)
                throw new InvalidOperationException("Embedded 160-yard shot missed");
            foreach (var green in greens)
                overview.Check(PinAt(green));
            Debug.Log("Tour 160-yard target passed");
        }

        IEnumerator Start()
        {
            if (!testing)
                yield break;
            Application.runInBackground = true;
            muted = true;
            var folder = Path.Combine(Application.temporaryCachePath, "TourChecks");
            Directory.CreateDirectory(folder);
            Debug.Log("Tour frames at " + folder);
            IEnumerator Capture(string name)
            {
                yield return new WaitForEndOfFrame();
                var frameTexture = new Texture2D(Screen.width, Screen.height, TextureFormat.RGB24, false);
                frameTexture.ReadPixels(new Rect(0, 0, Screen.width, Screen.height), 0, 0);
                File.WriteAllBytes(Path.Combine(folder, name + ".png"), frameTexture.EncodeToPNG());
                Destroy(frameTexture);
            }
            if (Array.IndexOf(Environment.GetCommandLineArgs(), "-tourLibrary") >= 0)
            {
                hideHud = true;
                live = true;
                eye.cullingMask = 1 << 30;
                eye.backgroundColor = new Color(.76f, .82f, .84f);
                eye.nearClipPlane = .005f;
                foreach (var prefab in library.Items)
                {
                    var item = Instantiate(prefab);
                    foreach (var child in item.GetComponentsInChildren<Transform>())
                        child.gameObject.layer = 30;
                    var renderers = item.GetComponentsInChildren<MeshRenderer>();
                    var bounds = renderers[0].bounds;
                    foreach (var renderer in renderers)
                        bounds.Encapsulate(renderer.bounds);
                    bool surface = prefab == library.greenTile || prefab == library.fairwayTile ||
                                   prefab == library.roughTile || prefab == library.sandTile;
                    bool sand = prefab == library.pot || prefab == library.crescent;
                    for (int i = 0; i < 2; i++)
                    {
                        eye.orthographic = false;
                        eye.fieldOfView = 44;
                        var angle = Quaternion.Euler(i == 0 ? 8 : 24, i == 0 ? 12 : 123, 0);
                        float span = Mathf.Max(bounds.size.y, bounds.size.x * .64f, bounds.size.z * .65f);
                        if (sand)
                            angle = Quaternion.Euler(i == 0 ? 36 : 76, i == 0 ? 23 : -12, 0);
                        if (prefab == library.ocean || prefab == library.sky)
                        {
                            bool sky = prefab == library.sky;
                            eye.transform.SetPositionAndRotation(
                                new Vector3(0, sky ? 0 : 3, 0),
                                Quaternion.Euler(sky ? -21 : (i == 0 ? 28 : 57), i * 105, 0));
                        }
                        else if (surface)
                        {
                            eye.orthographic = true;
                            eye.orthographicSize = i == 0 ? .277f : .123f;
                            eye.transform.SetPositionAndRotation(Vector3.up, Quaternion.Euler(90, 0, 0));
                        }
                        else
                        {
                            eye.fieldOfView = 29;
                            eye.transform.SetPositionAndRotation(
                                bounds.center - angle * Vector3.forward * span * 2.52f, angle);
                        }
                        yield return null;
                        yield return Capture("kit-" + prefab.name + "-" + i);
                    }
                    item.SetActive(false);
                    Destroy(item);
                }
                Debug.Log("Library checks passed");
                Application.Quit();
                yield break;
            }
            bool film = Array.IndexOf(Environment.GetCommandLineArgs(), "-tourFilm") >= 0;
            if (film)
                StartCoroutine(RecordFrames(folder));
            yield return new WaitForSeconds(1.5f);
            yield return Capture("tee");
            Vector3 address = eye.transform.position;
            bool visible = true;
            foreach (var g in greens)
            {
                overview.Check(PinAt(g));
                var q = Project(PinAt(g));
                if (q.x < 0 || q.x > W || q.y < 0 || q.y > H)
                    visible = false;
            }
            surveying = true;
            yield return new WaitForSeconds(.95f);
            yield return Capture("scout");
            bool ok = visible && bag.Length == 13 && eye.transform.position.y > address.y + 20;
            surveying = false;
            yield return new WaitForSeconds(.95f);
            for (int i = 0; i < greens.Length; i++)
            {
                Choose(i);
                var shot = Strike();
                Debug.Log(
                    $"Target {Pin.yards} yd: {bag[club].name}, {power}% carry {shot.carry:F2}, miss {shot.miss:F2}");
                ok &= shot.hit && Mathf.Abs(shot.flight.path[shot.flight.impact].y -
                                            Elevation(shot.flight.first) - GolfScale.BallRadius) < .002f;
            }
            Choose(2);
            float carry = Strike().carry;
            ChangePower(-15);
            ok &= Strike().carry < carry;
            ChangePower(15);
            shape = 1;
            float left = Strike().side;
            shape = 2;
            float right = Strike().side;
            ok &= left < Pin.pos.x && right > Pin.pos.x;
            shape = 0;
            wind = 1;
            ok &= Strike().side > Pin.pos.x;
            wind = 0;
            ok &= Mathf.Abs(carry - 160f) < 3f && Ground(0, 75) < -10;
            Hit();
            yield return new WaitForSeconds(1.27f);
            yield return Capture("flight");
            ok &= eye.transform.position.z > 1;
            while (live && !approach)
                yield return null;
            yield return new WaitForSeconds(.74f);
            yield return Capture("follow");
            while (live && shots.Count == 0)
                yield return null;
            yield return Capture("landing");
            while (live)
                yield return null;
            yield return Capture("result");
            menu = Menu.Club;
            yield return Capture("clubs");
            menu = Menu.None;
            filming = false;
            // A warm, uncaptured shot measures wall time without frame readback or a fixed film clock.
            if (!film && Array.IndexOf(Environment.GetCommandLineArgs(), "-tourBenchmark") >= 0)
            {
                yield return new WaitForSeconds(.6f);
                var samples = new System.Collections.Generic.List<double>();
                Hit(true);
                double start = Time.realtimeSinceStartupAsDouble, previous = start;
                while (live)
                {
                    yield return null;
                    double now = Time.realtimeSinceStartupAsDouble;
                    samples.Add((now - previous) * 1000);
                    previous = now;
                }
                samples.Sort();
                Debug.Log(
                    $"Tour replay {Screen.width}x{Screen.height}: {samples.Count} frames, {samples.Count/(previous-start):F1} fps, p95 {samples[(samples.Count-1)*95/100]:F2} ms");
            }
            hideHud = true;
            yield return null;
            yield return Capture("address");
            inspecting = true;
            yield return null;
            yield return Capture("green");
            inspecting = false;
            hideHud = false;
            ok &= style.grove && style.grove.isSupported && style.surface.isSupported &&
                  style.finish.isSupported && RenderSettings.sun;
            var bunker = traps[2];
            ok &= SurfaceAt(new Vector2(bunker.x, -bunker.y) * Yard) == "bunker" &&
                  Ground(bunker.x, bunker.y) < Ground(bunker.x + bunker.z, bunker.y);
            follow = false;
            Hit(true);
            while (live)
                yield return null;
            ok &= shots.Count == 1 && last.hit && average == last.carry;
            ResetRun();
            ok &= shots.Count == 0 && average == 0 && last == null;
            Debug.Log($"Straight {carry:F1} yd, draw {left:F1} yd, fade {right:F1} yd lateral");
            Debug.Log(ok ? "Tour checks passed" : "Tour checks failed");
            Application.Quit(ok ? 0 : 1);
        }
    }
}
#endif
