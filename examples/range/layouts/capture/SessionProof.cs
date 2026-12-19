#if UNITY_EDITOR
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    [Serializable]
    internal sealed class GamePoses
    {
        [Serializable] public sealed class Pose { public string key, frame; }
        public Pose[] poses;

        // Inputs are the unaltered gameplay bridge payloads, including cameraTravel.
        public static GamePoses Read() => JsonUtility.FromJson<GamePoses>(
            File.ReadAllText(Environment.GetEnvironmentVariable("COVE_SESSION_INPUT")));

        public static void Check(LayoutProof proof, string key, MonoBehaviour owner, Camera camera,
                                 Transform ball, TurfSurface surface)
        {
            var b = ball.position;
            var gap = Vector3.Distance(camera.transform.position, b) / surface.yard;
            float metres = PebbleCourse.Yard / surface.yard;
            var root = surface.Sample(b.x, b.z);
            float clearance = (b.y - Mathf.Max(root.x, surface.water)) * metres - GolfScale.BallRadius;
            proof.Capture(key, owner, camera, ball);
            var obj = GameObject.Find("Grass around the ball");
            bool active = obj && obj.GetComponent<MeshRenderer>().enabled;
            int triangles = active ? obj.GetComponent<MeshFilter>().sharedMesh.vertexCount / 3 : 0;
            if (!(Mathf.Abs(clearance) < .001f))
                throw new InvalidOperationException("Ball missed the rendered surface at " + key);
            if (key.StartsWith("tour-") && key.EndsWith("-rest"))
            {
                var centre = camera.WorldToViewportPoint(b);
                if (Mathf.Abs(centre.x - .5f) > .2f || Mathf.Abs(centre.y - .5f) > .2f)
                    throw new InvalidOperationException("Long roll left the follow camera at " + key);
            }
            if (key.EndsWith("-next"))
                for (int i = 1; i < 64; ++i)
                {
                    var p = Vector3.Lerp(b, camera.transform.position, i / 64f);
                    if (p.y <= surface.Sample(p.x, p.z).x)
                        throw new InvalidOperationException("Hidden behind the terrain at " + key);
                }
            var cut = surface.Cuts(b.x, b.z);
            Debug.Log($"SESSION {key} gap={gap:F3} clearanceMM={1000 * clearance:F3} triangles={triangles} cut={cut:F3}");
        }
    }

    public sealed partial class CoveRange
    {
        partial void SelectSessionProof(ref IEnumerator sequence)
        {
            if (!string.IsNullOrEmpty(Environment.GetEnvironmentVariable("COVE_SESSION_INPUT")))
                sequence = InspectSessions();
        }

        IEnumerator InspectSessions()
        {
            testPlayer = true;
            enabled = false;
            var proof = new LayoutProof(gameplay: true);
            proof.Prepare(eye);
            Switch(Mode.Range);
            for (int i = 0; i < 3; ++i)
            {
                eye.Render();
                yield return null;
            }
            var inputs = GamePoses.Read();
            foreach (var item in inputs.poses)
            {
                if (string.IsNullOrEmpty(item.key) || item.key.Any(c => !char.IsLetterOrDigit(c) && c != '-'))
                    throw new InvalidOperationException("Invalid frame key");
                DisplayShot(item.frame);
                var field = mode == Mode.Pebble ? fairways : practice ? practiceGround : pinGround;
                if (mode == Mode.Pebble && item.key.EndsWith("-address"))
                {
                    foreach (Transform marker in teeMarkers)
                    {
                        var m = marker.position;
                        float error = m.y - GolfScale.MarkerDiameter * .5f - field.Surface.Sample(m.x, m.z).x;
                        Debug.Log($"MARKER {item.key} errorMM={error*1000:F4}");
                        if (Mathf.Abs(error) > .0005f)
                            throw new InvalidOperationException("Tee marker out of contact " + item.key);
                    }
                }
                GamePoses.Check(proof, item.key, this, eye, ball, field.Surface);
                yield return null;
            }
            eye.targetTexture = null;
            display.mode = 3;
            var enter = EnterTour();
            while (enter.MoveNext())
                yield return enter.Current;
            foreach (var step in tour.InspectTourSessions(proof))
                yield return step;
            proof.Finish(style, inputs.poses.Length + 19);
        }
    }

    public sealed partial class TourRange
    {
        internal IEnumerable InspectTourSessions(LayoutProof proof)
        {
            enabled = false;
            proof.Prepare(eye);
            scout = 0;
            follow = true;
            for (int i = 0; i < 7; i++)
            {
                Choose(i < 5 ? i : i == 5 ? 2 : 4);
                if (i >= 5)
                {
                    offset = -3;
                    power = i == 5 ? 88 : 103;
                }
                heading = Aim;
                ShowAddress();
                string name = $"tour-{Pin.yards:D3}" + (i < 5 ? "" : "-bunker");
                void Capture(string stage) =>
                    GamePoses.Check(proof, name + "-" + stage, this, eye, ball, turfSurface);
                if (i < 5)
                    Capture("address");
                var shot = Simulate(power, 0, 0).flight;
                chase = 1;
                foreach (int sample in new[] { shot.impact, shot.path.Count - 1 })
                {
                    bool impact = sample == shot.impact;
                    current = shot.path[sample] / Yard;
                    DrawShot(shot, sample, 1, impact ? 0 : 1);
                    Capture(impact ? "impact" : "rest");
                }
                yield return null;
            }
            eye.targetTexture = null;
        }
    }
}
#endif
