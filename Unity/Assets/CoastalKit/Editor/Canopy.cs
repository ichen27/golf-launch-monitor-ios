using UnityEngine;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        // A tile of needle sprays for the outer branches. Generate it once, including
        // interior gaps, so the same silhouette is available to the sun and the camera.
        static Texture2D Needles()
        {
            const int size = 256;
            var random = new System.Random(904);
            float Next() => (float)random.NextDouble();
            var pixels = new Color32[size * size];
            void Mark(Vector2 point, float radius, byte value)
            {
                int x = Mathf.RoundToInt(point.x), y = Mathf.RoundToInt(point.y);
                int r = Mathf.CeilToInt(radius);
                for (int v = Mathf.Max(0, y - r); v <= Mathf.Min(size - 1, y + r); v++)
                    for (int u = Mathf.Max(0, x - r); u <= Mathf.Min(size - 1, x + r); u++)
                    {
                        float d = Vector2.Distance(new Vector2(u, v), point);
                        int index = u + size * v;
                        if (d <= radius && pixels[index].a < value)
                            pixels[index] = new Color32(value, value, value, value);
                    }
            }
            void Spray(Vector2 origin, float angle, float length, int depth)
            {
                var dir = new Vector2(Mathf.Sin(angle), Mathf.Cos(angle));
                byte value = (byte)(145 + Next() * 110);
                for (int i = 0; i <= length; i++)
                    Mark(origin + dir * i, depth == 0 ? 1.4f + Next() * 1.8f : .85f + depth * .28f, value);
                if (depth == 0)
                    return;
                for (int i = 0; i < 6; i++)
                {
                    float at = .21f + i * .14f;
                    float tilt = (i % 2 == 0 ? 1 : -1) * (.32f + .62f * Next());
                    Spray(origin + dir * length * at, angle * .89f + tilt, length * (.36f + .22f * Next()),
                          depth - 1);
                }
            }
            for (int i = 0; i < 10; i++)
                Spray(new Vector2(128, 12), (i - 4.5f) * .197f,
                      (102 + Next() * 30) * (1 - .07f * Mathf.Abs(i - 4.5f)), 3);
            var mask = new Texture2D(size, size, TextureFormat.RGBA32, true, true);
            mask.wrapMode = TextureWrapMode.Clamp;
            mask.SetPixels32(pixels);
            mask.Apply(true, false);
            return mask;
        }
    }
}
