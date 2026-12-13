using System;
using System.Linq;
using System.Collections.Generic;
using UnityEngine;
using static SwingScope.PebbleCourse;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        readonly string[] values = { "78", "31", "0", "9100", "0" };
        readonly string[] fields = { "Ball speed · mph", "Launch · °", "Direction · °", "Spin · rpm",
                                     "Spin axis · °" };
        string warning = "";
        List<string[]> readings;
        int readingIndex;
        void ChooseReading(int i)
        {
            readingIndex = (i + readings.Count) % readings.Count;
            Array.Copy(readings[readingIndex], values, 5);
            warning = "";
        }
        int windSpeed, windAngle;
        int Relative => round.scores.Select((score, i) => score == 0 ? 0 : score - coast.holes[i].par).Sum();
        string Score => Relative == 0 ? "E" : Relative.ToString("+0;-0");
        void Label(Rect rect, string label, bool accent = false)
        {
            text.normal.textColor = accent ? Lime : Color.white;
            GUI.Label(rect, label, text);
        }
        static void Dot(Vector2 p, float r, Color color) => Fill(new Rect(p.x - r, p.y - r, 2 * r, 2 * r),
                                                                 color, r);

        void PebbleMap(Rect r)
        {
            int index = round.number;
            GUI.DrawTextureWithTexCoords(r, charts,
                                         new Rect(index % 6 / 6f, (2 - index / 6) / 3f, 1 / 6f, 1 / 3f));
            var forward = Hole.Direction;
            var right = Right(forward);
            var center = (Hole.Tee + Hole.Pin) * .5f;
            float units = Hole.MapSize / r.height;
            Vector2 PlotPoint(Vector2 point)
            {
                var d = point - center;
                return r.center + new Vector2(Vector2.Dot(d, right), -Vector2.Dot(d, forward)) / units;
            }
            var a = PlotPoint(round.pos);
            var b = PlotPoint(round.pos + heading * aimDistance);
            var pin = PlotPoint(Hole.Pin);
            if (pending == null)
            {
                for (float x = 0; x < (b - a).magnitude; x += 6)
                {
                    var dot = a + (b - a).normalized * x;
                    if (r.Contains(dot))
                        Dot(dot, 1, Color.white);
                }
                if (r.Contains(b))
                    Dot(b, 3, Lime);
            }
            else
            {
                int limit = flying ? Mathf.Min(trace.positionCount, pending.path.Count) : pending.path.Count;
                for (int i = 0; i < limit; i += 2)
                {
                    var v = pending.path[i];
                    var pt = PlotPoint(new Vector2(v.x, -v.z));
                    if (r.Contains(pt))
                        Dot(pt, 1.15f, Lime);
                }
                var stop = PlotPoint(pending.end);
                if (!flying && r.Contains(stop))
                    Dot(stop, 4, Color.white);
            }
            Dot(pin, 6, Ink);
            Dot(pin, 4, Tint("#ff7555"));
            if (r.Contains(a))
            {
                Dot(a, 6, Ink);
                Dot(a, 4, Color.white);
            }
            var e = Event.current;
            if (GUI.enabled && e.type == EventType.MouseDown && r.Contains(e.mousePosition))
            {
                var p = (e.mousePosition - r.center) * units;
                var aimPoint =
                    (e.mousePosition - pin).magnitude < 8 ? Hole.Pin : center + right * p.x - forward * p.y;
                if (Vector2.Distance(aimPoint, round.pos) > 1)
                {
                    heading = (aimPoint - round.pos).normalized;
                    aimDistance = (aimPoint - round.pos).magnitude;
                    Address();
                }
                e.Use();
            }
        }

        void CourseHUD(float view, float h, float w)
        {
            var entry = new Rect(view, 0, w, h);
            Fill(entry, Ink);
            Label(new Rect(view, 4, w, 34), $"HOLE  {round.number+1:00}     /     PAR  {Hole.par}", true);
            var map = new Rect(view, (h - w * 2) / 2, w, w * 2);
            PebbleMap(map);
            Label(new Rect(view, h - 41, w, 34), $"Aim    {aimDistance/Yard:F0} yd");
            if (Button(new Rect(view - 136, 12, 124, 38), $"Scorecard    {Score}"))
                panel = Panel.Scores;
            if (Button(new Rect(view - 218, 12, 78, 38),
                       wind.magnitude < .1f ? "Calm" : $"{wind.magnitude:F0} mph"))
            {
                windSpeed = Mathf.RoundToInt(wind.magnitude);
                windAngle = windSpeed == 0 ? 0 : Mathf.RoundToInt(Vector2.SignedAngle(heading, wind));
                panel = Panel.Wind;
            }
            float feet = (coast.Elevation(Hole.Pin) - coast.Elevation(round.pos)) / Foot;
            Fill(new Rect(10, 60, 158, 63), Ink, 11);
            Label(new Rect(10, 63, 158, 28),
                  $"{(Hole.Pin-round.pos).magnitude/Yard:F0} yd    {feet:+0;-0;0} ft");
            Label(new Rect(10, 89, 158, 26), $"Shot {round.strokes+1}   ·   {coast.Surface(round.pos)}", true);
            if (Button(new Rect(10, 130, 74, 29), aerial ? "Tee view" : "Aerial"))
            {
                aerial = !aerial;
                Address();
            }
            if (Button(new Rect(88, 130, 80, 29), daylight ? "Sunset" : "Daylight"))
            {
                daylight = !daylight;
                Shader.SetGlobalFloat("_Golden", daylight ? 0 : 1);
            }
            if (flying)
                return;
            var key = Event.current;
            if (key.type == EventType.KeyDown && panel == Panel.None)
            {
                if (key.keyCode == KeyCode.Space)
                {
                    if (pending != null)
                        Accept();
                    else
                        StartCoroutine(WatchShot(Preset(club, power)));
                    key.Use();
                    return;
                }
                if (key.keyCode == KeyCode.R && pending != null)
                {
                    StartCoroutine(WatchShot(pending));
                    key.Use();
                    return;
                }
                if (pending == null && (key.keyCode == KeyCode.LeftArrow || key.keyCode == KeyCode.RightArrow))
                {
                    heading = Turn(heading, key.keyCode == KeyCode.LeftArrow ? -.5f : .5f);
                    Address();
                    key.Use();
                }
                if (pending == null && key.keyCode == KeyCode.V)
                {
                    aerial = !aerial;
                    Address();
                    key.Use();
                }
            }
            if (pending != null)
            {
                GUI.enabled = true;
                float left = view / 2 - 228;
                Fill(new Rect(left, h - 126, 456, 114), Ink, 14);
                string outcome =
                    AutoPutts >= 0
                        ? $"Green  ·  {Remaining/Foot:F1} ft  ·  {AutoPutts} auto-putt{(AutoPutts==1?"":"s")}  ·  Score {StrokeCount+AutoPutts}"
                    : Finished        ? "Picked up  ·  Five over"
                    : pending.Penalty ? $"{pending.lie}  ·  +1 penalty  ·  Rehit"
                                      : $"{pending.lie}  ·  {Remaining/Yard:F1} yd remaining";
                Label(new Rect(left, h - 121, 456, 28), outcome, true);
                Label(
                    new Rect(left, h - 98, 456, 26),
                    $"Carry {pending.carry/Yard:F1} yd    Total {pending.total/Yard:F1} yd    Peak {pending.peak/Foot:F0} ft");
                if (Button(new Rect(left + 10, h - 62, 120, 38), "Replay"))
                    StartCoroutine(WatchShot(pending));
                if (Button(new Rect(left + 135, h - 62, 130, 38), "Mulligan"))
                {
                    pending = null;
                    Address();
                }
                if (Button(new Rect(left + 272, h - 62, 174, 38), Finished ? "Finish hole" : "Accept shot",
                           true))
                    Accept();
                return;
            }
            float x = view / 2 - 281, y = h - 61;
            Fill(new Rect(x - 7, y - 7, 576, 56), Ink, 12);
            if (Button(new Rect(x, y, 83, 42), coast.clubs[club].name + "  ▾"))
                panel = Panel.Bag;
            Stepper(x + 84, y, "POWER", power + "%", d => power = Mathf.Clamp(power + d, 5, 110));
            Stepper(x + 220, y, "AIM", $"{Vector2.SignedAngle(Hole.Pin-round.pos,heading):0.#}°",
                    d => heading = Turn(heading, .5f * d));
            if (Button(new Rect(x + 356, y, 99, 42), "Shot data"))
            {
                warning = "";
                panel = Panel.Launch;
            }
            if (Button(new Rect(x + 458, y, 104, 42), "Hit shot", true))
                StartCoroutine(WatchShot(Preset(club, power)));
            if (!GUI.enabled)
                return;
            var e = Event.current;
            if (e.type == EventType.MouseDown && e.mousePosition.x < view && e.mousePosition.y > 164 &&
                e.mousePosition.y < y - 10)
            {
                var ray =
                    eye.ViewportPointToRay(new Vector3(e.mousePosition.x / view, 1 - e.mousePosition.y / h, 0));
                for (float t = 1; t < 650; t += .5f)
                {
                    var pos = ray.GetPoint(t);
                    var point = new Vector2(pos.x, -pos.z);
                    if (pos.y > Mathf.Max(1, coast.Elevation(point)))
                        continue;
                    if ((point - round.pos).magnitude > 1)
                    {
                        heading = (point - round.pos).normalized;
                        aimDistance = (point - round.pos).magnitude;
                        Address();
                    }
                    break;
                }
                e.Use();
            }
        }

        void Dialog(float width, float height)
        {
            Fill(new Rect(0, 0, width, height), new Color(0, 0, 0, .54f));
            float x = width / 2 - 258, y = height / 2 - 181;
            Fill(new Rect(x, y, 516, 362), Ink, 17);
            string title =
                panel switch { Panel.Scores =>
                                   $"Pebble Beach    /    {round.scores.Count(s=>s>0)} played    /    {Score}",
                               Panel.Records => "Closest to Pin    /    Best first landings",
                               Panel.Bag => "Select club",
                               Panel.Launch => "Play a launch reading",
                               Panel.Restart => "Clear the scorecard and start on hole 1?",
                               _ => "Wind relative to current aim" };
            Label(new Rect(x + 5, y + 13, 428, 35), title, true);
            if (Button(new Rect(x + 434, y + 12, 72, 36), "Close"))
            {
                panel = Panel.None;
                return;
            }
            if (panel == Panel.Scores)
            {
                for (int i = 0; i < 18; i++)
                {
                    var hole = coast.holes[i];
                    var mark = round.scores[i] == 0 ? "—" : round.scores[i].ToString();
                    var cell = new Rect(x + 12 + i % 3 * 164, y + 54 + i / 3 * 37, 160, 33);
                    if (Button(cell, $"{i+1:00}    P{hole.par}   {hole.yards} yd    {mark}", round.number == i))
                    {
                        StartHole(i);
                        return;
                    }
                }
                Label(new Rect(x + 4, y + 276, 508, 23),
                      "Select a hole to restart from its tee. Scores update on completion.");
                if (Button(new Rect(x + 152, y + 302, 212, 32), "New round from 1", true))
                    panel = Panel.Restart;
                GUI.Label(
                    new Rect(x + 5, y + 337, 506, 17),
                    "USGS 3DEP   ·   © OpenStreetMap contributors, ODbL   ·   openstreetmap.org/copyright",
                    small);
            }
            else if (panel == Panel.Restart)
            {
                if (Button(new Rect(x + 108, y + 147, 300, 46), "Start new round", true))
                {
                    round = new Round();
                    StartHole(0);
                }
            }
            else if (panel == Panel.Records)
            {
                for (int i = 0; i < model.pins.Length; i++)
                {
                    var pin = model.pins[i];
                    float record = Best(pin.yd);
                    string score = record < 0 ? "—" : $"{record:F1} ft";
                    if (Button(new Rect(x + 22 + i % 2 * 238, y + 55 + i / 2 * 46, 230, 42),
                               $"{pin.yd} yd      {score}", target == pin))
                    {
                        Select(pin);
                        panel = Panel.None;
                        return;
                    }
                }
                Label(new Rect(x, y + 298, 516, 30), "Only first contact on the selected green counts.", true);
            }
            else if (panel == Panel.Bag)
            {
                for (int i = 0; i < coast.clubs.Length; i++)
                    if (Button(new Rect(x + 13 + i % 3 * 164, y + 57 + i / 3 * 55, 158, 49),
                               coast.clubs[i].name, i == club))
                    {
                        club = i;
                        panel = Panel.None;
                        return;
                    }
            }
            else if (panel == Panel.Wind)
            {
                Stepper(x + 110, y + 106, "MPH", windSpeed.ToString(),
                        d => windSpeed = Mathf.Clamp(windSpeed + d, 0, 50));
                Stepper(x + 265, y + 106, "ANGLE", windAngle + "°",
                        d => windAngle = (windAngle + d * 15 + 360) % 360);
                Label(new Rect(x, y + 166, 516, 25),
                      "0° blows forward. 90° blows right. Wind stays fixed on the course.");
                if (Button(new Rect(x + 142, y + 243, 230, 43), "Set wind", true))
                {
                    wind = Turn(heading, windAngle) * windSpeed;
                    panel = Panel.None;
                }
            }
            else if (panel == Panel.Launch)
            {
                for (int i = 0; i < 5; i++)
                {
                    Label(new Rect(x + 51, y + 56 + 41 * i, 206, 32), fields[i]);
                    values[i] = GUI.TextField(new Rect(x + 263, y + 56 + 41 * i, 150, 32), values[i], 10);
                }
                Label(new Rect(x, y + 264, 516, 26), warning, true);
                if (Button(new Rect(x + 15, y + 298, 119, 42), "Paste CSV"))
                {
                    try
                    {
                        readings = LaunchReadings.Parse(GUIUtility.systemCopyBuffer ?? "");
                        ChooseReading(0);
                    }
                    catch (FormatException ex)
                    {
                        warning = ex.Message;
                    }
                }
                if (readings != null)
                {
                    if (Button(new Rect(x + 137, y + 298, 38, 42), "‹"))
                        ChooseReading(readingIndex - 1);
                    Label(new Rect(x + 175, y + 298, 96, 42), $"{readingIndex+1} / {readings.Count}");
                    if (Button(new Rect(x + 271, y + 298, 38, 42), "›"))
                        ChooseReading(readingIndex + 1);
                }
                if (Button(new Rect(x + 315, y + 298, 185, 42), "Play reading", true))
                {
                    if (!LaunchReadings.Valid(values, out var a))
                    {
                        warning = "Enter five launch values within playable limits.";
                        return;
                    }
                    panel = Panel.None;
                    StartCoroutine(WatchShot(GolfFlight.Launch(coast, round.pos, Turn(heading, a[2]), a[0],
                                                               a[1], a[3], wind, a[4])));
                }
            }
        }
    }
}
