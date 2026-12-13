using System;
using UnityEngine;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        GUIStyle text;
        static readonly Color Ink = Tint("#102927");
        static readonly Color Lime = Tint("#c2fa76");

        static void Fill(Rect rect, Color color)
        {
            GUI.color = color;
            GUI.DrawTexture(rect, Texture2D.whiteTexture);
            GUI.color = Color.white;
        }

        bool Button(Rect rect, string title, bool accent = false)
        {
            Fill(rect, accent ? Lime : Ink);
            text.normal.textColor = accent ? Ink : Color.white;
            return GUI.Button(rect, title, text);
        }

        static Vector2 Plot(Rect r, Vector3 p) => new Vector2(
            r.x + (100 + p.x) * r.width / 200, r.y + (340 - p.z) * r.height / 360);

        void Map(Rect r)
        {
            GUI.DrawTexture(r, chart);
            if (!practice) foreach (var p in model.pins)
            {
                var center = Plot(r, p.Center);
                var frame = new Rect(center.x - 21, center.y - 18, 42, 36);
                Fill(frame, Tint(p.color));
                if (Button(new Rect(frame.x + 2, frame.y + 2, 38, 32), p.yd.ToString(), p == target))
                    Select(p);
            }
            var tee = Plot(r, Vector3.zero);
            Fill(new Rect(tee.x - 4, tee.y - 4, 8, 8), Color.white);
            foreach (var mark in marks)
            {
                var spot = Plot(r, mark);
                if (!r.Contains(spot)) continue;
                Fill(new Rect(spot.x - 4, spot.y - 4, 8, 8), Ink);
                Fill(new Rect(spot.x - 3, spot.y - 3, 6, 6), Color.white);
            }
        }

        void OnGUI()
        {
            if (!eye || target == null) return;
            var safe = Screen.safeArea;
            float scale = Mathf.Min(safe.height / 420f, safe.width / 790f);
            if (scale <= 0) return;
            float width = safe.width / scale, height = safe.height / scale;
            float mapWidth = Mathf.Min(width * .32f, height * 5 / 9);
            float mapHeight = mapWidth * 9 / 5;
            float view = width - mapWidth;
            eye.pixelRect = new Rect(safe.x, safe.y, view * scale, safe.height);
            GUI.matrix = Matrix4x4.TRS(new Vector3(safe.x, Screen.height - safe.yMax, 0),
                Quaternion.identity, new Vector3(scale, scale, 1));
            if (text == null)
                text = new GUIStyle(GUI.skin.label) { alignment = TextAnchor.MiddleCenter,
                    fontSize = 15, fontStyle = FontStyle.Bold };
            GUI.enabled = !flying;
            Map(new Rect(view, (height - mapHeight) / 2, mapWidth, mapHeight));
            if (Button(new Rect(10, 10, 205, 44),
                practice ? "Driving range   ▾" : $"Closest to pin   {target.yd} yd   ▾", true))
                SetMode(!practice);
            string stats = practice
                ? attempts > 0 ? $"{attempts}   Avg {totalCarry / attempts:F1} yd" : "0 shots"
                : $"{hits}/{attempts} on green";
            if (Button(new Rect(view - 235, 10, 225, 44), stats + "    Reset")) ResetStats();
            if (!string.IsNullOrEmpty(result))
            {
                var banner = new Rect(view / 2 - 142, 62, 284, 40);
                Fill(banner, Ink);
                GUI.Label(banner, result, text);
            }
            float x = (view - 528) / 2, y = height - 62;
            if (Button(new Rect(x, y, 98, 48), Shot.club))
            {
                string club = Shot.club;
                do { shotIndex = (shotIndex + 1) % model.shots.Length; }
                while (Shot.club == club && shotIndex != 0);
                shotIndex = Array.FindIndex(model.shots, s => s.club == Shot.club && s.power == 100);
                Tee();
            }
            Stepper(x + 104, y, Shot.power + "%", d =>
            {
                int i = shotIndex + d;
                if (i >= 0 && i < model.shots.Length && model.shots[i].club == Shot.club) shotIndex = i;
            });
            Stepper(x + 262, y, aim + "°", d => aim = Mathf.Clamp(aim + d, -8, 8));
            if (Button(new Rect(x + 420, y, 108, 48), flying ? "In flight" : "Hit shot", true))
                StartCoroutine(Play());
            GUI.enabled = true;
            GUI.matrix = Matrix4x4.identity;
        }

        void Stepper(float x, float y, string value, Action<int> change)
        {
            Fill(new Rect(x, y, 152, 48), Ink);
            GUI.Label(new Rect(x + 44, y, 64, 48), value, text);
            if (Button(new Rect(x, y, 44, 48), "−")) { change(-1); Tee(); }
            if (Button(new Rect(x + 108, y, 44, 48), "+")) { change(1); Tee(); }
        }
    }
}
