using UnityEngine;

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
                float d = g.Contour(x, z);
                height = Mathf.Lerp(Valley(g.pos.y) + .42f + dz * .009f, height, Blend(.96f, 1.82f, d));
            }
            foreach (var b in traps)
            {
                if (Mathf.Abs(z - b.y) > b.w * 1.5f || Mathf.Abs(x - b.x) > b.z * 1.5f)
                    continue;
                float depth = TrapDistance(x, z, b);
                // A shallow floor, steep sand face and raised grass collar.
                float lip = Blend(.85f, 1.03f, depth) * (1 - Blend(1.03f, 1.45f, depth));
                height += lip * (.28f + .14f * Mathf.Sin(x * .84f + z * .45f)) -
                          .91f * (1 - Blend(.58f, 1.02f, depth));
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

        void PlantLibrary()
        {
            void Place(GameObject model, float x, float z, float yaw, float size)
            {
                var item = Instantiate(model, new Vector3(x, Ground(x, z), z), Quaternion.Euler(0, yaw, 0));
                item.transform.localScale *= size;
            }
            Place(library.pine, -34, 137, 124, 1.04f);
            Place(library.pine, -39, 135, 9, .79f);
            Place(library.pine, -46, 188, 15, 1.13f);
            Place(library.cypress, 40, 165, 15, .93f);
            Place(library.willow, -33, 182, -58, 1.15f);
            Place(library.willow, -52, 98, 128, 1.1f);
            var random = new System.Random(557);
            float R() => (float)random.NextDouble();
            foreach (var anchor in new[] { new Vector2(-5, 5), new Vector2(5.6f, 6.7f),
                                           new Vector2(-6.8f, 8.8f), new Vector2(-23, 162),
                                           new Vector2(38, 161), new Vector2(-31, 136) })
                for (int i = 0; i < 13; i++)
                {
                    var plant = i % 5 == 0 ? library.lupine : i % 4 == 0 ? library.broom : library.fescue;
                    Place(plant, anchor.x + (R() - .5f) * 1.9f, anchor.y + R() * 3.2f, 360 * R(),
                          .58f + R() * .68f);
                }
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
            Instantiate(library.sky, eye.transform, false);
            var ocean = Instantiate(library.ocean);
            ocean.transform.position = new Vector3(0, SeaLevel, 200);
            var sea = ocean.GetComponent<MeshRenderer>();
            sea.sharedMaterial = Keep(new Material(sea.sharedMaterial));
            sea.sharedMaterial.SetFloat("_Coast", 1);
            PlantLibrary();
            DressShore(mesh, grid, columns);
        }
    }
}
