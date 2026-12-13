using UnityEngine;
using static UnityEngine.Mathf;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        enum Species
        {
            Pine,
            Cypress,
            Willow
        }

        // RGBA stores leaf light, warmth, stem colour and silhouette. Generate these once
        // in the editor. The same coverage is used for the visible leaves and their shadows.
        static Texture2D Sprig(Species species)
        {
            const int size = 512;
            var pixels = new Color32[size * size];
            var random = new System.Random(831 + (int)species);
            float R(float a, float b) => Lerp(a, b, (float)random.NextDouble());
            Vector2 Axis(float angle) => new Vector2(Sin(angle), Cos(angle));
            void Stroke(Vector2 a, Vector2 b, float width, Color tint, bool leaf = false)
            {
                int steps = CeilToInt(Vector2.Distance(a, b) * 1.3f);
                for (int j = 0; j <= steps; j++)
                {
                    float u = j / (float)Max(1, steps);
                    var p = Vector2.Lerp(a, b, u);
                    float radius = width * (leaf ? Sin(PI * Pow(u, .8f)) : (1 - .53f * u));
                    int n = CeilToInt(radius + .5f);
                    for (int y = RoundToInt(p.y) - n; y <= RoundToInt(p.y) + n; y++)
                        for (int x = RoundToInt(p.x) - n; x <= RoundToInt(p.x) + n; x++)
                        {
                            if (x < 1 || x >= size - 1 || y < 1 || y >= size - 1)
                                continue;
                            float opacity = Clamp01(radius + .54f - Vector2.Distance(p, new Vector2(x, y)));
                            if (opacity <= 0)
                                continue;
                            int at = y * size + x;
                            var color = tint * (.79f + .21f * u);
                            color.a = Max(opacity, pixels[at].a / 255f);
                            if (opacity >= .55f || pixels[at].a < opacity * 255)
                                pixels[at] = color;
                        }
                }
            }
            Color stem = new Color(.52f, .36f, 1);
            void Evergreen(Vector2 root, float angle, float length, int order)
            {
                bool pine = species == Species.Pine;
                Vector2 dir = Axis(angle);
                Stroke(root, root + dir * length, 1.75f + order * .92f, stem);
                if (order > 0)
                {
                    for (int i = 0; i < 8; i++)
                    {
                        float t = (i + R(.34f, .98f)) / 8;
                        float lean = (i % 2 == 0 ? -1 : 1) * R(.45f, 1.17f);
                        Evergreen(root + dir * length * t, angle * .76f + lean,
                                  length * R(.36f, .58f) * (1 - .37f * t), order - 1);
                    }
                    return;
                }
                int count = pine ? 27 : 19;
                var tint = new Color(R(.53f, .98f), R(.08f, .87f), 0);
                for (int j = 0; j < count; j++)
                {
                    float u = R(.06f, 1);
                    var p = root + dir * u * length;
                    var needle = Axis(angle + R(-1.39f, 1.39f)) * R(pine ? 17 : 8, pine ? 52 : 25);
                    Stroke(p, p + needle, pine ? 1.46f : 3.3f, tint * R(.64f, 1.23f), true);
                }
            }
            if (species == Species.Willow)
            {
                // Long separate branchlets keep skylight visible through the curtain.
                for (int j = -5; j <= 5; j++)
                {
                    float reach = R(308, 448) - Abs(j) * 17;
                    float spread = j * 37 + R(-12, 12);
                    var last = new Vector2(256, 2);
                    for (int i = 1; i <= 39; i++)
                    {
                        float t = i / 39f;
                        var p =
                            new Vector2(256 + spread * Pow(t, .65f) + 9 * Sin(10 * t + j) * t, 2 + reach * t);
                        Stroke(last, p, 1.8f, stem);
                        var tip = p + Axis((i % 2 == 0 ? -1 : 1) * R(.31f, 1.25f)) * R(25, 61);
                        Stroke(p, tip, R(3, 6.2f), new Color(R(.48f, 1), R(.11f, .94f), 0), true);
                        last = p;
                    }
                }
            }
            else
            {
                for (int i = -3; i <= 3; i++)
                    Evergreen(new Vector2(256, 2), i * .235f + R(-.086f, .086f), R(243, 309) - Abs(i) * 30, 2);
            }
            var texture = new Texture2D(size, size, TextureFormat.RGBA32, false, true);
            texture.SetPixels32(pixels);
            texture.Apply();
            return texture;
        }
    }
}
