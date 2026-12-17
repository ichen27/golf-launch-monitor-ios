#if UNITY_WEBGL && !UNITY_EDITOR
using System;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.Scripting;

namespace SwingScope
{
    // The browser owns both clocks, including the swing before impact. A frame
    // always replaces the previous one, so backwards seeks leave no future trail.
    public sealed partial class CoveRange
    {
        [Serializable]
        sealed class ReplayFrame
        {
            public float[] current, pinned, eye, aim, target, pose;
            public float fov;
            public bool trail, portrait, chip;
        }

        LineRenderer pinnedTrace, pinnedRing, landingDiamond;
        Transform pinnedBall;
        GameObject portrait;

        void PrepareArcReplay()
        {
            gameObject.name = "ArcReplay";
            WebGLInput.captureAllKeyboardInput = false;
            Application.targetFrameRate = -1;
            Shader.SetGlobalFloat("_ArcRange", 1f);
            eye.clearFlags = CameraClearFlags.SolidColor;
            eye.farClipPlane = 2100;
            eye.nearClipPlane = .025f;
            Tee();
            portrait = transform.Find("Held finish").gameObject;
            ArcGolfer.Bind(transform.Find("Woods 2019"));

            Material Marker(string hex)
            {
                var material = new Material(accent) { color = Tint(hex) };
                colors.Add("Replay " + hex, material);
                return material;
            }
            LineRenderer Line(string label, Material paint, int sides = 0)
            {
                var line = new GameObject(label).AddComponent<LineRenderer>();
                line.transform.SetParent(world, false);
                line.sharedMaterial = paint;
                line.shadowCastingMode = ShadowCastingMode.Off;
                line.receiveShadows = false;
                line.positionCount = sides;
                line.loop = sides > 0;
                line.enabled = false;
                return line;
            }

            trace.sharedMaterial = Marker("#c4ff65");
            trace.shadowCastingMode = ShadowCastingMode.Off;
            var blue = Marker("#58bcff");
            pinnedTrace = Line("Pinned path", blue);
            pinnedRing = Line("Pinned locator", blue, 24);
            landingDiamond = Line("Reference landing", Marker("#ffbb4b"), 4);
            pinnedBall = Instantiate(library.ball, world, false).transform;
            GolfScale.PlaceBall(pinnedBall, Vector3.zero, PebbleCourse.Yard);
            pinnedBall.GetComponentInChildren<MeshRenderer>().sharedMaterial = blue;
            pinnedBall.gameObject.SetActive(false);
        }

        // Triplets are forward, right and up in metres. The samples already
        // describe ball centres. Never lift a replay to a decorative surface.
        static Vector3 ReplayPoint(float[] xyz, int i = 0) =>
            new Vector3(xyz[i + 1], xyz[i + 2], xyz[i]) / PebbleCourse.Yard;

        static bool ValidPoints(float[] xyz, int minimum, int maximum)
        {
            if (xyz == null || xyz.Length < minimum || xyz.Length > maximum || xyz.Length % 3 != 0)
                return false;
            foreach (float n in xyz)
                if (!(Mathf.Abs(n) <= 10000))
                    return false;
            return true;
        }

        float SpanAt(Vector3 p)
        {
            var view = eye.transform;
            float depth = Vector3.Dot(p - view.position, view.forward);
            return 2 * Mathf.Max(.05f, depth) * Mathf.Tan(eye.fieldOfView * Mathf.Deg2Rad * .5f);
        }

        void ShowPath(float[] path, Transform shell, LineRenderer line, bool trail)
        {
            shell.position = ReplayPoint(path, path.Length - 3);
            line.enabled = trail && path.Length > 3;
            if (!line.enabled)
                return;
            line.widthMultiplier = SpanAt(shell.position) * .0035f;
            line.positionCount = path.Length / 3;
            for (int i = 0; i < path.Length; i += 3)
                line.SetPosition(i / 3, ReplayPoint(path, i));
        }

        // A screen-facing ring marks the pin. The bottom tip of the diamond
        // marks the virtual reference. Neither changes the physical mesh size.
        void ShowMarker(LineRenderer line, Vector3 p, bool diamond)
        {
            float span = SpanAt(p);
            float radius = span * (diamond ? .018f : .012f);
            var view = eye.transform;
            if (diamond)
                p += view.up * radius;
            line.widthMultiplier = span * .004f;
            for (int i = 0; i < line.positionCount; i++)
            {
                float angle = 2 * Mathf.PI * i / line.positionCount;
                var offset = view.right * Mathf.Cos(angle) + view.up * Mathf.Sin(angle);
                line.SetPosition(i, p + offset * radius);
            }
        }

        [Serializable]
        sealed class CourseView
        {
            public int hole;
            public float east, south, height, yaw, pitch, fov;
        }

        // This is a separate camera feed. Never enter round play, load player
        // preferences, simulate a shot or convert metres to range yards here.
        [Preserve]
        public void ShowCourse(string json)
        {
            if (string.IsNullOrEmpty(json) || json.Length > 1024)
                return;
            CourseView view;
            try
            {
                view = JsonUtility.FromJson<CourseView>(json);
            }
            catch (ArgumentException)
            {
                return;
            }
            if (view == null || !(view.hole >= 1 && view.hole <= 18 &&
                                  view.height >= 1.7f && view.height <= 5000 &&
                                  view.fov >= 25 && view.fov <= 80 &&
                                  view.pitch >= -90 && view.pitch <= 90 &&
                                  Mathf.Abs(view.yaw) <= 360000 &&
                                  view.east >= 0 && view.south >= 0))
                return;

            if (coast == null)
            {
                LoadCoast();
                coastline.SetActive(false);
                round = new Round();
                fairways.BindContours(landMaterial);
            }
            if (!(view.east <= coast.width && view.south <= coast.height))
                return;
            if (!coastline.activeSelf)
            {
                range.SetActive(false);
                mat.SetActive(false);
                portrait.SetActive(false);
                ball.gameObject.SetActive(false);
                pinnedBall.gameObject.SetActive(false);
                trace.enabled = pinnedTrace.enabled = pinnedRing.enabled = landingDiamond.enabled = false;
                ArcGolfer.Apply(null);
                Shader.SetGlobalFloat("_ArcRange", 0);
                coastline.SetActive(true);
                eye.farClipPlane = 8500;
            }
            round.number = view.hole - 1;
            BuildHole(); // Cached while the camera travels across this hole.
            var position = fairways.CameraGround(view.east, view.south) + Vector3.up * view.height;
            eye.enabled = true;
            eye.nearClipPlane = Mathf.Clamp(view.height * .01f, .075f, 10);
            eye.orthographic = view.pitch == -90;
            eye.fieldOfView = view.fov;
            eye.orthographicSize = view.height * Mathf.Tan(view.fov * Mathf.Deg2Rad * .5f);
            eye.transform.SetPositionAndRotation(position, Quaternion.Euler(-view.pitch, view.yaw, 0));
            Shader.SetGlobalFloat("_ArcHeight", view.height);
        }

        void ReturnToRange()
        {
            if (!coastline || !coastline.activeSelf)
                return;
            coastline.SetActive(false);
            range.SetActive(true);
            mat.SetActive(true);
            ball.gameObject.SetActive(true);
            Shader.SetGlobalFloat("_ArcHeight", 0);
            Shader.SetGlobalFloat("_ArcRange", 1);
            eye.orthographic = false;
            eye.farClipPlane = 2100;
            eye.nearClipPlane = .025f;
        }

        [Preserve]
        public void Suspend() => eye.enabled = false;

        [Preserve]
        public void ShowFrame(string json)
        {
            if (string.IsNullOrEmpty(json) || json.Length > 65536)
                return;
            ReplayFrame frame;
            try
            {
                frame = JsonUtility.FromJson<ReplayFrame>(json);
            }
            catch (ArgumentException)
            {
                return;
            }
            if (frame == null)
                return;
            frame.pinned ??= Array.Empty<float>();
            frame.target ??= Array.Empty<float>();
            if (frame.portrait) frame.current = Array.Empty<float>();
            if (!(frame.fov > 0 && frame.fov < 179) ||
                !ValidPoints(frame.current, frame.portrait ? 0 : 3, 603) || !ValidPoints(frame.pinned, 0, 603) ||
                !ValidPoints(frame.eye, 3, 3) || !ValidPoints(frame.aim, 3, 3) ||
                !ValidPoints(frame.target, 0, 3) ||
                (frame.pose != null && frame.pose.Length != 0 && !ValidPoints(frame.pose, 24, 24)))
                return;
            var position = ReplayPoint(frame.eye);
            var forward = ReplayPoint(frame.aim) - position;
            if (forward.sqrMagnitude < .0000001f)
                return;
            ReturnToRange();
            eye.enabled = true;
            eye.fieldOfView = frame.fov;
            eye.transform.SetPositionAndRotation(position, Quaternion.LookRotation(forward));

            // The inspection view receives only a camera. It has no bones, clock or club pose.
            if (portrait.activeSelf != frame.portrait)
            {
                portrait.SetActive(frame.portrait);
                ball.gameObject.SetActive(!frame.portrait);
            }
            if (frame.portrait)
            {
                ArcGolfer.Apply(null);
                pinnedBall.gameObject.SetActive(false);
                trace.enabled = pinnedTrace.enabled = pinnedRing.enabled = landingDiamond.enabled = false;
                return;
            }
            ShowPath(frame.current, ball, trace, frame.trail);
            if (frame.pinned.Length > 0)
                ShowPath(frame.pinned, pinnedBall, pinnedTrace, frame.trail);
            else
                pinnedTrace.enabled = false;
            bool distinct = frame.pinned.Length > 0 &&
                            Vector3.Distance(pinnedBall.position, ball.position) > .0001f;
            pinnedBall.gameObject.SetActive(distinct);
            pinnedRing.enabled =
                distinct && SpanAt(pinnedBall.position) * .012f > GolfScale.BallRadius / PebbleCourse.Yard;
            if (pinnedRing.enabled)
                ShowMarker(pinnedRing, pinnedBall.position, false);
            landingDiamond.enabled = frame.target.Length > 0;
            if (landingDiamond.enabled)
                ShowMarker(landingDiamond, ReplayPoint(frame.target), true);
            ArcGolfer.Apply(frame.pose, frame.chip);
        }
    }
}
#endif
