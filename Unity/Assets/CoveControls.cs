using System;
using UnityEngine;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        GUIStyle text, small;
        static readonly Color Ink = Tint("#102927");
        static readonly Color Lime = Tint("#c2fa76");

        static void Fill(Rect rect, Color color, float radius = 0)
        {
            GUI.DrawTexture(rect, Texture2D.whiteTexture, ScaleMode.StretchToFill, true, 0, color, 0, radius);
        }

        bool Button(Rect rect, string title, bool accent = false)
        {
            Fill(rect, accent ? Lime : Ink, 9);
            text.normal.textColor = accent ? Ink : Color.white;
            return GUI.Button(rect, title, text);
        }

        void Map(Rect r)
        {
            Fill(new Rect(r.x, 0, r.width, Screen.height / GUI.matrix.m11), Ink);
            if (!yardage.Ready)
                return;
            GUI.DrawTexture(r, yardage.Image);
            Label(new Rect(r.x, (r.y - 28) * .5f, r.width, 28),
                  practice ? $"CARRY    {Shot.carry:F0} yd" : $"TARGET    {target.yd} yd", true);
            string alignment = aim == 0 ? "Straight" : $"{Math.Abs(aim)}° {(aim < 0 ? "left" : "right")}";
            Label(new Rect(r.x, r.yMax + (r.y - 28) * .5f, r.width, 28),
                  practice ? "Aim    " + alignment : $"Radius    {target.radius:F0} yd");
            var tee = yardage.Plot(r, Vector3.zero);
            var end = yardage.Plot(r, Direction * (practice ? Shot.carry : target.yd));
            var delta = end - tee;
            for (float d = 0; d < delta.magnitude; d += 6)
            {
                var p = tee + delta.normalized * d;
                if (r.Contains(p))
                    Dot(p, 1, Color.white);
            }
            if (!practice && aim != 0 && r.Contains(end))
            {
                Dot(end, 5, Ink);
                Dot(end, 3, Color.white);
            }
            if (practice)
            {
                foreach (var flag in model.spots)
                {
                    var flagPoint = yardage.Plot(r, new Vector3(flag.x, 0, flag.z));
                    Dot(flagPoint, 3.35f, Ink);
                    Dot(flagPoint, 2.45f, Tint("#ff8059"));
                }
                text.fontSize = 10;
                for (int yd = 50; yd <= 300; yd += 50)
                {
                    var p = yardage.Plot(r, Vector3.forward * yd);
                    Fill(new Rect(r.xMax - 39, p.y - .5f, 10, 1), Color.white);
                    Fill(new Rect(r.xMax - 28, p.y - 8, 26, 16), Ink, 5);
                    Label(new Rect(r.xMax - 28, p.y - 9, 26, 18), yd.ToString());
                }
                text.fontSize = 13;
                if (r.Contains(end))
                {
                    Dot(end, 6, Ink);
                    Dot(end, 4, Lime);
                    Dot(end, 2, Ink);
                }
                var e = Event.current;
                if (GUI.enabled && e.type == EventType.MouseDown && r.Contains(e.mousePosition))
                {
                    var p = yardage.Point(r, e.mousePosition);
                    if (p.z > 1)
                    {
                        aim = Mathf.Clamp(Mathf.RoundToInt(Mathf.Atan2(p.x, p.z) * Mathf.Rad2Deg), -8, 8);
                        Tee();
                    }
                    e.Use();
                }
            }
            else
            {
                text.fontSize = 11;
                foreach (var pin in model.pins)
                {
                    var centre = yardage.Plot(r, pin.Center);
                    float side = pin.x < 0 ? -1 : 1;
                    float x = Mathf.Clamp(centre.x + side * 36, r.x + 19, r.xMax - 19);
                    var tag = new Rect(x - 17, centre.y - 11, 34, 22);
                    Fill(new Rect(Mathf.Min(centre.x, x), centre.y - .5f, Mathf.Abs(x - centre.x), 1),
                         Color.white);
                    Dot(centre, pin == target ? 7 : 4, Ink);
                    Dot(centre, pin == target ? 5 : 3, Tint(pin.color));
                    if (Button(tag, pin.yd.ToString(), pin == target) ||
                        GUI.Button(new Rect(centre.x - 11, centre.y - 11, 22, 22), GUIContent.none,
                                   GUIStyle.none))
                        Select(pin);
                }
                text.fontSize = 13;
            }
            Dot(tee, 5, Ink);
            Dot(tee, 3.5f, Color.white);
            foreach (var mark in marks)
            {
                var spot = yardage.Plot(r, mark);
                if (!r.Contains(spot))
                    continue;
                Dot(spot, 4, Ink);
                Dot(spot, 3, Tint("#ff9c5d"));
            }
            if (flying)
            {
                var spot = yardage.Plot(r, ball.position);
                if (r.Contains(spot))
                {
                    Dot(spot, 5, Ink);
                    Dot(spot, 3.5f, Color.white);
                }
            }
        }

        float MapWidth(float width, float height) => mode == Mode.Pebble
                                                         ? Mathf.Min(width * .24f, (height - 90) / 2)
                                                         : Mathf.Min(width * .245f, (height - 76) * 5 / 9);

        // Set the viewport before rendering. OnGUI runs too late for a camera
        // switched in the same frame, leaving a blank strip under the map.
        void FitView()
        {
            if (display != null)
            {
                var box = Pixels(display.view);
                box.y = Screen.height - box.yMax;
                if (box.width > 0 && box.height > 0)
                    eye.pixelRect = box;
                return;
            }
            var safe = Screen.safeArea;
            float scale = Mathf.Min(safe.height / 440f, safe.width / 840f);
            if (scale <= 0)
                return;
            if (!inspecting)
                safe.width -= MapWidth(safe.width / scale, safe.height / scale) * scale;
            eye.pixelRect = safe;
        }

#if !UNITY_WEBGL || UNITY_EDITOR
        void OnGUI()
        {
            if (!eye || changingScene)
                return;
            if (display != null)
            {
                DisplayMap();
                return;
            }
            var safe = Screen.safeArea;
            float scale = Mathf.Min(safe.height / 440f, safe.width / 840f);
            if (scale <= 0)
                return;
            float width = safe.width / scale, height = safe.height / scale;
            float mapWidth = MapWidth(width, height);
            float mapHeight = mapWidth * 9 / 5;
            float view = width - mapWidth;
            GUI.matrix = Matrix4x4.TRS(new Vector3(safe.x, Screen.height - safe.yMax, 0), Quaternion.identity,
                                       new Vector3(scale, scale, 1));
            if (text == null)
            {
                text = new GUIStyle(GUI.skin.label) { alignment = TextAnchor.MiddleCenter, fontSize = 13,
                                                      wordWrap = false, fontStyle = FontStyle.Bold,
                                                      padding = new RectOffset() };
                small = new GUIStyle(text) { fontSize = 8 };
                small.normal.textColor = Lime;
            }
            if (GreenView(width))
            {
                GUI.matrix = Matrix4x4.identity;
                return;
            }
            bool modal = panel != Panel.None;
            if (!modal && !flying && mode != Mode.Pebble && Event.current.type == EventType.KeyDown &&
                Event.current.keyCode == KeyCode.Space)
            {
                StartCoroutine(Play());
                Event.current.Use();
            }
            GUI.enabled = !flying && !modal && pending == null;
            float navWidth = Mathf.Min(431, view - 232);
            float unit = navWidth / 431f;
            Fill(new Rect(10, 10, navWidth, 42), Ink, 12);
            text.fontSize = Mathf.Clamp(Mathf.FloorToInt(13 * unit), 10, 13);
            if (Button(new Rect(14, 14, 73 * unit, 34), "Range", mode == Mode.Range) && mode != Mode.Range)
                Switch(Mode.Range);
            if (Button(new Rect(14 + 74 * unit, 14, 124 * unit, 34), "Closest to Pin", mode == Mode.Pins) &&
                mode != Mode.Pins)
                Switch(Mode.Pins);
            if (Button(new Rect(14 + 199 * unit, 14, 118 * unit, 34), "Pebble Beach", mode == Mode.Pebble) &&
                mode != Mode.Pebble)
                Switch(Mode.Pebble);
            if (Button(new Rect(14 + 318 * unit, 14, 104 * unit, 34), "Tour Range"))
                StartCoroutine(EnterTour());
            text.fontSize = 13;
            text.normal.textColor = Color.white;
            if (mode == Mode.Pebble)
                CourseHUD(view, height, mapWidth);
            else
                PracticeHUD(view, height, mapWidth, mapHeight);
            GUI.enabled = true;
            if (modal && panel != Panel.None)
                Dialog(width, height);
            GUI.matrix = Matrix4x4.identity;
        }
#endif

        void PracticeHUD(float view, float height, float mapWidth, float mapHeight)
        {
            Map(new Rect(view, (height - mapHeight) / 2, mapWidth, mapHeight));
            text.normal.textColor = Color.white;
            if (!practice)
            {
                if (!flying)
                {
                    var pin = pinGround.At(target.x, target.z);
                    var pt = eye.WorldToViewportPoint(pin + Vector3.up * (GolfScale.PoleHeight / PebbleCourse.Yard));
                    float xTag = Mathf.Clamp(pt.x * view - 30, 5, view - 65);
                    var tag = new Rect(xTag, Mathf.Max(98, (1 - pt.y) * height - 22), 60, 21);
                    Fill(tag, Ink, 5);
                    Label(tag, $"{target.yd} yd", true);
                }
                float best = Best(target.yd);
                string mark = best < 0 ? "—" : $"{best:F1} ft";
                if (Button(new Rect(12, 61, 185, 34), $"{target.yd} yd    Best  {mark}   ▾"))
                    panel = Panel.Records;
            }
            float stats = view - 208;
            Fill(new Rect(stats, 12, 196, 48), Ink, 12);
            GUI.Label(new Rect(stats + 3, 18, 55, 12), "SHOTS", small);
            GUI.Label(new Rect(stats + 52, 18, 84, 12), practice ? "AVG CARRY" : "ON GREEN", small);
            GUI.Label(new Rect(stats + 3, 29, 55, 24), attempts.ToString(), text);
            string score = attempts == 0 ? "—"
                           : practice    ? $"{totalCarry / attempts:F1} yd"
                                         : $"{100f * hits / attempts:F0}%";
            GUI.Label(new Rect(stats + 52, 29, 84, 24), score, text);
            if (Button(new Rect(stats + 138, 20, 52, 32), "Reset"))
                ResetStats();
            if (!string.IsNullOrEmpty(result))
            {
                var banner = new Rect(view / 2 - 142, 106, 284, 36);
                Fill(banner, Ink, 12);
                GUI.Label(banner, result, text);
            }
            float x = (view - 470) / 2, y = height - 62;
            Fill(new Rect(x - 8, y - 8, 486, 58), Ink, 13);
            if (Button(new Rect(x, y, 78, 42), Shot.club + "  ▾"))
            {
                string club = Shot.club;
                do
                {
                    shotIndex = (shotIndex + 1) % model.shots.Length;
                } while (Shot.club == club && shotIndex != 0);
                shotIndex = Array.FindIndex(model.shots, s => s.club == Shot.club && s.power == 100);
                Tee();
            }
            Stepper(x + 82, y, "POWER", Shot.power + "%",
                    d =>
                    {
                        int i = shotIndex + d;
                        if (i >= 0 && i < model.shots.Length && model.shots[i].club == Shot.club)
                            shotIndex = i;
                    });
            Stepper(x + 218, y, "AIM", aim + "°", d => aim = Mathf.Clamp(aim + d, -8, 8));
            if (Button(new Rect(x + 358, y, 112, 42), flying ? "In flight" : "Hit shot", true))
                StartCoroutine(Play());
        }

        void Stepper(float x, float y, string name, string value, Action<int> change)
        {
            GUI.Label(new Rect(x + 34, y + 3, 64, 12), name, small);
            GUI.Label(new Rect(x + 34, y + 15, 64, 24), value, text);
            if (Button(new Rect(x, y, 38, 42), "−"))
            {
                change(-1);
                if (mode == Mode.Pebble)
                    Address();
                else
                    Tee();
            }
            if (Button(new Rect(x + 94, y, 38, 42), "+"))
            {
                change(1);
                if (mode == Mode.Pebble)
                    Address();
                else
                    Tee();
            }
        }
    }
}
