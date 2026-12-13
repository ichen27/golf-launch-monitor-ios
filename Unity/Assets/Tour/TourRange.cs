using System;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    // The course and camera use yards. The flight integrator uses metres.
    public sealed partial class TourRange : MonoBehaviour
    {
        public Texture2D tee, chart, grass;
        public Shader surface, finish;
        const float Yard = PebbleCourse.Yard, W = 1672, H = 941;
        sealed class Green
        {
            public int yards;
            public Vector2 pos;
            public float radius;
            public Green(int distance, float across, float r)
            {
                yards = distance;
                pos = new Vector2(across, Mathf.Sqrt(distance * distance - across * across));
                radius = r;
            }
            public float Bearing => Mathf.Atan2(pos.x, pos.y) * Mathf.Rad2Deg;
        }

        readonly Green[] greens = { new Green(75, -18, 7), new Green(110, 23, 10), new Green(160, -4.5f, 11),
                                    new Green(215, -46, 12), new Green(275, 23, 14) };
        // Centre, lateral and longitudinal radii in yards, shared with the tracking camera.
        readonly Vector4[] traps = { new Vector4(-23, 63, 7, 4),  new Vector4(36, 100, 9, 5),
                                     new Vector4(-15, 151, 6, 4), new Vector4(-30, 207, 7, 6),
                                     new Vector4(-58, 202, 5, 4), new Vector4(37, 262, 8, 5),
                                     new Vector4(8, 271, 4, 3) };
        PebbleCourse.Club[] bag;
        CoveModel.Shot[] presets;
        int target = 2, club = 6, power = 100, shape, wind;
        float offset;
        bool live, approach, follow = true, muted, testing;
        enum Menu
        {
            None,
            Club,
            Shape,
            Target,
            Reset,
            Tips
        }
        Menu menu;
        Green Pin => greens[target];
        float Aim => Pin.Bearing + offset;
        static readonly string[] Shapes = { "Straight", "Draw", "Fade" };
        static readonly int[] Winds = { 0, 5, -5, 10, -10 };
        class Attempt
        {
            public GolfFlight flight;
            public int target;
            public float carry, total, miss, side;
            public Vector2 landing;
            public bool hit;
        }
        readonly List<Attempt> shots = new();
        Attempt last;
        float average, distance, altitude;
        Vector3 current;
        readonly float[] best = new float[5];

        void Awake()
        {
            Application.targetFrameRate = 60;
            testing = Environment.GetCommandLineArgs().Contains("-tourSmoke");
            bag = JsonUtility.FromJson<PebbleCourse>(Resources.Load<TextAsset>("Pebble").text).clubs;
            presets = CoveModel.Load().shots;
            SetupWorld();
            SetupSound();
            Choose(2);
        }

        void Choose(int index)
        {
            target = index;
            offset = 0;
            var shot =
                presets.OrderBy(s => Mathf.Abs(s.carry - Pin.yards) + Mathf.Abs(s.power - 100) * .10f).First();
            club = Array.FindIndex(bag, c => c.name == shot.club);
            // Start with the stock club, then find the closest calm carry for the downhill lie.
            int min = 40, max = club == 0 ? 130 : 110;
            while (min < max)
            {
                int mid = (min + max) / 2;
                if (Simulate(mid, 0, 0).carry < Pin.yards)
                    min = mid + 1;
                else
                    max = mid;
            }
            power = min;
            if (min > 40 && Simulate(min, 0, 0).miss > Simulate(min - 1, 0, 0).miss)
                power--;
            menu = Menu.None;
            ShowAddress();
        }

        void ChangeClub(int value)
        {
            club = (value + bag.Length) % bag.Length;
            power = 100;
            menu = Menu.None;
        }

        void ChangePower(int delta) => power = Mathf.Clamp(power + delta, 40, club == 0 ? 130 : 110);
        void Adjust(float degrees) => offset = Mathf.Clamp(offset + degrees, -20 - Pin.Bearing,
                                                           20 - Pin.Bearing);

        string SurfaceAt(Vector2 metres)
        {
            var p = new Vector2(metres.x, -metres.y) / Yard;
            foreach (var g in greens)
                if (Vector2.Distance(p, g.pos) <= g.radius)
                    return "green";
            foreach (var b in traps)
                if (TrapDistance(p.x, p.y, b) <= 1)
                    return "bunker";
            if (Ground(p.x, p.y) <= SeaLevel)
                return "water";
            return Mathf.Abs(p.x) > 52 || p.y > 320 ? "rough" : "fairway";
        }

        Attempt Strike() => Simulate(power, wind, shape);

        Attempt Simulate(int power, int wind, int shape)
        {
            var spec = bag[club];
            float f = power * .01f;
            var flight =
                GolfFlight.Launch(null, Vector2.zero, PebbleCourse.Turn(Vector2.down, Aim), spec.speed * f,
                                  spec.loft, spec.spin * Mathf.Min(f, 1), new Vector2(Winds[wind], 0),
                                  shape == 1   ? -9
                                  : shape == 2 ? 9
                                               : 0,
                                  surfaceAt: SurfaceAt, elevationAt: Elevation);
            var p = new Vector2(flight.first.x, -flight.first.y) / Yard;
            float miss = Vector2.Distance(Pin.pos, p);
            return new Attempt { target = target,
                                 flight = flight,
                                 landing = p,
                                 carry = flight.carry / Yard,
                                 total = flight.total / Yard,
                                 miss = miss,
                                 hit = miss <= Pin.radius,
                                 side = p.x };
        }

        void Record(Attempt a)
        {
            last = a;
            shots.Add(a);
            average += (a.carry - average) / shots.Count;
            if (a.hit && (best[a.target] == 0 || a.miss < best[a.target]))
                best[a.target] = a.miss;
        }

        void ResetRun()
        {
            shots.Clear();
            average = 0;
            last = null;
            Array.Clear(best, 0, best.Length);
            menu = Menu.None;
            ShowAddress();
        }

        void Hit(bool replay = false)
        {
            if (live || (replay && last == null))
                return;
            menu = Menu.None;
            StartCoroutine(Animate(replay ? last : Strike(), replay));
        }

        IEnumerator Animate(Attempt shot, bool replay)
        {
            live = true;
            distance = altitude = 0;
            current = Vector3.zero;
            surveying = false;
            float initialHeading = heading, initialHeight = scout;
            float transition = Mathf.Max(.12f, .54f * scout);
            var bearing = Mathf.Atan2(shot.flight.path[1].x, shot.flight.path[1].z) * Mathf.Rad2Deg;
            for (float elapsed = 0; elapsed < transition; elapsed += Time.deltaTime)
            {
                float fraction = Blend(0, transition, elapsed);
                heading = Mathf.Lerp(initialHeading, bearing, fraction);
                scout = initialHeight * (1 - fraction);
                TeeCamera();
                yield return null;
            }
            heading = bearing;
            scout = 0;
            ShowAddress();
            var f = shot.flight;
            float duration = Mathf.Clamp(f.impact * .020f, 1.75f, 4.25f);
            float rollTime = Mathf.Clamp((f.path.Count - f.impact - 1) * .020f, .42f, 1.6f);
            float start = Time.time;
            bool bounced = false;
            if (!muted)
                source.PlayOneShot(strike, .85f);
            while (true)
            {
                float t = Time.time - start;
                float u = Mathf.Clamp01(t / duration), roll = Mathf.Clamp01((t - duration) / rollTime);
                float sample = u * f.impact + roll * (f.path.Count - 1 - f.impact);
                int i = Math.Min((int)sample, f.path.Count - 1);
                current = Vector3.Lerp(f.path[i], f.path[Math.Min(i + 1, f.path.Count - 1)], sample - i) / Yard;
                distance = new Vector2(current.x, current.z).magnitude;
                altitude = Mathf.Max(0, current.y - Ground(current.x, current.z)) * 3;
                if (u >= 1 && !bounced)
                {
                    bounced = true;
                    if (!muted)
                        source.PlayOneShot(tap, .42f);
                }
                DrawShot(f, i, u, roll);
                if (roll == 1)
                    break;
                yield return null;
            }
            if (!replay)
                Record(shot);
            yield return new WaitForSeconds(.72f);
            live = false;
            ShowAddress();
        }

        void Update()
        {
            if (Input.GetKeyDown(KeyCode.M))
                muted = !muted;
            if (Input.GetKeyDown(KeyCode.V))
            {
                follow = !follow;
            }
            if (live)
                return;
            if (Input.GetKeyDown(KeyCode.Escape))
            {
                menu = Menu.None;
                return;
            }
            if (menu != Menu.None)
                return;
            if (Input.GetKeyDown(KeyCode.Tab))
                surveying = !surveying;
            if (Input.GetKeyDown(KeyCode.LeftArrow))
                Adjust(-.5f);
            if (Input.GetKeyDown(KeyCode.RightArrow))
                Adjust(.5f);
            if (Input.GetKeyDown(KeyCode.UpArrow))
                ChangePower(5);
            if (Input.GetKeyDown(KeyCode.DownArrow))
                ChangePower(-5);
            if (Input.GetKeyDown(KeyCode.C))
                ChangeClub(club + 1);
            if (Input.GetKeyDown(KeyCode.S))
                shape = (shape + 1) % 3;
            for (int i = 0; i < 5; i++)
                if (Input.GetKeyDown(KeyCode.Alpha1 + i))
                    Choose(i);
            if (Input.GetKeyDown(KeyCode.Space))
                Hit();
            else if (Input.GetKeyDown(KeyCode.R))
                Hit(true);
        }
    }
}
