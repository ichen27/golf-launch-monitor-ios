using System;
using System.Collections.Generic;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        static Color Hex(string value) => ColorUtility.TryParseHtmlString("#" + value, out var c) ? c
                                                                                                  : Color.white;
        static readonly Color Navy = Hex("06182BF4"), Jade = Hex("00B87D"), Ice = Hex("ADCDDC"),
                              Mint = Hex("51F1B6"), Paper = Hex("F5FBFF"), Stroke = Hex("DBF2FFD9");
        readonly Dictionary<int, Texture2D> shells = new();
        GUIStyle label;
        Rect frame;
        float scale;

        void LateUpdate()
        {
            scale = Mathf.Min(Screen.width / W, Screen.height / H);
            frame =
                new Rect((Screen.width - W * scale) / 2, (Screen.height - H * scale) / 2, W * scale, H * scale);
            eye.pixelRect = frame;
            eye.aspect = W / H;
            MoveView();
            UpdateCloseGrass();
            overview.Update(transform, 0, new Vector3(-12, 0, 148), Vector3.forward, 336);
        }

        void Box(Rect r, Color c, float radius = 0) => GUI.DrawTexture(r, Texture2D.whiteTexture,
                                                                       ScaleMode.StretchToFill, true, 0, c, 0,
                                                                       radius);

        // Small cached alpha masks give the score strips their sloped ends and rounded corners.
        void Strip(Rect r, Color color)
        {
            int w = (int)r.width, h = (int)r.height, key = w * 2048 + h;
            if (!shells.TryGetValue(key, out var mask))
            {
                mask = Keep(new Texture2D(w, h, TextureFormat.RGBA32, false));
                mask.wrapMode = TextureWrapMode.Clamp;
                var pixels = new Color32[w * h];
                float bevel = h * .24f, corner = Mathf.Min(12, h * .21f);
                for (int y = 0; y < h; y++)
                    for (int x = 0; x < w; x++)
                    {
                        float u = Mathf.Abs(x + .5f - w / 2f - .24f * (y + .5f - h / 2f)) - (w - bevel) * .5f +
                                  corner;
                        float v = Mathf.Abs(y + .5f - h / 2f) - h / 2f + corner;
                        float a = Mathf.Max(u, 0), b = Mathf.Max(v, 0);
                        float d = Mathf.Sqrt(a * a + b * b) + Mathf.Min(Mathf.Max(u, v), 0) - corner;
                        pixels[y * w + x] = new Color32(255, 255, 255, (byte)(255 * Mathf.Clamp01(.5f - d)));
                    }
                mask.SetPixels32(pixels);
                mask.Apply(false, true);
                shells[key] = mask;
            }
            GUI.DrawTexture(r, mask, ScaleMode.StretchToFill, true, 0, color, 0, 0);
        }

        void Text(Rect r, string s, int size, Color color, bool italic = false,
                  TextAnchor align = TextAnchor.MiddleCenter)
        {
            label.fontStyle = italic ? FontStyle.BoldAndItalic : FontStyle.Bold;
            label.fontSize = size;
            label.normal.textColor = color;
            label.alignment = align;
            GUI.Label(r, s, label);
        }

        bool Click(Rect r, string caption, string hint, int size = 22, bool accent = false, bool italic = true)
        {
            bool hover = r.Contains(Event.current.mousePosition) && GUI.enabled;
            if (hover)
                Box(r, new Color(.52f, .94f, 1, .14f), 8);
            if (caption != "")
                Text(r, caption, size, accent ? Mint : Paper, italic);
            return GUI.Button(r, new GUIContent("", hint), GUIStyle.none);
        }

        void Dash(Vector2 a, Vector2 b, Color color, float width = 2)
        {
            var before = GUI.matrix;
            GUI.matrix = before * Matrix4x4.TRS(
                                      new Vector3(a.x, a.y, 0),
                                      Quaternion.Euler(0, 0, Mathf.Atan2(b.y - a.y, b.x - a.x) * Mathf.Rad2Deg),
                                      Vector3.one);
            Box(new Rect(0, -width / 2, (b - a).magnitude, width), color);
            GUI.matrix = before;
        }
        void Dot(Vector2 p, float radius,
                 Color c) => Box(new Rect(p.x - radius, p.y - radius, 2 * radius, 2 * radius), c, radius);
        void Toggle(Menu next) => menu = menu == next ? Menu.None : next;
        string Wind => Winds[wind] == 0 ? "CALM" : $"{(Winds[wind]>0?"→":"←")} {Math.Abs(Winds[wind])} MPH";
        string ClubName(int i) => bag[i].name.Replace(" iron", "i").Replace(" wood", "W").ToUpperInvariant();

        void OnGUI()
        {
            if (!eye || scale <= 0 || hideHud)
                return;
            if (label == null)
                label = new GUIStyle(GUI.skin.label) { padding = new RectOffset(), wordWrap = false };
            GUI.matrix = Matrix4x4.TRS(new Vector3(frame.x, frame.y, 0), Quaternion.identity,
                                       new Vector3(scale, scale, 1));
            GUI.color = Color.white;
            if (frame.y > 0)
            {
                float gap = frame.y / scale + 1;
                Box(new Rect(0, -gap, W, gap), Color.black);
                Box(new Rect(0, H, W, gap), Color.black);
            }
            if (frame.x > 0)
            {
                float gap = frame.x / scale + 1;
                Box(new Rect(-gap, 0, gap, H), Color.black);
                Box(new Rect(W, 0, gap, H), Color.black);
            }
            if (inspecting)
            {
                Box(new Rect(32, 34, 528, 56), Navy, 10);
                Text(new Rect(53, 34, 490, 56),
                     $"{Pin.yards} YD     /     G   Return to tee       H   Hide       Space   Hit", 18, Paper);
                GUI.matrix = Matrix4x4.identity;
                return;
            }
            bool open = menu != Menu.None;
            GUI.enabled = !live && !open;
            Header();
            if (ReturnToGame != null && !live)
            {
                Strip(new Rect(548, 25, 246, 67), Navy);
                if (Click(new Rect(558, 29, 226, 58), "BACK TO GOLF", "Return to your previous game", 21))
                    ReturnToGame();
            }
            MiniMap();
            if (!approach)
                Targets();
            if (live)
            {
                GUI.enabled = true;
                Strip(new Rect(32, 834, 421, 67), Navy);
                Text(new Rect(54, 839, 172, 56), $"{distance:F0} YD", 28, Paper, true);
                Text(new Rect(222, 839, 205, 56),
                     altitude < .2f && distance > 5 ? "LANDING" : $"{altitude:F0} FT  ALT", 21, Mint, true);
            }
            else
            {
                Dock();
                Stats();
            }
            GUI.enabled = true;
            if (open && menu != Menu.None)
                Popover();
            else if (!live && !string.IsNullOrWhiteSpace(GUI.tooltip))
            {
                var e = Event.current.mousePosition;
                float w = Mathf.Max(155, GUI.tooltip.Length * 9.3f + 26);
                Rect r =
                    new Rect(Mathf.Clamp(e.x - w / 2, 16, W - w - 16), e.y < 160 ? e.y + 42 : e.y - 60, w, 38);
                Box(r, Navy, 7);
                Text(r, GUI.tooltip, 16, Paper);
            }
            GUI.matrix = Matrix4x4.identity;
        }

        void Header()
        {
            Strip(new Rect(20, 23, 515, 71), Stroke);
            Strip(new Rect(22, 25, 511, 67), Navy);
            Text(new Rect(39, 25, 140, 66), "RANGE", 32, Paper, true);
            Dash(new Vector2(193, 38), new Vector2(180, 80), Jade, 4);
            if (Click(new Rect(196, 29, 179, 58), $"{Pin.yards} YD  ▾", "Choose a practice green  ·  1–5", 25))
                Toggle(Menu.Target);
            Dash(new Vector2(388, 38), new Vector2(375, 80), Ice, 2);
            if (Click(new Rect(393, 29, 118, 58), Wind, "Cycle crosswind", 19, true))
                wind = (wind + 1) % Winds.Length;
            if (!live)
            {
                Strip(new Rect(24, 104, 354, 43), Navy);
                if (Click(new Rect(34, 105, 140, 40), follow ? "FOLLOW  ON" : "FOLLOW  OFF",
                          "Follow the shot from launch  ·  V", 15, false, false))
                    follow = !follow;
                if (Click(new Rect(176, 105, 80, 40), "HELP", "Keyboard & controls", 15, true, false))
                    Toggle(Menu.Tips);
                if (Click(new Rect(257, 105, 108, 40), surveying ? "TEE" : "SCOUT",
                          "Raise or lower camera  ·  Tab", 15, true, false))
                    surveying = !surveying;
                if (muted && !testing)
                    Text(new Rect(384, 105, 115, 40), "MUTED", 15, Navy, true);
            }
        }

        void Targets()
        {
            for (int i = 0; i < greens.Length; i++)
            {
                var g = greens[i];
                var at = Project(PinAt(g));
                var top = Project(PinAt(g) + Vector3.up * (GolfScale.PoleHeight / PebbleCourse.Yard));
                var pick = new Rect(at.x - 36, top.y - 15, 72, at.y - top.y + 30);
                if (live)
                    continue;
                bool hover = pick.Contains(Event.current.mousePosition) && GUI.enabled;
                if (hover || i == target)
                {
                    var tag = new Rect(at.x - 43, top.y - 36, 86, 29);
                    Box(tag, Navy, 7);
                    Text(tag, $"{g.yards} yd", 16, i == target ? Mint : Paper);
                }
                if (GUI.Button(pick, GUIContent.none, GUIStyle.none))
                    Choose(i);
            }
            if (live)
                return;
            if (Mathf.Abs(offset) > .01f)
            {
                float a = Aim * Mathf.Deg2Rad;
                var point = new Vector3(Mathf.Sin(a), 0, Mathf.Cos(a)) * Pin.yards;
                point.y = Ground(point.x, point.z);
                var p = Project(point);
                Box(new Rect(p.x - 16, p.y - 1, 32, 2), Paper);
                Box(new Rect(p.x - 1, p.y - 16, 2, 32), Paper);
                Dot(p, 4, Jade);
            }
            var evt = Event.current;
            if (GUI.enabled && evt.type == EventType.MouseDrag && evt.button == 1)
            {
                Adjust(evt.delta.x * .036f);
                evt.Use();
            }
            if (GUI.enabled && evt.type == EventType.MouseDown && evt.button == 0 &&
                new Rect(100, 219, 1350, 505).Contains(evt.mousePosition))
            {
                float lo = -20, hi = 20;
                for (int i = 0; i < 14; i++)
                {
                    float a = (lo + hi) * .5f * Mathf.Deg2Rad;
                    var aimPoint = new Vector3(Mathf.Sin(a), 0, Mathf.Cos(a)) * Pin.yards;
                    aimPoint.y = Ground(aimPoint.x, aimPoint.z);
                    var screen = Project(aimPoint);
                    if (screen.x < evt.mousePosition.x)
                        lo = (lo + hi) * .5f;
                    else
                        hi = (lo + hi) * .5f;
                }
                offset = (hi + lo) * .5f - Pin.Bearing;
                evt.Use();
            }
        }

        void MiniMap()
        {
            if (!overview.Ready)
                return;
            var map = new Rect(W - 212, 34, 178, 356);
            Box(new Rect(map.x - 3, map.y - 3, map.width + 6, map.height + 6), Stroke, 15);
            GUI.DrawTexture(map, overview.Image, ScaleMode.StretchToFill, true, 0, Color.white, 0, 13);
            Vector2 Plot(Vector2 p) => overview.Plot(map, new Vector3(p.x, 0, p.y));
            var origin = Plot(Vector2.zero);
            float a = Aim * Mathf.Deg2Rad;
            var end = Plot(new Vector2(Mathf.Sin(a), Mathf.Cos(a)) * Pin.yards);
            for (float i = 0; i < (end - origin).magnitude; i += 7)
                Dot(origin + (end - origin).normalized * i, 1.25f, new Color(1, 1, 1, .85f));
            for (int i = 0; i < greens.Length; i++)
            {
                var pin = Plot(greens[i].pos);
                Dot(pin, i == target ? 8 : 4.5f, Navy);
                Dot(pin, i == target ? 5.5f : 3.3f, i == target ? Hex("FF642C") : Paper);
                var tag = new Rect(pin.x + (greens[i].pos.x < 0 ? 12 : -52), pin.y - 11, 40, 22);
                Box(tag, i == target ? Mint : Navy, 6);
                Text(tag, greens[i].yards.ToString(), 16, i == target ? Navy : Paper);
                if (GUI.Button(tag, GUIContent.none, GUIStyle.none) ||
                    GUI.Button(new Rect(pin.x - 11, pin.y - 13, 22, 26), GUIContent.none, GUIStyle.none))
                    Choose(i);
            }
            for (int i = Mathf.Max(0, shots.Count - 40); i < shots.Count; i++)
            {
                var point = Plot(shots[i].landing);
                if (!map.Contains(point))
                    continue;
                Dot(point, 3.8f, Navy);
                Dot(point, 2.6f, Mint);
            }
            Dot(origin, 6, Navy);
            Dot(origin, 4, Paper);
            if (live)
            {
                var point = Plot(new Vector2(current.x, current.z));
                if (map.Contains(point))
                {
                    Dot(point, 6, Navy);
                    Dot(point, 4, Color.yellow);
                }
            }
            var e = Event.current;
            if (GUI.enabled && e.type == EventType.MouseDown && map.Contains(e.mousePosition))
            {
                foreach (var green in greens)
                    if ((e.mousePosition - Plot(green.pos)).sqrMagnitude < 13 * 13)
                        return;
                var d = e.mousePosition - origin;
                if (d.y < -2)
                    offset = Mathf.Clamp(Mathf.Atan2(d.x, -d.y) * Mathf.Rad2Deg, -20, 20) - Pin.Bearing;
                e.Use();
            }
        }

        void Dock()
        {
            const float x = 822, y = 830;
            Strip(new Rect(x, y, 822, 77), Stroke);
            Strip(new Rect(x + 2, y + 2, 818, 73), Navy);
            Strip(new Rect(x + 661, y + 2, 159, 73), Jade);
            if (Click(new Rect(x + 20, y + 10, 125, 57), ClubName(club) + "  ▾", "Choose club  ·  C", 25))
                Toggle(Menu.Club);
            void Adjuster(int start, string title, string value, string help, Action<int> change)
            {
                var l = x + start;
                if (Click(new Rect(l, y + 11, 43, 55), "−", help, 28))
                    change(-1);
                if (Click(new Rect(l + 131, y + 11, 43, 55), "+", help, 26))
                    change(1);
                Text(new Rect(l + 41, y + 10, 92, 20), title, 13, Ice);
                Text(new Rect(l + 39, y + 27, 96, 40), value, 23, Paper, true);
            }
            Adjuster(154, "POWER", power + "%", "Change power  ·  ↑ ↓", d => ChangePower(d * 5));
            Adjuster(339, "AIM", Math.Abs(offset) < .01f ? "0°" : $"{offset:+0.0;-0.0}°",
                     "Aim relative to flag  ·  ← →", d => Adjust(d * .5f));
            if (Click(new Rect(x + 520, y + 10, 135, 57), Shapes[shape] + "  ▾", "Shape the shot  ·  S", 20))
                Toggle(Menu.Shape);
            if (Click(new Rect(x + 674, y + 6, 128, 65), "HIT", "Hit shot  ·  Space", 30))
                Hit();
        }

        void Stats()
        {
            if (last == null)
            {
                Strip(new Rect(24, 853, 256, 49), Navy);
                Text(new Rect(38, 854, 226, 45), "0 SHOTS    /    PRACTICE", 16, Paper, true);
                return;
            }
            Strip(new Rect(22, 826, 708, 83), Navy);
            void Stat(float x, float w, string title, string value, Color color)
            {
                Text(new Rect(x, 838, w, 19), title, 13, Ice);
                Text(new Rect(x, 858, w, 36), value, 22, color, true);
            }
            Stat(44, 82, "SHOTS", shots.Count.ToString(), Paper);
            Stat(128, 124, "CARRY", $"{last.carry:F1} yd", Paper);
            Stat(255, 120, "TOTAL", $"{last.total:F1} yd", Paper);
            Stat(380, 120, "AVERAGE", $"{average:F1} yd", Paper);
            Stat(512, 176, $"TO {greens[last.target].yards} YD PIN", $"{last.miss*3:F1} ft",
                 last.hit ? Mint : Paper);
            Strip(new Rect(25, 773, 258, 43), Navy);
            Strip(new Rect(290, 773, 266, 43), Navy);
            string lie = last.flight.lie.ToUpperInvariant();
            Text(new Rect(307, 774, 231, 40), $"{lie}    /    {last.flight.peak/PebbleCourse.Foot:F0} FT PEAK",
                 15, Paper, true);
            if (Click(new Rect(35, 774, 126, 40), "REPLAY", "Watch last shot  ·  R", 16, true, false))
                Hit(true);
            if (Click(new Rect(165, 774, 103, 40), "RESET", "Clear this run", 16, false, false))
                menu = Menu.Reset;
        }

        void Popover()
        {
            Box(new Rect(0, 0, W, H), new Color(.01f, .045f, .09f, .46f));
            bool more = menu == Menu.Tips || menu == Menu.Club;
            float width = more ? 650 : 456, height = menu == Menu.Reset ? 218 : menu == Menu.Shape ? 302 : 490;
            float x = (W - width) / 2, y = (H - height) / 2;
            Box(new Rect(x, y, width, height), Navy, 19);
            string title = menu switch { Menu.Target => "Choose a green", Menu.Club => "Select club",
                                         Menu.Shape => "Shot shape", Menu.Reset => "Clear this practice run?",
                                         _ => "Practice controls" };
            Text(new Rect(x + 30, y + 13, width - 95, 60), title, 29, Paper, true, TextAnchor.MiddleLeft);
            if (Click(new Rect(x + width - 68, y + 12, 54, 54), "×", "Close", 35))
            {
                menu = Menu.None;
                return;
            }
            Box(new Rect(x + 28, y + 80, width - 56, 1), Ice);
            bool Row(float left, float top, float w, string name, bool chosen = false)
            {
                var box = new Rect(x + left, y + top, w, 56);
                Box(box, chosen ? Jade : Hex("18364D"), 9);
                return Click(box, name, "", 21);
            }
            if (menu == Menu.Target)
            {
                for (int i = 0; i < greens.Length; i++)
                {
                    string record = best[i] > 0 ? $"    •    Best {best[i]*3:F1} ft" : "";
                    if (Row(27, 100 + i * 71, width - 54, $"{greens[i].yards} yd" + record, target == i))
                    {
                        Choose(i);
                        return;
                    }
                }
            }
            else if (menu == Menu.Club)
            {
                for (int i = 0; i < bag.Length; i++)
                {
                    float stock = presets.First(s => s.club == bag[i].name && s.power == 100).carry;
                    if (Row(26 + i % 3 * 201, 101 + i / 3 * 72, 194, $"{ClubName(i)}   {stock:F0} yd",
                            i == club))
                    {
                        ChangeClub(i);
                        return;
                    }
                }
            }
            else if (menu == Menu.Shape)
            {
                for (int i = 0; i < Shapes.Length; i++)
                    if (Row(26, 98 + i * 65, width - 52, Shapes[i], shape == i))
                    {
                        shape = i;
                        menu = Menu.None;
                        return;
                    }
            }
            else if (menu == Menu.Reset)
            {
                if (Row(26, 119, 190, "Cancel"))
                    menu = Menu.None;
                if (Row(230, 119, 200, "Reset", true))
                    ResetRun();
            }
            else
            {
                string[] help = { "1–5     Choose a green and load a suggested club",
                                  "C     Cycle clubs       ↑ ↓     Power       ← →     Fine aim",
                                  "S     Shape       M     Sound       H     HUD       G     Green view",
                                  "Space     Hit       R     Replay       V     Follow      Tab     Scout",
                                  "Click a flag to target it. Right-drag or click turf to aim.",
                                  "Select the wind indicator to change the crosswind.",
                                  "Carry and pin distance use first contact. Total includes roll." };
                for (int i = 0; i < help.Length; i++)
                    Text(new Rect(x + 32, y + 99 + i * 49, width - 55, 45), help[i], 18, i < 4 ? Paper : Ice,
                         false, TextAnchor.MiddleLeft);
            }
            var e = Event.current;
            if (e.type == EventType.MouseDown && !new Rect(x, y, width, height).Contains(e.mousePosition))
            {
                menu = Menu.None;
                e.Use();
            }
        }
    }
}
