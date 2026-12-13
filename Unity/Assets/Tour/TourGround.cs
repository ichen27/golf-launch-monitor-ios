using UnityEngine;
using System.Collections.Generic;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        const float SeaLevel = -22;
        static float Blend(float a, float b, float x) => Mathf.SmoothStep(0, 1, Mathf.InverseLerp(a, b, x));
        static float Shore(float z) => 5 + 46 * Blend(10, 100, z) + 3 * Mathf.Sin(.089f * z) +
                                       2 * Mathf.Sin(.22f * z);
        static float Valley(float z) => -14.5f * (1 - Mathf.Exp(-Mathf.Max(0, z - 2.3f) * .059f)) +
                                        7 * Blend(61, 315, z);

        // All geometry is in yards. GolfFlight uses metres with north along negative map Y.
        float Ground(float x, float z)
        {
            float edge = Mathf.Max(x - Shore(z), z - 326 + 7 * Mathf.Sin(x * .14f));
            if (edge >= 6)
                return SeaLevel - 2;
            float height = Valley(z);
            float fringe = Blend(32, 68, Mathf.Abs(x));
            float rise = Mathf.Sin(x * .154f + z * .113f) * .77f + Mathf.Sin(x * .27f - z * .073f) * .42f;
            height += Blend(4, 25, z + Mathf.Abs(x)) * (rise + fringe * (1.7f + rise));
            height += Blend(4, 23, -x) * Blend(90, 15, z) * (2.5f + .9f * Mathf.Sin(z * .23f));
            foreach (var g in greens)
            {
                float dx = x - g.pos.x, dz = z - g.pos.y;
                if (Mathf.Abs(dx) > g.radius * 2 || Mathf.Abs(dz) > g.radius * 2)
                    continue;
                float d = Mathf.Sqrt(dx * dx + dz * dz) / g.radius;
                height = Mathf.Lerp(Valley(g.pos.y) + .42f + dz * .009f, height, Blend(.96f, 1.82f, d));
            }
            foreach (var b in traps)
            {
                if (Mathf.Abs(z - b.y) > b.w * 1.5f || Mathf.Abs(x - b.x) > b.z * 1.5f)
                    continue;
                height -= .63f * (1 - Blend(.68f, 1.15f, TrapDistance(x, z, b)));
            }
            return Mathf.Lerp(height, SeaLevel - 2, Blend(-2, 6, edge));
        }

        static float TrapDistance(float x, float z, Vector4 b)
        {
            float u = (x - b.x) / b.z, v = (z - b.y) / b.w;
            return Mathf.Sqrt(u * u + v * v) - .11f * Mathf.Sin(u * 5 + v * 3) -
                   .07f * Mathf.Sin(v * 6 - 2 * u) - .05f * Mathf.Cos(7 * u - 4 * v);
        }

        float Elevation(Vector2 at) => Ground(at.x / Yard, -at.y / Yard) * Yard;
        Vector3 PinAt(Green g) => new Vector3(g.pos.x, Ground(g.pos.x, g.pos.y), g.pos.y);

        MeshRenderer Geometry(string label, Mesh mesh, Material material)
        {
            var obj = new GameObject(label);
            obj.AddComponent<MeshFilter>().sharedMesh = mesh;
            var renderer = obj.AddComponent<MeshRenderer>();
            renderer.sharedMaterial = material;
            return renderer;
        }

        void Landscape()
        {
            const int columns = 385, rows = 753;
            Vector3[] grid = new Vector3[columns * rows];
            Vector2[] uv = new Vector2[grid.Length];
            int[] tris = new int[(columns - 1) * (rows - 1) * 6];
            int index = 0;
            for (int r = 0; r < rows; r++)
                for (int c = 0; c < columns; c++)
                {
                    int i = r * columns + c;
                    float x = c * .5f - 120, z = r * .5f - 32;
                    grid[i] = new Vector3(x, Ground(x, z), z);
                    uv[i] = new Vector2((x + 100) / 200, (z + 28) / 400);
                    if (c == 0 || r == 0)
                        continue;
                    tris[index++] = i - columns - 1;
                    tris[index++] = i - 1;
                    tris[index++] = i;
                    tris[index++] = i;
                    tris[index++] = i - columns;
                    tris[index++] = i - columns - 1;
                }
            var mesh =
                Keep(new Mesh { name = "Headland", indexFormat = UnityEngine.Rendering.IndexFormat.UInt32 });
            mesh.vertices = grid;
            mesh.uv = uv;
            mesh.triangles = tris;
            mesh.RecalculateNormals();
            Geometry("Headland", mesh, land);
            var horizon = Paint(0, Color.white, 1000);
            horizon.mainTexture = tee;
            Part(eye.transform, PrimitiveType.Sphere, Vector3.zero, Vector3.one * 3000, horizon);
            var ocean = Part(null, PrimitiveType.Quad, new Vector3(0, SeaLevel, 200),
                             new Vector3(3500, 3500, 1), Paint(6, Color.white, 2450));
            ocean.rotation = Quaternion.Euler(90, 0, 0);
            DressShore();
        }

        // Batch wind-blown grasses, cypress boughs and granite outcrops in a single draw.
        void DressShore()
        {
            var rng = new System.Random(171);
            float R(float a, float b) => Mathf.Lerp(a, b, (float)rng.NextDouble());
            var points = new List<Vector3>();
            var colors = new List<Color>();
            var weights = new List<Vector2>();
            var faces = new List<int>();
            void Add(Vector3 p, Color tint, float bend = 0)
            {
                points.Add(p);
                colors.Add(tint);
                weights.Add(new Vector2(bend, 0));
            }
            void Tri(int a, int b, int c)
            {
                faces.Add(a);
                faces.Add(b);
                faces.Add(c);
            }
            void Clump(Vector3 p, Vector3 size, Color color, float motion = 0)
            {
                const int sides = 8;
                int begin = points.Count;
                for (int i = 0; i < 5; i++)
                    for (int k = 0; k < sides; k++)
                    {
                        float angle = k * Mathf.PI * 2 / sides + i * .21f;
                        float h = (i - 2) * .5f, radius = Mathf.Sqrt(1 - h * h) * R(.78f, 1.23f);
                        Vector3 n = new Vector3(radius * Mathf.Cos(angle), h, radius * Mathf.Sin(angle));
                        int at = points.Count;
                        Add(p + Vector3.Scale(n, size), color * (.84f + .21f * h - .11f * n.x + R(-.07f, .07f)),
                            motion);
                        if (i == 0)
                            continue;
                        int next = k == sides - 1 ? begin + i * sides : at + 1;
                        Tri(at, next, next - sides);
                        Tri(at, next - sides, at - sides);
                    }
            }
            void Twig(Vector3 a, Vector3 b, float width)
            {
                var axis = (b - a).normalized;
                var side = Vector3.Cross(axis, Vector3.forward).normalized;
                var back = Vector3.Cross(axis, side);
                int begin = points.Count;
                for (int i = 0; i < 7; i++)
                {
                    float t = i * 2 * Mathf.PI / 6;
                    Vector3 v = (Mathf.Sin(t) * side + Mathf.Cos(t) * back) * width;
                    var tint = Hex("665647") * (.86f + .23f * Mathf.Cos(t));
                    Add(a + v, tint);
                    Add(b + v * .62f, tint);
                    if (i == 0)
                        continue;
                    int j = begin + i * 2;
                    Tri(j - 2, j - 1, j);
                    Tri(j, j - 1, j + 1);
                }
            }
            void Cypress(float x, float z, float size)
            {
                var basePoint = new Vector3(x, Ground(x, z) - .23f, z);
                var fork = basePoint + new Vector3(.7f, 2.1f, 0) * size;
                Twig(basePoint, fork, size * .46f);
                for (int i = 0; i < 16; i++)
                {
                    float dx = R(-3.8f, 4.8f), dz = R(-2, 2);
                    Vector3 end = fork + new Vector3(dx + 1, 3.4f - .11f * dx * dx + R(-.5f, .5f), dz) * size;
                    var elbow = Vector3.Lerp(fork, end, .55f) + new Vector3(0, R(-.7f, .4f), 0) * size;
                    Twig(fork, elbow, .17f * size);
                    Twig(elbow, end, .10f * size);
                    for (int k = 0; k < 11; k++)
                    {
                        var leaf = end + new Vector3(R(-1.45f, 1.45f), R(-.27f, .28f), R(-.95f, .95f)) * size;
                        if (k % 3 == 0)
                            Twig(elbow, leaf, .04f * size);
                        Clump(leaf, new Vector3(R(.5f, 1.3f), R(.21f, .53f), .8f) * size,
                              Color.Lerp(Hex("233D35"), Hex("69774B"), R(.05f, .83f)), .045f);
                    }
                }
            }
            Cypress(-14.5f, 11, 1.20f);
            Cypress(-19, 23, .85f);
            for (int i = 0; i < 25; i++)
                Cypress(R(-89, -64), R(45, 310), R(.73f, 1.6f));
            for (int i = 0; i < 580; i++)
            {
                float z = R(4, 315), x = Shore(z) + R(.4f, 16), s = R(.38f, 2.28f);
                Clump(new Vector3(x, Mathf.Max(SeaLevel - .35f, Ground(x, z)), z),
                      new Vector3(s * 1.3f, s * .87f, s), Color.Lerp(Hex("615D56"), Hex("ABA394"), R(0, 1)));
            }
            for (int i = 0; i < 5200; i++)
            {
                float z = R(-2, 23), x = (i % 2 == 0 ? -1 : 1) * (R(2.2f, 5.9f) + .36f * z);
                if (x > Shore(z) - 1)
                    continue;
                float y = Ground(x, z), height = R(.12f, .44f);
                Color tint = Color.Lerp(Hex("818454"), Hex("CDB783"), R(0, 1));
                for (int k = 0; k < 7; k++)
                {
                    int j = points.Count;
                    var basePoint = new Vector3(x + R(-.05f, .05f), y - .06f, z);
                    Add(basePoint, tint * .55f);
                    Add(basePoint + Vector3.right * R(.013f, .033f), tint * .69f);
                    Add(basePoint + new Vector3(R(-.12f, .17f), height * R(.7f, 1.2f), R(-.1f, .1f)), tint,
                        .094f);
                    Tri(j, j + 1, j + 2);
                }
            }
            var mesh = Keep(
                new Mesh { name = "Coastal planting", indexFormat = UnityEngine.Rendering.IndexFormat.UInt32 });
            mesh.SetVertices(points);
            mesh.SetColors(colors);
            mesh.SetUVs(0, weights);
            mesh.SetTriangles(faces, 0);
            Geometry("Cypress, rocks and fescue", mesh, Paint(7, Color.white, 2100));
        }
    }
}
