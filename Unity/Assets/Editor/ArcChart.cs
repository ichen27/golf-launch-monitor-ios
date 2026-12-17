using System.IO;
using UnityEngine;

namespace SwingScope
{
    // Browser navigation uses a north-up chart at two metres per pixel. Sample
    // the same surfaces and elevation grid as the player, before tree dressing.
    internal static class ArcChart
    {
        public static void Write(string path)
        {
            var course = PebbleCourse.Load();
            int w = course.width / 2, h = course.height / 2;
            var chart = new Texture2D(w, h, TextureFormat.RGBA32, false);
            try
            {
                var pixels = new Color32[w * h];
                for (int row = 0; row < h; row++)
                    for (int col = 0; col < w; col++)
                    {
                        var point = new Vector2(col * 2 + 1, row * 2 + 1);
                        float z = course.Elevation(point);
                        Color32 color = course.Surface(point) switch
                        {
                            "water" => new Color32(23, 66, 82, 255),
                            "bunker" => new Color32(239, 222, 178, 255),
                            "green" => new Color32(181, 209, 119, 255),
                            "tee" => new Color32(144, 183, 105, 255),
                            "fairway" => new Color32(110, 160, 96, 255),
                            _ => new Color32(51, 94, 74, 255)
                        };
                        float shade = Mathf.Clamp(1 + (course.Elevation(point + Vector2.one * 4) - z) * .22f,
                                                  .72f, 1.22f);
                        // Texture rows start at the bottom, course rows start in the north.
                        Color shaded = (Color)color * shade;
                        shaded.a = 1;
                        pixels[(h - 1 - row) * w + col] = shaded;
                    }
                chart.SetPixels32(pixels);
                chart.Apply();
                File.WriteAllBytes(path, chart.EncodeToPNG());
            }
            finally
            {
                Object.DestroyImmediate(chart);
            }
        }
    }
}
