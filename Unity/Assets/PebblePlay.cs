using System;
using System.Collections;
using System.Linq;
using UnityEngine;
using static SwingScope.PebbleCourse;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        enum Mode
        {
            Range,
            Pins,
            Pebble
        }
        Mode mode;
        enum Panel
        {
            None,
            Scores,
            Records,
            Bag,
            Launch,
            Restart,
            Wind
        }
        Panel panel;
        const string RoundKey = "pebble.round.1";
        [Serializable]
        sealed class Round
        {
            public int number = 6, strokes;
            public Vector2 pos;
            public int[] scores = new int[18];
        }
        Round round;
        Hole Hole => coast.holes[round.number];
        Vector2 heading, wind;
        int club, power = 100;
        float aimDistance;
        GolfFlight pending;
        bool testPlayer;
        readonly System.Collections.Generic.Dictionary<int, float> bestFeet = new();
        string PinKey(int yd) => "pin.best." + yd;
        float Best(int yd)
        {
            if (!bestFeet.TryGetValue(yd, out var value))
                bestFeet[yd] = value = testPlayer ? -1 : PlayerPrefs.GetFloat(PinKey(yd), -1);
            return value;
        }

        bool ScorePin(float miss)
        {
            if (miss > target.radius)
                return false;
            hits++;
            float feet = miss * 3;
            if (Best(target.yd) >= 0 && Best(target.yd) <= feet)
                return false;
            bestFeet[target.yd] = feet;
            if (!testPlayer)
            {
                PlayerPrefs.SetFloat(PinKey(target.yd), feet);
                PlayerPrefs.Save();
            }
            return true;
        }

        void Switch(Mode next)
        {
            mode = next;
            panel = Panel.None;
            bool course = next == Mode.Pebble;
            LoadCoast();
            if (coastline)
                coastline.SetActive(course);
            range.SetActive(next == Mode.Range);
            challenge.SetActive(next == Mode.Pins);
            mat.SetActive(!course);
            ApplyLight();
            eye.farClipPlane = course ? 6500 : 2100;
            eye.fieldOfView = 41;
            if (!course)
            {
                trace.widthMultiplier = .19f;
                SetMode(next == Mode.Range);
                return;
            }
            if (round == null)
            {
                if (!testPlayer && PlayerPrefs.HasKey(RoundKey))
                {
                    try
                    {
                        round = JsonUtility.FromJson<Round>(PlayerPrefs.GetString(RoundKey));
                    }
                    catch (ArgumentException)
                    {
                        round = null;
                    }
                }
                if (round?.scores?.Length != 18 || round.number < 0 || round.number >= 18 ||
                    round.strokes < 0 || round.strokes > 10 ||
                    !(round.pos.x >= 1 && round.pos.x <= coast.width - 2 && round.pos.y >= 1 &&
                      round.pos.y <= coast.height - 2))
                {
                    round = new Round();
                    round.pos = Hole.Tee;
                }
            }
            Ready();
        }

        void Save()
        {
            if (testPlayer)
                return;
            PlayerPrefs.SetString(RoundKey, JsonUtility.ToJson(round));
            PlayerPrefs.Save();
        }

        void StartHole(int index)
        {
            round.number = index;
            round.pos = Hole.Tee;
            round.strokes = 0;
            Ready();
            Save();
        }

        float LieFactor() => coast.Surface(round.pos) switch { "rough" => .91f, "bunker" => .65f,
                                                               _ => 1 };
        GolfFlight Preset(int index, int percent, bool flat = false)
        {
            var c = coast.clubs[index];
            float fraction = percent * .01f;
            return GolfFlight.Launch(flat ? null : coast, flat ? Vector2.zero : round.pos, heading,
                                     c.speed * fraction * LieFactor(), c.loft, c.spin * Mathf.Min(fraction, 1),
                                     flat ? Vector2.zero : wind);
        }

        void Ready()
        {
            pending = null;
            panel = Panel.None;
            aerial = false;
            BuildHole();
            float distance = (Hole.Pin - round.pos).magnitude;
            var waypoint = Hole.Pin;
            if (distance > 235)
                foreach (var p in Hole.route.Skip(1))
                    if ((p - round.pos).magnitude > 115 && (p - Hole.Pin).magnitude < distance - 25)
                    {
                        waypoint = p;
                        break;
                    }
            heading = (waypoint - round.pos).normalized;
            aimDistance = Mathf.Min((waypoint - round.pos).magnitude, 225);
            float desired = distance / Yard + (coast.Elevation(Hole.Pin) - coast.Elevation(round.pos)) * .9f;
            float best = float.MaxValue;
            int first = coast.Surface(round.pos) == "bunker" ? 9 : round.strokes == 0 ? 0 : 1;
            for (int i = first; i < coast.clubs.Length; i++)
            {
                float diff = Preset(i, 100, true).total / Yard - desired;
                float cost = Mathf.Abs(diff) + (diff < -5 ? 5 : 0);
                if (cost < best)
                {
                    best = cost;
                    club = i;
                }
            }
            power = 100;
            if (desired < 65)
            {
                int lo = 5, hi = 100;
                while (lo < hi)
                {
                    int mid = (lo + hi) / 2;
                    if (Preset(club, mid, true).total / Yard < desired)
                        lo = mid + 1;
                    else
                        hi = mid;
                }
                power = lo;
            }
            Address();
        }

        int StrokeCount => round.strokes + 1 + (pending.Penalty ? 1 : 0);
        float Remaining => (pending.end - Hole.Pin).magnitude;
        int AutoPutts => pending.lie == "green" && Remaining < 36 ? GolfFlight.Putts(Remaining) : -1;
        bool Finished => AutoPutts >= 0 || StrokeCount >= Hole.par + 5;
        void Accept()
        {
            if (Finished)
            {
                round.scores[round.number] = StrokeCount + Math.Max(AutoPutts, 0);
                bool last = round.number == 17;
                StartHole(last ? 0 : round.number + 1);
                if (last)
                    panel = Panel.Scores;
            }
            else
            {
                if (!pending.Penalty)
                    round.pos = pending.end;
                round.strokes = StrokeCount;
                Ready();
                Save();
            }
        }

        IEnumerator WatchShot(GolfFlight shot, bool pin = false)
        {
            flying = true;
            if (!pin)
            {
                pending = shot;
                aerial = false;
                Address();
            }
            var path = shot.path;
            var start = eye.transform.position;
            Vector3 forward = (path[shot.impact] - path[0]);
            forward.y = 0;
            forward.Normalize();
            float scale = pin ? 1 / Yard : 1;
            float duration = Mathf.Clamp(shot.carry * .017f, 1.4f, 3.5f);
            float finish = Mathf.Clamp((path.Count - shot.impact) * .018f, .4f, 1.6f);
            float begin = Time.time;
            Vector3 At(int i)
            {
                var p = path[i] * scale;
                // Reconcile rendered contours with the flight reference plane.
                // The recorded carry, lie, roll and scoring remain in map units.
                if (pin)
                {
                    var touch = path[shot.impact] * scale;
                    float ground = pinGround.At(p.x, p.z).y;
                    float lift = pinGround.At(touch.x, touch.z).y;
                    p.y += i >= shot.impact ? ground : lift * i / shot.impact;
                    p.y = Mathf.Max(p.y, Mathf.Max(ground, pinGround.water));
                }
                else
                {
                    float elevation = coast.Elevation(new Vector2(p.x, -p.z));
                    p.y = Mathf.Max(1, p.y + (fairways.At(p.x, p.z).y - elevation) *
                                                 Mathf.Clamp01(1 - (p.y - elevation) / 2));
                }
                return p + Vector3.up * .047f;
            }
            trace.positionCount = 0;
            int last = 0;
            while (true)
            {
                float t = Time.time - begin;
                float f = Mathf.Clamp01(t / duration), roll = Mathf.Clamp01((t - duration) / finish);
                float sample = f * shot.impact + roll * (path.Count - 1 - shot.impact);
                int i = Mathf.Min((int)sample, path.Count - 1);
                ball.position = Vector3.Lerp(At(i), At(Math.Min(i + 1, path.Count - 1)), sample - i);
                ball.localScale = Vector3.one * Mathf.Lerp(.094f, .55f, Mathf.Sin(f * Mathf.PI));
                trace.positionCount = i + 1;
                while (last <= i)
                {
                    trace.SetPosition(last, At(last));
                    last++;
                }
                var chase = ball.position - forward * Mathf.Lerp(11, 5, f) + Vector3.up * (3 + 4 * f);
                if (!pin)
                    chase.y = Mathf.Max(chase.y, coast.Elevation(new Vector2(chase.x, -chase.z)) + 2);
                eye.transform.position = Vector3.Lerp(start, chase, Mathf.SmoothStep(0, 1, f * 2.5f));
                eye.transform.LookAt(ball.position + forward * Mathf.Lerp(6, .3f, f));
                if (roll >= 1)
                    break;
                yield return null;
            }
            yield return new WaitForSeconds(.35f);
            flying = false;
        }
    }
}
