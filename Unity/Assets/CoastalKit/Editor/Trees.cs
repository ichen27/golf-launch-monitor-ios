using System.Collections.Generic;
using UnityEngine;
using static UnityEngine.Mathf;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        static GameObject Tree(string name, Species species, Material bark, Material foliage)
        {
            var go = new GameObject(name);
            var random = new System.Random(2721 + (int)species);
            float R(float a, float b) => Lerp(a, b, (float)random.NextDouble());
            var wood = new Batch();
            var leaves = new Batch();
            var normals = new List<Vector3>();
            var up = Vector3.up;
            bool pine = species == Species.Pine, willow = species == Species.Willow;

            // Sweep ridged, tapered cross-sections down a curved limb. Transport the
            // seam between rings so the bark grain follows bends without spinning.
            void Limb(Vector3 a, Vector3 control, Vector3 end, float root, float tip)
            {
                int sides = root > .31f ? 15 : root > .12f ? 9 : 5;
                int sections = root > .12f ? 8 : 3;
                Vector3 side =
                    Vector3.Cross(control - a, Abs((control - a).normalized.z) > .9f ? up : Vector3.forward)
                        .normalized;
                float length = 0, phase = R(0, 6.28f);
                var last = a;
                for (int i = 0; i <= sections; i++)
                {
                    float t = i / (float)sections;
                    var b = Vector3.Lerp(a, control, t);
                    var c = Vector3.Lerp(control, end, t);
                    var center = Vector3.Lerp(b, c, t);
                    var axis = (c - b).normalized;
                    var across = Vector3.Cross(axis, side).normalized;
                    side = Vector3.Cross(across, axis);
                    length += Vector3.Distance(last, center);
                    last = center;
                    float radius = Lerp(root, tip, t);
                    for (int j = 0; j <= sides; j++)
                    {
                        float u = j / (float)sides, angle = u * 2 * PI;
                        var direction = side * Cos(angle) + across * Sin(angle);
                        float ridge = Sin(angle * 5 + phase + t * 1.8f);
                        var point = center + direction * radius * (1 + .11f * ridge);
                        int k = wood.Count;
                        wood.Add(point, Color.white * (.89f + .1f * ridge), u, phase + length * .49f);
                        if (j > 0 && i > 0)
                            wood.Quad(k - sides - 2, k - sides - 1, k, k - 1);
                    }
                }
            }

            // Fold each sprig along its central stem. Bend lighting normals out of
            // each leaf cluster to avoid flat bright planes facing the camera.
            void Spray(Vector3 a, Vector3 end, Vector3 center, float width, Color tint, float tilt)
            {
                var axis = (end - a).normalized;
                var across = Vector3.Cross(axis, Abs(axis.y) > .98f ? Vector3.forward : up).normalized;
                across = Quaternion.AngleAxis(tilt, axis) * across;
                var fold = Vector3.Cross(axis, across);
                float curl = R(-.34f, .34f);
                for (int i = 0; i <= 2; i++)
                    for (int j = -1; j <= 1; j++)
                    {
                        float t = i * .5f;
                        var p = Vector3.Lerp(a, end, t) +
                                width * (across * j + fold * (.35f * Abs(j) + curl * Sin(t * PI)));
                        int k = leaves.Count;
                        leaves.Add(p, tint * Lerp(.68f, 1.12f, t), (j + 1) * .5f, t);
                        normals.Add(((p - center).normalized + up * .49f + fold * .19f).normalized);
                        if (i > 0 && j > -1)
                            leaves.Quad(k - 4, k - 3, k, k - 1);
                    }
            }

            var baseTint = Hex(pine ? "214835" : willow ? "42652C" : "173F30");
            var tipTint = Hex(pine ? "789947" : willow ? "9CB750" : "91A948");
            Color Greens(float amount) => Color.Lerp(baseTint, tipTint, Clamp01(amount)) * R(.83f, 1.13f);
            float girth = pine ? .48f : .68f;
            for (int i = 0; i < 9; i++)
            {
                var d = Radial(2.4f * i);
                Limb(up * .62f, d * girth * .92f + up * .11f, d * girth * R(1.12f, 1.82f) - up * .14f,
                     girth * .48f, .025f);
            }
            if (pine)
            {
                var control = up * 7.2f + Vector3.left * 1.1f;
                var top = up * 14.1f + Vector3.right * .16f;
                Limb(Vector3.zero, control, top, girth, .034f);
                for (int i = 0; i < 69; i++)
                {
                    float t = (i + R(.06f, .82f)) / 85 + .165f;
                    var a = Vector3.Lerp(control * t, Vector3.Lerp(control, top, t), t);
                    float angle = i * 2.4f + R(-.19f, .19f);
                    var d = Radial(angle);
                    float reach = R(3.4f, 5.8f) * Pow(1 - t, .72f);
                    var joint = a + d * reach * .56f - up * reach * .19f;
                    var tip = a + d * reach + up * R(-.49f, .73f);
                    Limb(a, joint, tip, reach * .034f, .012f);
                    for (int j = 0; j < 8; j++)
                    {
                        float f = .22f + .107f * j;
                        var node = Vector3.Lerp(Vector3.Lerp(a, joint, f), Vector3.Lerp(joint, tip, f), f);
                        var side = Radial(angle + (j % 2 == 1 ? 1 : -1) * R(.46f, 1.32f));
                        float span = R(.69f, 1.47f) * (1.28f - .58f * t);
                        var end = node + (side + d * .34f + up * R(.12f, .7f)) * span;
                        var tint = Greens(R(.06f, .53f) + .22f * t + .17f * f);
                        Spray(node, end, node, span * .53f, tint, R(-35, 35));
                        Spray(node, end + up * .39f - d * .26f, node, span * .44f, tint * 1.04f, R(52, 128));
                    }
                }
                for (int i = 0; i < 9; i++)
                    Spray(top - up * .47f, top + Radial(i * 2.4f) * .53f + up * R(.22f, .95f), top, .34f,
                          Greens(.75f), i * 47);
            }
            else
            {
                var lean = Vector3.left * (willow ? .41f : 1.62f);
                // Split the main stem at different heights, with the longest
                // limb reaching out into the wind. Keep one low, broken spur.
                var heel = lean * .18f + up * 1.29f;
                var fork = lean * .85f + up * 2.61f;
                var leader = lean * 1.08f + up * 4.38f + Vector3.forward * .38f;
                Limb(-up * .19f, up * .62f - lean * .15f, heel, girth, .46f);
                Limb(heel, heel + up * .51f + Vector3.forward * .28f, fork, .49f, .342f);
                Limb(fork, fork + lean * .56f + up * .56f, leader, .36f, .175f);
                Limb(heel, heel + Vector3.right * .65f, heel + new Vector3(.8f, .42f, .16f), .14f, .042f);
                for (int i = 0; i < 6; i++)
                {
                    float angle = i * 2.4f + .71f;
                    var d = Radial(angle);
                    float level = willow ? R(3.6f, 5.5f) : R(3.16f, 5.8f);
                    float length = R(1.32f, 2.94f);
                    var a = i == 0 ? heel : i % 2 == 0 ? leader : fork;
                    if (i == 0)
                        level = willow ? 3.35f : 2.69f;
                    if (i == 4)
                        level += 1.25f;
                    var joint = d * length + lean * 1.06f + up * level;
                    var elbow =
                        Vector3.Lerp(a, joint, .53f) + Radial(angle + .93f) * .39f + up * R(-.39f, .44f);
                    float radius = i % 2 == 0 && i > 0 ? .145f : .212f;
                    Limb(a, a + (elbow - a) * .73f + d * .24f - up * .26f, elbow, radius, radius * .73f);
                    Limb(elbow, elbow + (joint - elbow) * .62f - up * .29f, joint, radius * .8f, .091f);
                    var spur = elbow + d * .95f + up * .57f;
                    Limb(elbow, elbow + d * .5f, spur, .073f, .025f);
                    Limb(spur, spur + d * .24f, spur + d * .32f + up * .41f, .028f, .004f);
                    Limb(spur, spur + up * .34f, spur - d * .23f + up * .66f, .032f, .004f);
                    for (int j = 0; j < 4; j++)
                    {
                        var side = Radial(angle + R(-1.18f, 1.18f));
                        var head = joint + side * R(1.06f, 3.4f) + lean * .64f;
                        if (willow && j == 0)
                            head = new Vector3(-.52f, 0, .4f) + side * 1.3f;
                        head.y = level + R(1.15f, 2.29f) + (willow ? .56f : 0);
                        Limb(joint, joint + side * .76f + up * R(.08f, 2.1f), head, .115f, .043f);
                        for (int k = 0; k < 10; k++)
                        {
                            var ray = Radial(k * 2.4f + angle);
                            var node = head + ray * R(.55f, 1.66f) + up * R(.05f, 1.32f);
                            Limb(head, head + ray * .73f + up * .15f, node, .046f, .011f);
                            float brightness = R(.12f, .57f) + .11f * (node.y - 6);
                            for (int l = 0; l < 6; l++)
                            {
                                var direction = Radial(l * 1.047f + R(-.42f, .42f));
                                var end = node + direction * R(.69f, 1.42f) + ray * .42f + up * R(.12f, 1.09f);
                                Spray(node, end, head, R(.53f, .87f), Greens(brightness + R(-.13f, .21f)),
                                      R(-94, 94));
                            }
                            if (!willow || Vector3.Dot(ray, d) < -.25f)
                                continue;
                            float drop = R(1.89f, 5.46f);
                            for (int l = 0; l < 6; l++)
                            {
                                var outwards = Radial(l * 2.4f) * R(.19f, .82f) + ray * .74f;
                                var end = node + outwards - up * Min(node.y - .39f, drop * R(.65f, 1.12f));
                                Spray(node, end, node - ray, R(.26f, .53f), Greens(brightness + R(.01f, .23f)),
                                      R(-90, 90));
                            }
                        }
                    }
                }
            }
            Part(go, "Trunk", wood.Build("Bark"), bark);
            var crown = leaves.Build("Sprigs");
            crown.SetNormals(normals);
            Part(go, "Crown", crown, foliage);
            return Finish(go);
        }
    }
}
