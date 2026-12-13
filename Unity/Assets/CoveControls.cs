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

        static Vector2 Plot(Rect r, Vector3 p) => new Vector2(
            r.x + (100 + p.x) * r.width / 200, r.y + (340 - p.z) * r.height / 360);

        void Map(Rect r)
        {
            Fill(new Rect(r.x, 0, r.width, Screen.height / GUI.matrix.m11), Ink);
            GUI.DrawTexture(r, chart);
            if (!practice) foreach (var p in model.pins)
            {
                var center = Plot(r, p.Center);
                var frame = new Rect(center.x - 17, center.y - 13, 34, 26);
                Fill(frame, Tint(p.color), 10);
                if (Button(new Rect(frame.x + 2, frame.y + 2, 30, 22), p.yd.ToString(), p == target))
                    Select(p);
            }
            var tee = Plot(r, Vector3.zero);
            Fill(new Rect(tee.x - 4, tee.y - 4, 8, 8), Color.white, 4);
            foreach (var mark in marks)
            {
                var spot = Plot(r, mark);
                if (!r.Contains(spot)) continue;
                Fill(new Rect(spot.x - 4, spot.y - 4, 8, 8), Ink, 4);
                Fill(new Rect(spot.x - 3, spot.y - 3, 6, 6), Tint("#ff9c5d"), 3);
            }
        }

        void OnGUI()
        {
            if (!eye || target == null) return;
            var safe = Screen.safeArea;
            float scale = Mathf.Min(safe.height / 440f, safe.width / 840f);
            if (scale <= 0) return;
            float width = safe.width / scale, height = safe.height / scale;
            float mapWidth = Mathf.Min(width * .32f, height * 5 / 9);
            float mapHeight = mapWidth * 9 / 5;
            float view = width - mapWidth;
            eye.pixelRect = new Rect(safe.x, safe.y, view * scale, safe.height);
            GUI.matrix = Matrix4x4.TRS(new Vector3(safe.x, Screen.height - safe.yMax, 0),
                Quaternion.identity, new Vector3(scale, scale, 1));
            if (text == null)
            {
                text = new GUIStyle(GUI.skin.label) { alignment = TextAnchor.MiddleCenter,
                    fontSize = 13, wordWrap = false, fontStyle = FontStyle.Bold, padding = new RectOffset() };
                small = new GUIStyle(text) { fontSize = 8 };
                small.normal.textColor = Lime;
            }
            GUI.enabled = !flying;
            Map(new Rect(view, (height - mapHeight) / 2, mapWidth, mapHeight));
            var mode = new Rect(12, 12, 169, 48);
            Fill(mode, Ink, 12);
            GUI.Label(new Rect(mode.x, 18, mode.width, 12),
                practice ? "SWINGSCOPE    /    PRACTICE" : "SWINGSCOPE    /    CLOSEST TO PIN", small);
            text.normal.textColor = Color.white;
            GUI.Label(new Rect(mode.x, 29, mode.width, 24),
                practice ? "Driving range   ▾" : $"Pin   ·   {target.yd} yd   ▾", text);
            if (GUI.Button(mode, GUIContent.none, GUIStyle.none)) SetMode(!practice);

            float stats = view - 208;
            Fill(new Rect(stats, 12, 196, 48), Ink, 12);
            GUI.Label(new Rect(stats + 3, 18, 55, 12), "SHOTS", small);
            GUI.Label(new Rect(stats + 52, 18, 84, 12), practice ? "AVG CARRY" : "ON GREEN", small);
            GUI.Label(new Rect(stats + 3, 29, 55, 24), attempts.ToString(), text);
            string score = attempts == 0 ? "—" : practice ?
                $"{totalCarry / attempts:F1} yd" : $"{100f * hits / attempts:F0}%";
            GUI.Label(new Rect(stats + 52, 29, 84, 24), score, text);
            if (Button(new Rect(stats + 138, 20, 52, 32), "Reset")) ResetStats();
            if (!string.IsNullOrEmpty(result))
            {
                var banner = new Rect(view / 2 - 142, 69, 284, 36);
                Fill(banner, Ink, 12);
                GUI.Label(banner, result, text);
            }
            float x = (view - 470) / 2, y = height - 62;
            Fill(new Rect(x - 8, y - 8, 486, 58), Ink, 13);
            if (Button(new Rect(x, y, 78, 42), Shot.club + "  ▾"))
            {
                string club = Shot.club;
                do { shotIndex = (shotIndex + 1) % model.shots.Length; }
                while (Shot.club == club && shotIndex != 0);
                shotIndex = Array.FindIndex(model.shots, s => s.club == Shot.club && s.power == 100);
                Tee();
            }
            Stepper(x + 82, y, "POWER", Shot.power + "%", d =>
            {
                int i = shotIndex + d;
                if (i >= 0 && i < model.shots.Length && model.shots[i].club == Shot.club) shotIndex = i;
            });
            Stepper(x + 218, y, "AIM", aim + "°", d => aim = Mathf.Clamp(aim + d, -8, 8));
            if (Button(new Rect(x + 358, y, 112, 42), flying ? "In flight" : "Hit shot", true))
                StartCoroutine(Play());
            GUI.enabled = true;
            GUI.matrix = Matrix4x4.identity;
        }

        void Stepper(float x, float y, string name, string value, Action<int> change)
        {
            GUI.Label(new Rect(x + 34, y + 3, 64, 12), name, small);
            GUI.Label(new Rect(x + 34, y + 15, 64, 24), value, text);
            if (Button(new Rect(x, y, 38, 42), "−")) { change(-1); Tee(); }
            if (Button(new Rect(x + 94, y, 38, 42), "+")) { change(1); Tee(); }
        }
    }
}
