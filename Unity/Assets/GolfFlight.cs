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

    // The shared solver works in map metres. Only the finished path uses Unity axes.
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
#if UNITY_EDITOR_OSX || UNITY_STANDALONE_OSX || (UNITY_IOS && !UNITY_EDITOR)
            float Height(Vector2 at) => elevationAt != null ? elevationAt(at) :
                course == null ? 0 : course.Elevation(at);
            string Surface(Vector2 at) =>
                surfaceAt != null ? surfaceAt(at) : course != null
                    ? course.Surface(at)
                    : (pinRadius > 0 && (at - new Vector2(pinEast, pinDistance)).magnitude <= pinRadius
                           ? "green"
                           : "fairway");
            // Suggested-club searches use a level fairway. Keep their thousands
            // of height queries inside the VM instead of crossing back to Unity.
            bool flat = course == null && elevationAt == null && surfaceAt == null && pinRadius <= 0;
            var values = DimplePhysics.Solve(flat ? null : Height, flat ? null : Surface,
                start.x, start.y, forward.x, forward.y, speed, loft, spin, wind.x, wind.y, axis);
            var shot = new GolfFlight {
                impact = (int)values[0], carry = (float)values[1],
                total = (float)values[2], peak = (float)values[3]
            };
            for (int i = 4; i < values.Length; i += 3)
                shot.path.Add(new Vector3((float)values[i], (float)values[i + 1], (float)values[i + 2]));
            var first = shot.path[shot.impact];
            var end = shot.path[shot.path.Count - 1];
            shot.first = new Vector2(first.x, -first.z);
            shot.end = new Vector2(end.x, -end.z);
            shot.lie = Surface(shot.end);
            return shot;
#else
            // Arc Lab WebGL only displays the timeline supplied by its browser host.
            throw new System.PlatformNotSupportedException("Interactive golf needs the Mac or iOS player.");
#endif
        }
    }
}
