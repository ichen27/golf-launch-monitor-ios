using UnityEngine;
using static UnityEngine.Mathf;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        static GameObject Tree(string name, int form, Material bark, Material foliage)
        {
            var go = new GameObject(name);
            var random = new System.Random(772 + form);
            float R(float a, float b) => Lerp(a, b, (float)random.NextDouble());
            var wood = new Batch();
            var leaves = new Batch();
            var up = Vector3.up;
            if (form == 0)
            {
                // Whorls get narrower and shorter near the leader.
                Vector3 Trunk(float y) => up * y + Vector3.right * .29f * Sin(y * .52f);
                for (int j = 0; j < 14; j++)
                {
                    wood.Limb(Trunk(j), Trunk(j + 1), .034f * (14 - j), .034f * (13 - j) + .01f);
                    if (j < 3)
                        continue;
                    for (int k = 0; k < 7; k++)
                    {
                        float h = j + R(-.3f, .3f);
                        float angle = j * 2.4f + k * .9f + R(-.24f, .24f);
                        float radius = (15 - h) * R(.23f, .37f);
                        var root = Trunk(h);
                        var tip = root + Radial(angle) * radius + up * R(-.39f, .59f);
                        wood.Limb(root, tip, .032f * radius, .017f);
                        for (int i = 0; i < 9; i++)
                        {
                            var start = Vector3.Lerp(root, tip, .21f + i * .092f);
                            var end = start +
                                      Radial(angle + (i % 2 == 0 ? 1 : -1) * R(.27f, 1.54f)) * R(.55f, 1.34f) +
                                      up * R(.14f, 1.21f);
                            leaves.Bough(
                                start, end, .79f,
                                Color.Lerp(Hex("164936"), Hex("77994A"), R(.07f, .72f) + .19f * h / 14));
                        }
                    }
                }
            }
            else
            {
                bool willow = form == 2;
                var bend = Vector3.left * (willow ? .47f : 1.54f);
                var fork = bend * .51f + up * 2;
                wood.Limb(-up * .25f, fork, .66f, .38f);
                for (int k = 0; k < 15; k++)
                {
                    float angle = 2.4f * k;
                    var axis = Radial(angle);
                    float reach = R(2.4f, 5.1f);
                    var joint = fork + axis * reach * R(.26f, .64f) + up * R(.69f, 2.8f) + bend * R(.19f, .81f);
                    var crook = Vector3.Lerp(fork, joint, .47f) + Radial(angle + 1.6f) * R(-.58f, .54f);
                    if (!willow && k % 4 == 1)
                        joint -= up * .9f;
                    var head = fork + axis * reach + up * (R(5.5f, 6.6f) - reach * .47f) + bend * 1.6f;
                    wood.Limb(fork, crook, .23f, .18f);
                    wood.Limb(crook, joint, .19f, .135f);
                    wood.Limb(joint, head, .15f, .061f);
                    for (int j = 0; j < 14; j++)
                    {
                        var d = Radial(j * 2.4f + angle);
                        var tip = head + d * R(.58f, 2.24f) + up * R(-.28f, 1.46f);
                        if (!willow && k % 4 == 1)
                            tip -= up * 1.84f;
                        wood.Limb(head, tip, .065f, .015f);
                        var shade = Color.Lerp(Hex(willow ? "4C742C" : "1A4533"),
                                               Hex(willow ? "CFD76B" : "93A64E"), R(.07f, .94f));
                        for (int i = 0; i < 4; i++)
                        {
                            var end = tip + Radial(i * 1.57f + angle) * R(.4f, 1.67f) + up * R(.28f, 1.37f);
                            leaves.Bough(Vector3.Lerp(head, tip, .66f), end, .98f, shade * R(.7f, 1.12f));
                            if (willow && Vector3.Dot(d, axis) > .12f)
                                leaves.Bough(end, end - up * R(2.6f, 5.56f) + d * .41f, .48f,
                                             shade * R(.72f, 1.2f));
                        }
                    }
                }
            }
            Part(go, "Trunk", wood.Build("Bark"), bark);
            Part(go, "Crown", leaves.Build("Sprays"), foliage);
            return Finish(go);
        }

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
