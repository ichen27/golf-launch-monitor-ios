using System.Collections.Generic;
using UnityEngine;
using UnityEngine.Rendering;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        // Split by material so the opaque bark and stone don't pay for foliage overdraw.
        sealed class Batch
        {
            readonly List<Vector3> positions = new();
            readonly List<Vector2> coords = new();
            readonly List<Color32> colors = new();
            readonly List<int> triangles = new();
            public int Count => positions.Count;
            public void Add(Vector3 point, Color tint, float u, float v)
            {
                positions.Add(point);
                coords.Add(new Vector2(u, v));
                colors.Add(tint);
            }
            public void Tri(int a, int b, int c)
            {
                triangles.Add(a);
                triangles.Add(b);
                triangles.Add(c);
            }
            public void Quad(int a, int b, int c, int d)
            {
                Tri(a, b, c);
                Tri(a, c, d);
            }
            public Mesh Build(string label)
            {
                var mesh = new Mesh { name = label, indexFormat = IndexFormat.UInt32 };
                mesh.SetVertices(positions);
                mesh.SetUVs(0, coords);
                mesh.SetColors(colors);
                mesh.SetTriangles(triangles, 0);
                mesh.RecalculateNormals();
                return mesh;
            }
        }

        void DressShore(Mesh ground, Vector3[] grid, int columns)
        {
            // The main light resolves individual branches near the camera. Project a
            // coarser copy of each crown onto the grid for the distant tree shadows.
            var skyAccess = new Vector2[grid.Length];
            var ray = RenderSettings.sun.transform.forward;
            void Occlude(Vector3 point, float radius, bool cast)
            {
                var centre = point;
                if (cast)
                    for (int k = 0; k < 2; k++)
                        centre = point + ray * ((Ground(centre.x, centre.z) - point.y) / ray.y);
                int col = Mathf.RoundToInt((centre.x + 120) * 2);
                int row = Mathf.RoundToInt((centre.z + 32) * 2);
                int span = Mathf.CeilToInt(radius * 2);
                for (int r = Mathf.Max(0, row - span); r <= Mathf.Min(grid.Length / columns - 1, row + span);
                     r++)
                    for (int c = Mathf.Max(0, col - span); c <= Mathf.Min(columns - 1, col + span); c++)
                    {
                        int index = r * columns + c;
                        Vector3 delta = grid[index] - centre;
                        float weight =
                            1 - Mathf.Clamp01((delta.x * delta.x + delta.z * delta.z) / (radius * radius));
                        if (cast)
                            skyAccess[index].x = Mathf.Max(skyAccess[index].x, weight);
                        else
                            skyAccess[index].y = Mathf.Max(skyAccess[index].y, weight);
                    }
            }
            var random = new System.Random(171);
            float R(float a, float b) => Mathf.Lerp(a, b, (float)random.NextDouble());
            var wood = new Batch();
            var leaves = new Batch();
            var stone = new Batch();
            var herbs = new Batch();
            var up = Vector3.up;
            Vector3 Radial(float angle) => new Vector3(Mathf.Cos(angle), 0, Mathf.Sin(angle));
            Vector3 OnGround(float x, float z) => new Vector3(x, Ground(x, z), z);
            void Limb(Vector3 a, Vector3 b, float root, float tip)
            {
                int sides = root > .18f ? 10 : 5;
                var axis = (b - a).normalized;
                var side = Vector3.Cross(axis, Vector3.forward).normalized;
                var across = Vector3.Cross(axis, side);
                for (int j = 0; j <= sides; j++)
                {
                    float t = j / (float)sides;
                    var d = side * Mathf.Cos(t * 6.283f) + across * Mathf.Sin(t * 6.283f);
                    int i = wood.Count;
                    wood.Add(a + d * root - axis * root * .5f, Color.white, t, 0);
                    wood.Add(b + d * tip + axis * tip * .6f, Color.white, t, Vector3.Distance(a, b) * .65f);
                    if (j > 0)
                        wood.Quad(i - 2, i, i + 1, i - 1);
                }
            }

            void Bough(Vector3 root, Vector3 end, float width, Color tint)
            {
                var axis = (end - root).normalized;
                var side = Vector3.Cross(axis, up).normalized;
                for (int j = 0; j < 3; j++)
                {
                    var s = Quaternion.AngleAxis(j * 60f, axis) * side * width;
                    int i = leaves.Count;
                    leaves.Add(root - s, tint * .53f, 0, 0);
                    leaves.Add(root + s, tint * .53f, 1, 0);
                    leaves.Add(end + s, tint, 1, 1);
                    leaves.Add(end - s, tint, 0, 1);
                    leaves.Quad(i, i + 1, i + 2, i + 3);
                }
            }

            // Wind-trained cypresses have bent, dividing leaders and flattened crowns.
            void Cypress(float x, float z, float scale, bool near)
            {
                var foot = OnGround(x, z) - up * .38f;
                Occlude(foot, 5.4f * scale, false);
                var bend = Radial(R(0, 6.28f)) * .58f - Vector3.right * .45f;
                var fork = foot + (up * R(2.0f, 3.25f) + bend) * scale;
                Limb(foot, fork, .56f * scale, .31f * scale);
                int leaders = near ? 13 : 9;
                float phase = R(0, 6.28f);
                for (int i = 0; i < leaders; i++)
                {
                    var d = Radial(phase + i * 2.4f);
                    float reach = R(2.6f, 5.4f);
                    var elbow = fork + (d * reach * .48f + up * R(.55f, 2.55f) + bend * .48f) * scale;
                    var fan = fork + (d * reach + up * (6.15f - reach * .65f + R(-.62f, .62f)) + bend) * scale;
                    Occlude(fan + up * scale, 3.4f * scale, true);
                    Limb(fork, elbow, .22f * scale, .13f * scale);
                    Limb(elbow, fan, .145f * scale, .047f * scale);
                    int tips = near ? 13 : 6;
                    var shade = Color.Lerp(Hex("37632C"), Hex("859348"), R(0, .88f));
                    for (int j = 0; j < tips; j++)
                    {
                        var spread = Radial(j * 2.4f + phase);
                        var tip = fan + (spread * R(.6f, 2.45f) + up * R(.15f, 1.17f)) * scale;
                        Limb(fan, tip, .06f * scale, .018f * scale);
                        for (int k = 0; k < (near ? 6 : 3); k++)
                        {
                            var radial = Radial(R(0, 6.28f));
                            var end =
                                tip + (up * R(.35f, 1.52f) + radial * R(.54f, 1.9f) + spread * .45f) * scale;
                            float lit = Mathf.Clamp01(.46f + .27f * (end.y - tip.y) / scale - .24f * radial.x);
                            var tint = Color.Lerp(Hex("10392E"), shade, lit) * R(.73f, 1.24f);
                            Bough(Vector3.Lerp(fan, tip, .78f), end, scale * (near ? .83f : 1.22f), tint);
                        }
                    }
                }
            }
            Cypress(-14.2f, 14, 1.24f, true);
            Cypress(-18, 25, 1.12f, true);
            Cypress(-30, 42, .88f, true);
            Cypress(-23, 169, 1.06f, true);
            Cypress(-49, 175, 1.03f, true);
            Cypress(31, 189, 1.07f, true);
            Cypress(41, 193, .81f, true);
            for (int i = 0; i < 34; i++)
                Cypress(R(-97, -54), R(34, 307), R(.78f, 1.68f), false);
            for (int i = 0; i < 10; i++)
                Cypress(R(-64, 0), R(289, 323), R(.65f, 1.43f), false);

            // Tilted, fractured rings form asymmetric shelves rather than spheres.
            void Outcrop(Vector3 centre, Vector3 radii)
            {
                const int sides = 9;
                int first = stone.Count;
                float pitch = R(-.4f, .4f), phase = R(0, 6.28f);
                var tint = Color.white * R(.58f, 1);
                if (centre.y > SeaLevel + 1)
                {
                    Occlude(centre, 1.45f * radii.x, false);
                    Occlude(centre + up * radii.y, 1.32f * radii.x, true);
                }
                for (int r = 0; r < 4; r++)
                    for (int j = 0; j < sides; j++)
                    {
                        float angle = phase + j * 6.283f / sides;
                        var rim = Radial(angle) * R(.74f, 1.23f) * (r == 3 ? .28f : 1);
                        rim.y = (r == 0   ? -1
                                 : r == 1 ? .08f
                                 : r == 2 ? .71f
                                          : .88f) +
                                R(-.14f, .14f) + pitch * rim.x;
                        int at = stone.Count;
                        stone.Add(centre + Vector3.Scale(radii, rim), tint, 0, 0);
                        if (r > 0)
                        {
                            int next = j == sides - 1 ? at - sides + 1 : at + 1;
                            stone.Quad(at - sides, at, next, next - sides);
                        }
                        if (r == 3 && j > 1)
                            stone.Tri(first + 3 * sides, at, at - 1);
                    }
            }
            for (int i = 0; i < 610; i++)
            {
                float z = R(1, 319), x = Shore(z) + R(.2f, 18), size = R(.42f, 3.2f);
                Outcrop(new Vector3(x, Mathf.Max(SeaLevel - .48f, Ground(x, z)), z),
                        new Vector3(size, size * R(.55f, 1.65f), size * 1.14f));
            }
            for (int i = 0; i < 48; i++)
            {
                float z = R(16, 310), x = Shore(z) - R(.5f, 2.7f);
                Outcrop(OnGround(x, z), new Vector3(2.1f, R(.44f, 1.44f), R(1.6f, 3.7f)));
            }

            // Clumps of tapered blades. Short collars leave a clean edge around the tee.
            void Tuft(Vector3 p, float h, Color tint)
            {
                for (int j = 0; j < 6; j++)
                {
                    var side = Radial(R(0, 6.28f));
                    var a = p + side * R(.01f, .086f) - up * .017f;
                    var b = a + (up * R(.54f, 1.17f) + Radial(R(0, 6.28f)) * .44f) * h;
                    int k = herbs.Count;
                    herbs.Add(a - side * .013f, tint * .39f, 0, 0);
                    herbs.Add(a + side * .013f, tint * .49f, 1, 0);
                    herbs.Add(b, tint * R(.72f, 1.23f), .5f, 1);
                    herbs.Tri(k, k + 1, k + 2);
                }
            }
            var oat = Hex("EAC177");
            var olive = Hex("657626");
            for (int i = 0; i < 11500; i++)
            {
                float z = R(-3, 18), x = (i % 2 == 0 ? 1 : -1) * (R(2.32f, 6.3f) + .4f * Mathf.Max(z, 0));
                if (x > Shore(z) - 1)
                    continue;
                float patch = Mathf.PerlinNoise(x * .92f, z * .86f);
                Tuft(OnGround(x, z), R(.08f, .64f) * patch * Blend(2.3f, 3.12f, Mathf.Abs(x)),
                     Color.Lerp(olive, oat, patch * R(.55f, 1.45f)));
            }
            // Fine tufts at the transition between the teeing ground and rough.
            for (int j = 0; j < 8400; j++)
            {
                float x = R(-3.48f, 3.48f), z = R(-2, 2.49f);
                float edge = Blend(1.9f, 2.9f, Mathf.Abs(x));
                float height = R(.012f, .026f) + edge * R(.04f, .127f);
                Tuft(OnGround(x, z), height, Color.Lerp(Hex("5E893A"), Hex("88A656"), R(0, 1)));
            }
            var trap = traps[2];
            for (int i = 0; i < 3900; i++)
            {
                float x = trap.x + R(-9, 9), z = trap.y + R(-6, 6);
                float d = TrapDistance(x, z, trap);
                if (d > 1.045f && d < 1.34f && greens[2].Contour(x, z) > 1)
                    Tuft(OnGround(x, z), R(.065f, .2f), Color.Lerp(olive, oat, R(0, .68f)));
            }

            // Scrub on the cliff edge in irregular groups, with gaps for views of the sea.
            for (int j = 0; j < 92; j++)
            {
                float z = R(15, 292), x = Shore(z) - R(1.3f, 4.2f);
                var centre = OnGround(x, z);
                if (centre.y < SeaLevel + 2)
                    continue;
                Occlude(centre, 2.45f, false);
                for (int i = 0; i < 18; i++)
                {
                    var start = OnGround(x + R(-1, 1), z + R(-1.7f, 1.7f));
                    var end = start + Radial(R(0, 6.28f)) * .58f + up * R(.46f, 1.23f);
                    Bough(start - up * .16f, end, .55f, Color.Lerp(Hex("46562F"), Hex("A6A253"), R(0, 1)));
                }
            }

            void Install(Batch batch, string label, int kind, Texture texture, bool casts)
            {
                var mat = Keep(new Material(grove));
                mat.mainTexture = texture;
                mat.SetInt("_Kind", kind);
                mat.SetTexture("_RockNormal", cliffNormal);
                var renderer = Geometry(label, Keep(batch.Build(label)), mat);
                renderer.shadowCastingMode = casts ? ShadowCastingMode.TwoSided : ShadowCastingMode.Off;
            }
            // Place two rocky headlands across the bay. Keep an opening to the ocean.
            var hills = new Batch();
            for (int k = 0; k < 2; k++)
            {
                const int steps = 416;
                for (int j = 0; j <= 36; j++)
                    for (int i = 0; i <= steps; i++)
                    {
                        float u = i / (float)steps, v = j / 36f;
                        float height = Mathf.PerlinNoise(u * 8 + k * 21, v * 2) * .73f +
                                       Mathf.PerlinNoise(u * 34, v * 7) * .25f +
                                       Mathf.PerlinNoise(u * 115, v * 29) * .105f + R(-.023f, .023f);
                        float t = Blend(0, .075f, u) * Blend(1, .73f, u);
                        float x = Mathf.Lerp(-1050, k == 0 ? 187 : -43, u);
                        float z = 530 + 380 * v - 190 * k + 91 * Mathf.Sin(u * 13) + R(-3, 3);
                        float y = SeaLevel - 3 + (k == 0 ? 88 : 60) * height * t * Blend(0, .57f, v);
                        int a = hills.Count;
                        hills.Add(new Vector3(x, y, z),
                                  Color.Lerp(Hex("314947"), Hex("687766"), height) * R(.83f, 1.08f), u, v);
                        if (i > 0 && j > 0)
                            hills.Quad(a - steps - 2, a - 1, a, a - steps - 1);
                    }
            }
            ground.uv2 = skyAccess;
            Install(hills, "Distant bluffs", 4, cliff, false);
            Install(wood, "Cypress trunks", 0, bark, true);
            Install(leaves, "Cypress sprays", 1, Needles(), true);
            Install(stone, "Sea stacks", 2, cliff, true);
            Install(herbs, "Fescue", 3, null, false);
        }
    }
}
