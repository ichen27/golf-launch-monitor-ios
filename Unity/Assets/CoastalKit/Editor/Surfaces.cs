using UnityEngine;
using static UnityEngine.Mathf;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        static Color Hex(string code)
        {
            ColorUtility.TryParseHtmlString("#" + code, out var c);
            return c;
        }

        // One square yard. All frequencies are periodic, with strokes folded across the edges.
        static Texture2D Surface(int cut, string name)
        {
            const int size = 1024;
            var map = new Texture2D(size, size, TextureFormat.RGB24, false);
            var pixels = new Color32[size * size];
            var random = new System.Random(445 + cut);
            float R() => (float)random.NextDouble();
            var low = Hex(new[] { "568635", "305A25", "273A13", "C6AD82" }[cut]);
            var high = Hex(new[] { "ACCA67", "93BA56", "BDAC55", "FFF4DA" }[cut]);
            float Noise(float x, float y, int n)
            {
                float u = x * n, v = y * n;
                return Lerp(Lerp(PerlinNoise(u, v), PerlinNoise(u - n, v), x),
                            Lerp(PerlinNoise(u, v - n), PerlinNoise(u - n, v - n), x), y);
            }
            for (int j = 0; j < size; j++)
                for (int i = 0; i < size; i++)
                {
                    float u = (float)i / size, v = (float)j / size;
                    float patch = Noise(u, v, 7) * .42f + Noise(u, v, 37) * .58f;
                    float value = .43f * (R() - .5f) + patch;
                    if (cut == 3)
                    {
                        float groove =
                            2 * PI * (18 * u + .37f * Sin(v * 2 * PI) + .14f * Sin(v * 4 * PI + u * 2 * PI));
                        value = .54f + .6f * (R() - .5f) + .5f * (patch - .5f) + .14f * Sin(groove) +
                                .08f * Sin(2 * groove);
                        if (R() < .018f)
                            value -= R() * .8f;
                    }
                    pixels[j * size + i] = Color.Lerp(low, high, value);
                }
            if (cut != 3)
            {
                float length = new[] { 4f, 12f, 46f }[cut];
                int count = new[] { 470000, 184000, 48000 }[cut];
                for (int i = 0; i < count; i++)
                {
                    float x = size * R(), y = size * R(), u = x / size, v = y / size;
                    float flow =
                        Sin(6 * PI * u + 2 * Sin(4 * PI * v)) + .76f * Sin(12 * PI * v + Cos(8 * PI * u));
                    float angle = flow * (cut == 2 ? 1.8f : .57f) + (R() - .5f) * (cut == 2 ? 3.2f : 1.8f);
                    float reach = length * (.42f + .78f * R()), bend = (R() - .5f) * 1.24f;
                    float brightness = R() * .85f + .021f * flow;
                    Color leaf = Color.Lerp(low, high, brightness);
                    if (cut == 2 && R() < .32f)
                        leaf = Color.Lerp(leaf, Hex("BFCB61"), R());
                    for (int j = 0; j < reach; j++)
                    {
                        float t = j / reach;
                        float a = angle + t * bend;
                        x += Sin(a);
                        y += Cos(a);
                        int ix = FloorToInt(x), iy = FloorToInt(y);
                        float w = (cut == 2 ? 3 : 1) * (1 - t * t);
                        Color stroke = leaf * (.66f + .57f * t);
                        for (int k = 0; k <= w; k++)
                        {
                            int at = ((iy - FloorToInt(k * Sin(a))) & (size - 1)) * size +
                                     ((ix + RoundToInt(k * Cos(a))) & (size - 1));
                            pixels[at] = Color.Lerp(pixels[at], stroke, .72f);
                        }
                    }
                }
            }
            map.SetPixels32(pixels);
            map.Apply();
            return Map(map, name);
        }
        static Vector3 Radial(float angle) => new Vector3(Cos(angle), 0, Sin(angle));
        static GameObject Bunker(string name, bool crescent, Material sand, Material lawn)
        {
            var go = new GameObject(name);
            // The two rings meet along the very same contour. The outer skirt drops below grade.
            void Ring(string part, Material material, float[] radius, float[] heights, float[] shade)
            {
                var b = new Batch();
                const int steps = 104;
                for (int j = 0; j < radius.Length; j++)
                    for (int i = 0; i <= steps; i++)
                    {
                        float a = 2 * PI * i / steps, r = radius[j];
                        float contour = 1 + .071f * Sin(3 * a) + .046f * Cos(5 * a + .5f) + .024f * Sin(9 * a);
                        Vector3 point = Radial(a) * r * contour;
                        point.x *= crescent ? 7.4f : 3.7f;
                        point.z =
                            point.z * (crescent ? 3.36f : 3.1f) + (crescent ? .068f * point.x * point.x : 0);
                        point.y = heights[j] + r * .09f * Sin(3 * a + 1.3f);
                        int k = b.Count;
                        b.Add(point, Color.white * shade[j], point.x, point.z);
                        if (i > 0 && j > 0)
                        {
                            if (j != 1 || radius[0] != 0)
                                b.Tri(k - steps - 2, k - steps - 1, k);
                            b.Tri(k - steps - 2, k, k - 1);
                        }
                    }
                Part(go, part, b.Build(part), material);
            }
            Ring("Sand", sand, new[] { 0f, .45f, .72f, .85f, .92f, .965f },
                 new[] { -.74f, -.69f, -.57f, -.4f, -.19f, .04f }, new[] { 1, 1, .98f, .93f, .8f, .61f });
            Ring("Lip", lawn, new[] { .965f, .98f, 1, 1.06f, 1.14f, 1.25f },
                 new[] { .04f, .23f, .31f, .285f, .14f, -.16f }, new[] { .48f, .65f, .96f, 1, .96f, .8f });
            return Finish(go);
        }
    }
}
