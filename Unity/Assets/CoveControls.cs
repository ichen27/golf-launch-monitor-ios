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

        static Vector2 Plot(Rect r, Vector3 p) => new Vector2(r.x + (100 + p.x) * r.width / 200,
                                                              r.y + (340 - p.z) * r.height / 360);

        void Map(Rect r)
        {
            Fill(new Rect(r.x, 0, r.width, Screen.height / GUI.matrix.m11), Ink);
            GUI.DrawTexture(r, chart);
            if (!practice)
                foreach (var p in model.pins)
                {
                    var center = Plot(r, p.Center);
                    // Leave the landing mark visible at the exact centre of the green.
                    float offset = p.x > 0 ? -40 : 40;
                    var frame = new Rect(center.x + offset - 17, center.y - 13, 34, 26);
                    Fill(frame, Tint(p.color), 10);
                    if (Button(new Rect(frame.x + 2, frame.y + 2, 30, 22), p.yd.ToString(), p == target) ||
                        GUI.Button(new Rect(center.x - 14, center.y - 13, 28, 26), GUIContent.none,
                                   GUIStyle.none))
                        Select(p);
                }
            var tee = Plot(r, Vector3.zero);
            Fill(new Rect(tee.x - 4, tee.y - 4, 8, 8), Color.white, 4);
            foreach (var mark in marks)
            {
                var spot = Plot(r, mark);
                if (!r.Contains(spot))
                    continue;
                Fill(new Rect(spot.x - 4, spot.y - 4, 8, 8), Ink, 4);
                Fill(new Rect(spot.x - 3, spot.y - 3, 6, 6), Tint("#ff9c5d"), 3);
            }
        }

        float MapWidth(float width, float height) => mode == Mode.Pebble
                                                         ? Mathf.Min(width * .24f, (height - 90) / 2)
                                                         : Mathf.Min(width * .32f, height * 5 / 9);

        // Set the viewport before rendering. OnGUI runs too late for a camera
        // switched in the same frame, leaving a blank strip under the map.
        void FitView()
        {
            var safe = Screen.safeArea;
            float scale = Mathf.Min(safe.height / 440f, safe.width / 840f);
            if (scale <= 0)
                return;
            if (!inspecting)
                safe.width -= MapWidth(safe.width / scale, safe.height / scale) * scale;
            eye.pixelRect = safe;
        }

        void OnGUI()
        {
            if (!eye || changingScene)
                return;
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

        void PracticeHUD(float view, float height, float mapWidth, float mapHeight)
        {
            Map(new Rect(view, (height - mapHeight) / 2, mapWidth, mapHeight));
            if (!practice)
            {
                if (!flying)
                {
                    var pin = pinGround.At(target.x, target.z);
                    var pt = eye.WorldToViewportPoint(pin + Vector3.up * 4.5f);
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
