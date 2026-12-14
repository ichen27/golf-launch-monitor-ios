using System.Collections.Generic;
using UnityEngine;

namespace SwingScope
{
    // Metres, mirrored in course/scale.js. Range scenes use yards.
    internal static class GolfScale
    {
        public const float BallDiameter = .04267f, BallRadius = BallDiameter / 2;
        public const float CupRadius = .054f, MarkerDiameter = .127f;
        public const float PoleHeight = 2.286f, PoleDiameter = .0127f;
        public const float FlagWidth = .508f, FlagHeight = .3556f;

        public static void PlaceBall(Transform ball, Vector3 ground, float metresPerUnit)
        {
            ball.localScale = Vector3.one * (BallDiameter / metresPerUnit);
            ball.position = ground + Vector3.up * (BallRadius / metresPerUnit);
        }

        // Flight samples already include the radius above the physics surface.
        public static float CourseHeight(float centre, float elevation, float surface)
        {
            float gap = centre - elevation - BallRadius;
            return Mathf.Max(surface + BallRadius, centre + (surface - elevation) * Mathf.Clamp01(1 - gap / 2));
        }
    }

    // Port of course/physics.js. Local flight coordinates are forward, right and up.
    sealed class GolfFlight
    {
        public readonly List<Vector3> path = new List<Vector3>();
        public Vector2 first, end;
        public float carry, total, peak;
        public int impact;
        public string lie;
        public bool Penalty => lie == "water" || lie == "out";
        public static int Putts(float metres) => metres < GolfScale.CupRadius       ? 0
                                                 : metres < 10 * PebbleCourse.Foot  ? 1
                                                 : metres <= 65 * PebbleCourse.Foot ? 2
                                                                                    : 3;

        public static GolfFlight Launch(PebbleCourse course, Vector2 start, Vector2 forward, float speed,
                                        float loft, float spin, Vector2 wind, float axis = 0,
                                        float pinRadius = 0, float pinDistance = 0, float pinEast = 0,
                                        System.Func<Vector2, string> surfaceAt = null,
                                        System.Func<Vector2, float> elevationAt = null)
        {
            var shot = new GolfFlight();
            var right = PebbleCourse.Right(forward);
            float Height(Vector2 at) => elevationAt != null ? elevationAt(at) :
                course == null ? 0 : course.Elevation(at);
            string Surface(Vector2 at) =>
                surfaceAt != null ? surfaceAt(at) : course != null
                    ? course.Surface(at)
                    : (pinRadius > 0 && (at - new Vector2(pinEast, pinDistance)).magnitude <= pinRadius
                           ? "green"
                           : "fairway");
            const float radius = GolfScale.BallRadius, dt = .01f;
            float baseY = Height(start) + radius, time = 0;
            var p = new Vector3(0, 0, baseY);
            var v = new Vector3(Mathf.Cos(loft * Mathf.Deg2Rad), 0, Mathf.Sin(loft * Mathf.Deg2Rad));
            float tilt = axis * Mathf.Deg2Rad;
            var spinAxis = new Vector3(-Mathf.Sin(tilt) * v.z, -Mathf.Cos(tilt), Mathf.Sin(tilt) * v.x);
            v *= speed * .44704f;
            var air = new Vector3(Vector2.Dot(wind, forward), Vector2.Dot(wind, right), 0) * .44704f;
            Vector2 World() => start + forward * p.x + right * p.y;
            float Gap() => p.z - Height(World()) - radius;
            void Record()
            {
                var w = World();
                shot.path.Add(new Vector3(w.x, p.z, -w.y));
            }
            Vector3 Accel(Vector3 velocity, float t)
            {
                var r = velocity - air;
                float u = Mathf.Max(.0000001f, r.magnitude);
                float ratio = Mathf.Min(.6f, spin * Mathf.PI / 30 * radius * Mathf.Exp(-.04f * t) / u);
                float drag = .21f + .18f * ratio + .1f / (1 + Mathf.Pow(u / 28, 6));
                float lift = 1.6f * ratio / (1 + 3 * ratio);
                const float k = .5f * 1.184f * Mathf.PI * radius * radius / .04593f;
                return k * u * (lift * Vector3.Cross(spinAxis, r) - drag * r) - Vector3.forward * 9.80665f;
            }
            Record();
            for (int i = 0; i < 2000; i++)
            {
                float above = Mathf.Max(0, Gap());
                var old = p;
                var mid = v + Accel(v, time) * (.5f * dt);
                p += mid * dt;
                v += Accel(mid, time + .5f * dt) * dt;
                shot.peak = Mathf.Max(shot.peak, p.z - baseY);
                float gap = Gap();
                if (gap <= 0)
                {
                    p = old + mid * (dt * above / Mathf.Max(1e-8f, above - gap));
                    break;
                }
                time += dt;
                if (i % 3 == 0)
                    Record();
            }
            shot.first = World();
            shot.carry = Vector2.Distance(start, shot.first);
            shot.impact = shot.path.Count;
            Record();

            int hops = 0;
            bool rolling = false;
            for (int i = 0; i < 1600; i++)
            {
                var pos = World();
                string type = Surface(pos);
                if (type == "water" || type == "out")
                    break;
                var props = type switch { "green" => new Vector3(.2f, .32f, .57f),
                                          "fairway" => new Vector3(.26f, .44f, 1.55f),
                                          "tee" => new Vector3(.25f, .4f, 1.8f),
                                          "bunker" => new Vector3(.04f, .055f, 7.5f),
                                          _ => new Vector3(.11f, .21f, 3.8f) };
                float Slope(Vector2 d) => Height(pos + .5f * d) - Height(pos - .5f * d);
                var slope = new Vector2(Slope(forward), Slope(right));
                float groundSpeed = Vector2.Dot(slope, v);
                if (!rolling && Gap() < .001f && v.z <= groundSpeed)
                {
                    float up = Mathf.Max(0, (groundSpeed - v.z) * props.x);
                    float retain = props.y * Mathf.Max(.33f, 1 - spin / 15500);
                    v.x *= retain;
                    v.y *= retain;
                    v.z = up + Vector2.Dot(slope, v);
                    rolling = up < .65f || ++hops >= 2;
                }
                const float step = .02f;
                if (rolling)
                {
                    var roll = new Vector2(v.x, v.y) - slope * (6.5f * step);
                    float u = roll.magnitude;
                    if (u < .12f + props.z * step)
                        break;
                    v = roll * Mathf.Max(0, 1 - (props.z + .025f * u * u) * step / u);
                }
                else
                    v.z -= 9.81f * step;
                p += v * step;
                float floor = Height(World()) + radius;
                p.z = rolling ? floor : Mathf.Max(p.z, floor);
                if (i % 2 == 0)
                    Record();
            }
            Record();
            shot.end = World();
            shot.total = (shot.end - start).magnitude;
            shot.lie = Surface(shot.end);
            return shot;
        }
    }
}
