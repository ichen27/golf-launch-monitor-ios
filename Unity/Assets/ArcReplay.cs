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
            public string map;
            public int hole;
            public float east, south, height, yaw, pitch, fov;
            public bool framePin;
        }

        // The optional browser overlay follows the physical flagstick. Report
        // the horizontal distance and rise from the mat/tee, never the camera.
        [System.Runtime.InteropServices.DllImport("__Internal")]
        static extern void ArcPinView(float u, float v, float depth, float horizontal,
                                      float rise, float pitch);

        GameObject exploring, explorerRange;
        LinksTerrain explorerGround;
        Material explorerLanes;

        // Keep the flat range used by the supplied replay positions intact.
        // The explorer loads each native practice terrain once, on demand.
        void LoadPractice(bool pins)
        {
            if (pins && !challenge)
            {
                pinGround = new LinksTerrain(LinksStyle.Layout.Pins);
                challenge = Ground("Field", pinGround, model.trees);
                foreach (var p in model.pins)
                    Flag(pinGround.At(p.x, p.z), PebbleCourse.Yard, p.color);
            }
            if (!pins && !explorerRange)
            {
                explorerGround = new LinksTerrain(LinksStyle.Layout.Range, null, model);
                explorerRange = Ground("Practice range", explorerGround, model.woods);
                foreach (var spot in model.spots)
                    Flag(explorerGround.At(spot.x, spot.z), PebbleCourse.Yard, "#ed4226");
            }
            group = null;
        }

        void Explore(GameObject scene)
        {
            if (exploring == scene)
                return;
            if (exploring)
                exploring.SetActive(false);
            else
            {
                range.SetActive(false);
                portrait.SetActive(false);
                ball.gameObject.SetActive(false);
                pinnedBall.gameObject.SetActive(false);
                trace.enabled = pinnedTrace.enabled = pinnedRing.enabled = landingDiamond.enabled = false;
                ArcGolfer.Apply(null);
                Shader.SetGlobalFloat("_ArcRange", 0);
                eye.farClipPlane = 8500;
            }
            exploring = scene;
            exploring.SetActive(true);
            mat.SetActive(scene != coastline);
            Shader.SetGlobalFloat("_ArcPractice", scene == coastline ? 0 : 1);
        }

        // Camera positions enter in metres. Never open a round, load player
        // preferences or simulate a shot from this camera feed.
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

            Vector3 position, targetFoot, teeFoot;
            float metres = 1;
            float height = view.height;
            if (view.map == "range" || view.map == "pins")
            {
                bool pins = view.map == "pins";
                int index = view.hole - 1;
                if (index >= (pins ? model.pins.Length : model.spots.Length) ||
                    view.east > 182.88f || view.south > 329.184f)
                    return;
                LoadPractice(pins);
                Explore(pins ? challenge : explorerRange);
                var point = pins ? model.pins[index].Center
                                 : new Vector3(model.spots[index].x, 0, model.spots[index].z);
                (pins ? targets : explorerLanes).SetVector("_Pin", new Vector4(point.x, point.z, 0, 0));
                mat.transform.rotation = pins ? Quaternion.LookRotation(point) : Quaternion.identity;
                // Both practice grids run from -100 to +100 yards across and
                // from +340 to -20 down the image. The tee is world zero.
                float east = view.east / PebbleCourse.Yard - 100;
                float south = view.south / PebbleCourse.Yard - 340;
                metres = PebbleCourse.Yard;
                var surface = pins ? pinGround : explorerGround;
                targetFoot = surface.At(point.x, point.z);
                teeFoot = surface.At(0, 0);
                height /= PebbleCourse.Yard;
                position = (pins ? pinGround : explorerGround).CameraGround(east, south) + Vector3.up * height;
            }
            else
            {
                if (!string.IsNullOrEmpty(view.map) && view.map != "pebble")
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
                Explore(coastline);
                round.number = view.hole - 1;
                BuildHole();
                targetFoot = flag.position;
                teeFoot = fairways.At(Hole.Tee);
                position = fairways.CameraGround(view.east, view.south) + Vector3.up * view.height;
            }
            eye.enabled = true;
            eye.nearClipPlane = Mathf.Clamp(height * .01f, .075f, 10);
            eye.orthographic = view.pitch == -90;
            eye.fieldOfView = view.fov;
            eye.orthographicSize = height * Mathf.Tan(view.fov * Mathf.Deg2Rad * .5f);
            // Centre the approach using the actual terrain beneath the camera
            // and the flag. Leave the horizon and all free-flight poses alone.
            if (view.framePin && !eye.orthographic)
            {
                var offset = targetFoot - position;
                float forward = Vector3.Dot(offset, Quaternion.Euler(0, view.yaw, 0) * Vector3.forward);
                if (forward > 0)
                    view.pitch = Mathf.Clamp(Mathf.Atan2(offset.y, forward) * Mathf.Rad2Deg -
                                             view.fov * .095f, -85, 55);
            }
            eye.transform.SetPositionAndRotation(position, Quaternion.Euler(-view.pitch, view.yaw, 0));
            Shader.SetGlobalFloat("_ArcHeight", height);
            var delta = (targetFoot - teeFoot) * metres;
            Vector3 top = targetFoot + Vector3.up * (GolfScale.PoleHeight / metres);
            var screen = eye.WorldToViewportPoint(top);
            ArcPinView(screen.x, 1 - screen.y, screen.z * metres,
                       new Vector2(delta.x, delta.z).magnitude, delta.y, view.pitch);
        }

        void ReturnToRange()
        {
            if (!exploring)
                return;
            exploring.SetActive(false);
            exploring = null;
            range.SetActive(true);
            mat.SetActive(true);
            mat.transform.rotation = Quaternion.identity;
            ball.gameObject.SetActive(true);
            Shader.SetGlobalFloat("_ArcHeight", 0);
            Shader.SetGlobalFloat("_ArcPractice", 0);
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
