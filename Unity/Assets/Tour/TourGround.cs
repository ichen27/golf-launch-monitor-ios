using System.Collections.Generic;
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

        static float CoastEdge(float x, float z) =>
            Mathf.Max(x - Shore(z), z - 326 + 7 * Mathf.Sin(x * .14f));

        // Keep the authored sinuous fairway and the mown tee deck. Distances
        // here are in scene yards. Scoring still uses SurfaceAt.
        static float FairwayEdge(float x, float z)
        {
            float lane = Mathf.Abs(x + 6 * Mathf.Sin(z * .059f)) - Mathf.Lerp(2.9f, 38, Blend(1, 100, z));
            float deck = new Vector2(x * .87f, z * .66f).magnitude - 2.64f;
            return Mathf.Min(lane, deck);
        }

        Vector4 TourCuts(float x, float z)
        {
            // Reuse the exact contours for blade roots and mesh channels.
            // Cull distant shapes before evaluating the lobes. Turf grades
            // stop changing beyond 24 yards, sand lips need only four.
            float green = 24, sand = 4;
            foreach (var g in greens)
            {
                float span = 1.5f * (g.radius + green);
                if (Mathf.Abs(z - g.pos.y) > span || Mathf.Abs(x - g.pos.x) > span)
                    continue;
                green = Mathf.Min(green, (g.Contour(x, z) - 1) * g.radius);
            }
            foreach (var b in traps)
            {
                float scale = Mathf.Min(b.z, b.w);
                float span = 1.25f + sand / scale;
                if (Mathf.Abs(z - b.y) > span * b.w || Mathf.Abs(x - b.x) > span * b.z)
                    continue;
                sand = Mathf.Min(sand, (TrapDistance(x, z, b) - 1) * scale);
            }
            // The cliff starts two yards inland of the nominal shoreline.
            return new Vector4(green, sand, FairwayEdge(x, z), -2 - CoastEdge(x, z));
        }

        // All geometry is in yards. GolfFlight uses metres with north along negative map Y.
        float Ground(float x, float z)
        {
            float edge = CoastEdge(x, z);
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
                height += LinksStyle.Bunker(depth, x, z);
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
            var cuts = new Vector4[grid.Length];
            var cover = new Vector3[grid.Length];
            int[] tris = new int[(columns - 1) * (rows - 1) * 6];
            int index = 0;
            for (int r = 0; r < rows; r++)
                for (int c = 0; c < columns; c++)
                {
                    int i = r * columns + c;
                    float x = c * .5f - 120, z = r * .5f - 32;
                    grid[i] = new Vector3(x, Ground(x, z), z);
                    uv[i] = new Vector2((x + 100) / 200, (z + 28) / 400);
                    var cut = cuts[i] = TourCuts(x, z);
                    cover[i].z = Mathf.Max(0, Mathf.Min(cut.x, cut.z));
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
            var headland = Geometry("Headland", mesh, land);
            Instantiate(library.sky, eye.transform, false);
            var ocean = Instantiate(library.ocean);
            ocean.transform.position = new Vector3(0, SeaLevel, 200);
            var sea = ocean.GetComponent<MeshRenderer>();
            sea.sharedMaterial = Keep(style.Sea(true));
            PlantLibrary();
            DressShore(grid, columns, cover, cuts);
            mesh.SetUVs(1, cover);
            mesh.SetUVs(2, cuts);
#if !UNITY_WEBGL || UNITY_EDITOR
            // Mesh rows run north. Reverse only the scratch arrays after the
            // upload so the shared sampler follows the same triangle diagonal
            // as the other layouts, with rows running south.
            for (int r = 0; r < rows / 2; ++r)
                for (int c = 0; c < columns; ++c)
                {
                    int a = r * columns + c, b = (rows - r - 1) * columns + c;
                    (grid[a], grid[b]) = (grid[b], grid[a]);
                    (cover[a], cover[b]) = (cover[b], cover[a]);
                }
            var east = new List<float>(columns);
            var south = new List<float>(rows);
            for (int c = 0; c < columns; ++c)
                east.Add(grid[c].x);
            for (int r = 0; r < rows; ++r)
                south.Add(-grid[r * columns].z);
            turfSurface = new TurfSurface(east, south, grid, cover, TourCuts, SeaLevel, 1);
            closeGrass = new CloseGrass(headland.transform, Keep(style.CloseGrassMaterial()));
            Keep(closeGrass.mesh);
#endif
        }
    }
}
