using UnityEngine;
using static UnityEngine.Mathf;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        static GameObject Meadow(string name, int kind, Material material)
        {
            var random = new System.Random(663 + kind);
            float R() => (float)random.NextDouble();
            var b = new Batch();
            var up = Vector3.up;
            void Blade(Vector3 from, Vector3 to, float width, Color color, float tip)
            {
                Vector3 side = Radial(R() * 6.28f) * width;
                int i = b.Count;
                b.Add(from - side, color * .55f, 0, from.y);
                b.Add(from + side, color * .55f, 1, from.y);
                b.Add(to + side * tip, color, 1, to.y);
                b.Add(to - side * tip, color, 0, to.y);
                b.Quad(i, i + 1, i + 2, i + 3);
            }
            for (int j = 0; j < (kind == 0 ? 430 : 98); j++)
            {
                var d = Radial(R() * 6.28f);
                float f = Sqrt(R());
                var root = d * .16f * f - up * .04f;
                var stem = root + d * f * .22f + up * (.28f + .38f * R() - .19f * f);
                var green = Color.Lerp(Hex("38582A"), Hex(kind == 0 ? "FAD571" : "A9B344"), R());
                Blade(root, stem, .008f, green, .46f);
                if (kind == 0)
                {
                    var end = stem + d * f * .14f + up * (R() * .18f - .07f) + Vector3.left * .08f;
                    var mid = Vector3.Lerp(stem, end, .5f) + up * .036f;
                    bool seed = j % 14 == 0;
                    Blade(stem, mid, .005f, green * 1.13f, .81f);
                    Blade(mid, end, .004f, green * 1.25f, seed ? .8f : .04f);
                    if (seed)
                        Blade(mid, end, .004f, green * 1.25f, .8f);
                    if (seed)
                        Blade(end, end + up * .1f + d * .08f, .012f, Hex("FFDE94"), .12f);
                    continue;
                }
                for (int i = 0; i < 12; i++)
                {
                    var at = Vector3.Lerp(root, stem, .22f + .067f * i);
                    var direction = Radial(i * 2.4f + j);
                    Blade(at, at + direction * .073f + up * .068f, .02f, green, .05f);
                }
                if (kind == 1 && j % 5 != 0)
                    continue;
                int count = kind == 1 ? 48 : 8;
                for (int i = 0; i < count; i++)
                {
                    float t = (float)i / count;
                    var at = stem + up * t * (kind == 1 ? .225f : .064f);
                    var petal = kind == 1 ? Color.Lerp(Hex("594CCA"), Hex("DFDFFF"), t * t) : Hex("FFD22C");
                    Blade(at, at + Radial(i * 2.4f + j) * (.044f - .029f * t) + up * .024f, .015f, petal, .68f);
                }
            }
            var go = new GameObject(name);
            Part(go, "Stems", b.Build("Meadow"), material);
            return Finish(go);
        }
    }
}
