using System;
using UnityEngine;
using UnityEngine.Scripting;

namespace SwingScope
{
    // SwingScope owns the clock, trajectory, score and lie. The embedded player only draws.
    public sealed partial class CoveRange
    {
        [Serializable]
        sealed class DisplayFrame
        {
            public int mode, hole, pin;
            public float east, south, aim, progress, downrange, lateral;
            public bool high, evening, preview;
            public Rect view, map;
            public float[] path;
            public float[] cameraTravel;
        }

        DisplayFrame display;
        bool leavingTour;

        [Preserve]
        public void DisplayShot(string json)
        {
            var next = JsonUtility.FromJson<DisplayFrame>(json);
            if (next == null || next.mode < 0 || next.mode > 3 ||
                (next.mode == 2 && (next.hole < 1 || next.hole > 18)) ||
                (next.path != null && (next.path.Length % 3 != 0 || next.path.Length > 600)))
                return;
            display = next;
            if (next.mode == 3)
            {
                if (!changingScene)
                    StartCoroutine(EnterTour());
                return;
            }
            if (changingScene)
            {
                if (tour && !leavingTour)
                    StartCoroutine(ResumeSession());
                return;
            }
            DrawSession();
        }

        System.Collections.IEnumerator ResumeSession()
        {
            leavingTour = true;
            yield return LeaveTour();
            leavingTour = false;
            if (display.mode == 3)
                yield return EnterTour();
            else
                DrawSession();
        }

        void DrawSession()
        {
            var f = display;
            if ((int)mode != f.mode)
                Switch((Mode)f.mode);
            bool course = mode == Mode.Pebble;
            if (course)
            {
                round.number = f.hole - 1;
                round.pos = new Vector2(f.east, f.south);
                heading = new Vector2(Mathf.Cos(f.aim), Mathf.Sin(f.aim));
                aerial = f.high;
                if (daylight == f.evening)
                {
                    daylight = !f.evening;
                    ApplyLight();
                }
                BuildHole();
                Address();
            }
            else
            {
                if (!practice && target.yd != f.pin)
                {
                    var selected = Array.Find(model.pins, p => p.yd == f.pin);
                    if (selected != null)
                        Select(selected);
                }
                Tee();
                var facing = Quaternion.Euler(0, f.aim * Mathf.Rad2Deg, 0);
                if (!practice)
                    mat.transform.rotation = facing;
                eye.transform.SetPositionAndRotation(facing * new Vector3(0, 2.68f, -7.15f),
                                                     facing * Quaternion.Euler(9.7f, 0, 0));
            }

            // Each triplet is a recorded [east,south,height] or [forward,right,height] in metres.
            // Rebuild the short polyline on seek, including a backwards scrub or a dropped frame.
            int count = (f.path?.Length ?? 0) / 3;
            if (count == 0)
                return;
            trace.positionCount = count;
            trace.sharedMaterial = Surface("#ff512e");
            trace.widthMultiplier = f.preview ? .047f : .082f;
            var ground = course ? fairways : practice ? practiceGround : pinGround;
            var current = Vector3.zero;
            var landing = new Vector2(f.lateral, f.downrange) / PebbleCourse.Yard;
            float carry = Mathf.Max(.01f, landing.magnitude);
            float lift = course ? 0 : ground.At(landing.x, landing.y).y;
            for (int i = 0; i < count; i++)
            {
                float a = f.path[i * 3], b = f.path[i * 3 + 1], h = f.path[i * 3 + 2];
                current = course ? new Vector3(a, h, -b) : new Vector3(b, h, a) / PebbleCourse.Yard;
                float floor = Mathf.Max(ground.water, ground.At(current.x, current.z).y);
                if (course)
                {
                    float gap = h - coast.Elevation(new Vector2(a, b));
                    current.y += (floor - h + gap) * Mathf.Clamp01(1 - gap / 2);
                }
                else
                {
                    // A flat range flight descends gradually to its landing height.
                    // Following every fold in the valley would bend the airborne arc.
                    float fraction = new Vector2(current.x, current.z).magnitude / carry;
                    current.y += fraction < 1 ? lift * fraction : floor;
                }
                current.y = Mathf.Max(current.y, floor) + .047f;
                trace.SetPosition(i, current);
            }
            if (f.preview)
                return;
            ball.position = current;
            float t = Mathf.Clamp01(f.progress);
            if (course && f.cameraTravel?.Length == 3)
            {
                FollowCourse(current, f.cameraTravel, t);
                return;
            }

            ball.localScale = Vector3.one * Mathf.Lerp(.104f, .48f, Mathf.Sin(t * Mathf.PI));
            var forward = course ? Horizontal(heading) :
                new Vector3(Mathf.Sin(f.aim), 0, Mathf.Cos(f.aim));
            var chase = current - forward * Mathf.Lerp(11, 5, t) + Vector3.up * (3 + 4 * t);
            chase.y = Mathf.Max(chase.y, ground.At(chase.x, chase.z).y + 2);
            eye.transform.position = Vector3.Lerp(eye.transform.position, chase, Mathf.SmoothStep(0, 1, t * 2.5f));
            eye.transform.LookAt(current + forward * Mathf.Lerp(6, 1.8f, t));
        }

        void FollowCourse(Vector3 current, float[] travel, float progress)
        {
            // Address() restores the same starting pose on each frame, including a replay seek.
            var offset = new Vector3(travel[0], travel[2], -travel[1]);
            var forward = Horizontal(heading);
            var right = Vector3.Cross(Vector3.up, forward);
            // Rise and move off the shot line so the tracer reads against the fairway.
            // A short chip keeps the camera near the golfer.
            float wide = Mathf.SmoothStep(0, 1, offset.magnitude / 65f);
            var seat = eye.transform.position + offset +
                (right * 21 - forward * 11 + Vector3.up * 15) * wide;
            seat.y = Mathf.Max(seat.y, fairways.At(seat.x, seat.z).y + .85f);

            var toBall = current - seat;
            var framing = Quaternion.LookRotation(toBall) * Quaternion.Euler(-3, -5 * wide, 0);
            eye.transform.rotation = Quaternion.Slerp(eye.transform.rotation, framing,
                Mathf.SmoothStep(0, 1, progress / .065f));
            eye.transform.position = seat;
            eye.fieldOfView = Mathf.Lerp(39, 51, wide);

            // Keep the ball and path legible at distance without enlarging the ball at the apex.
            float span = 2 * toBall.magnitude * Mathf.Tan(eye.fieldOfView * Mathf.Deg2Rad * .5f);
            ball.localScale = Vector3.one * Mathf.Max(.104f, span * .017f);
            trace.widthMultiplier = Mathf.Max(.055f, span * .005f);
        }

        static Rect Pixels(Rect box) => new Rect(box.x * Screen.width, box.y * Screen.height,
                                                 box.width * Screen.width, box.height * Screen.height);

        void DisplayMap()
        {
            if (!yardage.Ready || display.mode == 3)
                return;
            var box = Pixels(display.map);
            if (box.width > 0 && box.height > 0)
                GUI.DrawTexture(box, yardage.Image, ScaleMode.StretchToFill, false);
        }
    }
}
