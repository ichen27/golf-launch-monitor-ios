using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;

namespace SwingScope
{
    // Keep only the five launch values, never writing pasted readings to disk.
    static class LaunchReadings
    {
        static readonly string[] Columns = { "ball_speed_mph", "launch_angle_deg", "launch_direction_deg",
                                             "spin_rate_rpm", "spin_axis_deg" };

        public static bool Valid(string[] fields, out float[] a)
        {
            a = new float[5];
            for (int i = 0; i < 5; i++)
                if (!float.TryParse(fields[i], NumberStyles.Float, CultureInfo.InvariantCulture, out a[i]) ||
                    !float.IsFinite(a[i]))
                    return false;
            return a[0] >= 1 && a[0] <= 230 && a[1] >= .1f && a[1] <= 89.9f && Math.Abs(a[2]) <= 89 &&
                   a[3] >= 0 && a[3] <= 16000 && Math.Abs(a[4]) <= 180;
        }

        static IEnumerable<string[]> Rows(string csv)
        {
            var row = new List<string>();
            var cell = new StringBuilder();
            bool quoted = false;
            for (int i = 0; i <= csv.Length; i++)
            {
                char ch = i < csv.Length ? csv[i] : '\n';
                if (ch == '"')
                {
                    if (quoted && i + 1 < csv.Length && csv[i + 1] == '"')
                    {
                        cell.Append('"');
                        i++;
                    }
                    else
                        quoted = !quoted;
                }
                else if (!quoted && (ch == ',' || ch == '\n' || ch == '\r'))
                {
                    row.Add(cell.ToString().Trim());
                    cell.Clear();
                    if (ch != ',')
                    {
                        if (row.Count > 1)
                            yield return row.ToArray();
                        row.Clear();
                    }
                }
                else
                    cell.Append(ch);
            }
            if (quoted)
                throw new FormatException("Unclosed quote.");
        }

        public static List<string[]> Parse(string csv)
        {
            if (csv.Length > 5000000)
                throw new FormatException("CSV exceeds five million characters.");
            var readings = new List<string[]>();
            int[] indices = null;
            int width = 0, flag = -1;
            foreach (var row in Rows(csv))
            {
                if (indices == null)
                {
                    width = row.Length;
                    flag = Array.IndexOf(row, "reduced_accuracy");
                    foreach (string prefix in new[] { "", "normalized_" })
                    {
                        indices = Columns.Select(col => Array.IndexOf(row, prefix + col)).ToArray();
                        if (indices.All(i => i >= 0))
                            break;
                    }
                    if (indices.Any(i => i < 0))
                        throw new FormatException("Missing launch columns.");
                    continue;
                }
                if (row.Length != width || (flag >= 0 && row[flag] != "" && row[flag] != "[]"))
                    continue;
                var values = indices.Select(i => row[i]).ToArray();
                if (Valid(values, out _))
                    readings.Add(values);
            }
            if (readings.Count == 0)
                throw new FormatException("No complete, unflagged launch readings.");
            return readings;
        }
    }
}
