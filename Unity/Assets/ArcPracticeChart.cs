#if UNITY_EDITOR
using System;
using System.IO;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    // Built with the game assembly in the editor to sample the internal
    // LinksTerrain class. No chart generation runs in a player.
    public static class ArcPracticeChart
    {
        [Serializable]
        sealed class Navigation
        {
            public Map range, pins;
        }

        [Serializable]
        sealed class Map
        {
            public double width = 200 * .9144, height = 360 * .9144;
            public Target[] holes;
        }

        [Serializable]
        sealed class Target
        {
            public int yards;
            public Point[] route;

            public Target(float x, float z, int distance)
            {
                yards = distance;
                route = new[] { new Point(0, 0), new Point(x, z) };
            }
        }

        [Serializable]
        sealed class Point
        {
            public double x, y;
            public Point(float right, float forward)
            {
                x = (100d + right) * .9144;
                y = (340d - forward) * .9144;
            }
        }

        public static void Write(string directory)
        {
            var model = CoveModel.Load();
            if (model.spots.Length != 5 || model.pins.Length != 10)
                throw new InvalidDataException("Expected five range greens and ten closest-to-pin targets.");
            var nav = new Navigation
            {
                range = new Map
                {
                    holes = model.spots.Select(s => new Target(s.x, s.z,
                        Mathf.RoundToInt(new Vector2(s.x, s.z).magnitude))).ToArray()
                },
                pins = new Map { holes = model.pins.Select(p => new Target(p.x, p.z, p.yd)).ToArray() }
            };
            Chart(new LinksTerrain(LinksStyle.Layout.Range, null, model), Path.Combine(directory, "range.png"));
            Chart(new LinksTerrain(LinksStyle.Layout.Pins), Path.Combine(directory, "pins.png"));
            File.WriteAllText(Path.Combine(directory, "practice-v1"), JsonUtility.ToJson(nav));
        }

        static void Chart(LinksTerrain terrain, string path)
        {
            const int width = 400, height = 720;
            var chart = new Texture2D(width, height, TextureFormat.RGBA32, false);
            try
            {
                var pixels = new Color32[width * height];
                for (int row = 0; row < height; row++)
                    for (int col = 0; col < width; col++)
                    {
                        // Sample the centres of the same half-yard cells as LinksTerrain.Cuts.
                        float x = (col + .5f) / 2 - 100, z = 340 - (row + .5f) / 2;
                        var cut = terrain.Cuts(x, z);
                        float y = terrain.Height(x, z, cut);
                        Color32 baseColor = y <= terrain.water ? new Color32(23, 66, 82, 255)
                            : cut.x <= 0 ? new Color32(181, 209, 119, 255)
                            : cut.y <= 0 ? new Color32(239, 222, 178, 255)
                            : cut.z <= 0 ? new Color32(110, 160, 96, 255)
                            : new Color32(51, 94, 74, 255);
                        float shade = Mathf.Clamp(1 + (terrain.At(x + 1, z - 1).y - y) * .37f, .72f, 1.22f);
                        var color = (Color)baseColor * shade;
                        color.a = 1;
                        pixels[(height - row - 1) * width + col] = color;
                    }
                chart.SetPixels32(pixels);
                chart.Apply();
                File.WriteAllBytes(path, chart.EncodeToPNG());
            }
            finally
            {
                UnityEngine.Object.DestroyImmediate(chart);
            }
        }
    }
}
#endif
