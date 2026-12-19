#if !UNITY_WEBGL || UNITY_EDITOR
using UnityEngine;
using UnityEngine.Rendering;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        CloseGrass closeGrass;

        void UpdateCloseGrass()
        {
            if (mode != Mode.Range || !range.activeInHierarchy || !ball.gameObject.activeInHierarchy ||
                eye.orthographic || practiceGround.BladeGrid == null)
            {
                closeGrass?.Hide();
                return;
            }
            var p = ball.position;
            var gap = (eye.transform.position - p).sqrMagnitude;
            if (gap > 16 * 16 || Mathf.Abs(p.x) > 98 || p.z < -18 || p.z > 338)
            {
                closeGrass?.Hide();
                return;
            }
            var ground = CloseGrass.Sample(practiceGround.BladeGrid, p.x, p.z);
            // High-frequency detail belongs in the surface material once a
            // short blade projects below a pixel. Tall rough stays visible longer.
            float reach = ground.y > 1.65f ? 16 : 14;
            float clearance = p.y - ground.x;
            if (gap >= reach * reach || clearance > .55f || ground.x <= practiceGround.water)
            {
                closeGrass?.Hide();
                return;
            }
            if (closeGrass == null)
            {
                closeGrass = new CloseGrass(range.transform, Dressing(7, null));
                fieldDetails.Add(closeGrass.mesh);
            }
            closeGrass.Show(practiceGround, p, reach, clearance);
        }

        // A single reusable batch in a world-aligned grid. Only rebuild after
        // crossing a 1/3 yard cell. The border fades inside the shared area.
        sealed class CloseGrass
        {
            const int Width = 72, MaxBlades = 9, Rings = 3, Radius = 23, Sprays = 3;
            const int Capacity = (Width * Width * MaxBlades + Rings * (2 * Radius) * (2 * Radius) * Sprays) * 3;
            const float Step = 1f / 24;
            readonly Vector3[] positions = new Vector3[Capacity];
            readonly Vector4[] bend = new Vector4[Capacity];
            readonly Color32[] colors = new Color32[Capacity];
            readonly int[] indices = new int[Capacity];
            readonly MeshRenderer renderer;
            public readonly Mesh mesh;
            public readonly Material material;
            int lastX = int.MinValue, lastZ;
            static readonly int Fade = Shader.PropertyToID("_GrassFade");

            public CloseGrass(Transform parent, Material mat)
            {
                material = mat;
                var patch = new GameObject("Grass around the ball");
                patch.transform.SetParent(parent, false);
                mesh = new Mesh { name = "Near grass", indexFormat = IndexFormat.UInt32 };
                mesh.MarkDynamic();
                patch.AddComponent<MeshFilter>().sharedMesh = mesh;
                renderer = patch.AddComponent<MeshRenderer>();
                renderer.sharedMaterial = material;
                renderer.shadowCastingMode = ShadowCastingMode.Off;
                for (int i = 0; i < Capacity; ++i)
                    indices[i] = i;
            }

            // Follow the actual rendered triangle, including the diagonal split.
            public static Vector2 Sample(Vector2[] grid, float x, float z)
            {
                float u = 2 * (x + 100), v = 2 * (340 - z);
                int i = (int)u + 401 * (int)v;
                u -= (int)u;
                v -= (int)v;
                Vector2 a = grid[i], b = grid[i + 1], c = grid[i + 401], d = grid[i + 402];
                return u + v <= 1 ? a + (b - a) * u + (c - a) * v : d + (c - d) * (1 - u) + (b - d) * (1 - v);
            }

            public void Hide() => renderer.enabled = false;

            public void Show(LinksTerrain map, Vector3 ball, float reach, float clearance)
            {
                int x = Mathf.RoundToInt(ball.x / (8 * Step)) * 8;
                int z = Mathf.RoundToInt(ball.z / (8 * Step)) * 8;
                if (x != lastX || z != lastZ)
                {
                    Build(map, x, z);
                    lastX = x;
                    lastZ = z;
                }
                material.SetVector(
                    Fade,
                    new Vector4(reach, 1 - Mathf.SmoothStep(0, 1, Mathf.InverseLerp(.09f, .55f, clearance)), 0, 0));
                renderer.enabled = mesh.vertexCount > 0;
            }

            // Stable per-cell variation, independent of the course planting RNG.
            static float Next(ref uint state)
            {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                return (state & 65535u) / 65536f;
            }

            static void Cut(LinksTerrain map, Vector4 cut, float east, float north, out float height, out float width,
                            out float patch, out Color tint)
            {
                float outside = Sample(map.BladeGrid, east, north).y;
                patch = Mathf.PerlinNoise(5 * east + 7, 5 * north);

                if (cut.x < 1.3f)
                {
                    height = .010f;
                    width = .0016f;
                    tint = new Color(.34f, .55f, .215f);
                }
                else if (cut.z <= 0)
                {
                    height = .016f;
                    width = .0017f;
                    tint = new Color(.33f, .54f, .21f);
                }
                else if (cut.z < 1.65f || cut.x < 2.8f)
                {
                    height = .032f;
                    width = .0021f;
                    tint = new Color(.273f, .432f, .179f);
                }
                else if (outside < 6)
                {
                    height = .060f;
                    width = .0026f;
                    tint = new Color(.31f, .45f, .16f);
                }
                else if (outside < 13 + 5 * (patch - .5f))
                {
                    height = .106f;
                    width = .0028f;
                    tint = new Color(.30f, .407f, .137f);
                }
                else
                {
                    height = .128f + patch * .115f;
                    width = .0023f;
                    tint = Color.Lerp(new Color(.43f, .47f, .19f), new Color(.83f, .655f, .32f), patch);
                }
            }

            // World-aligned clumps overlap at three scales. Their spacing
            // doubles with distance so extending the view costs a fixed number
            // of sites per band. The center can move 1/6 yard on either axis
            // before a rebuild. Include the full jitter and motion margins.
            int AddSprays(LinksTerrain map, int x, int z, int n, int ring)
            {
                int scale = 1 << ring;
                float stride = 4 * scale * Step;
                float centerX = x * Step, centerZ = z * Step;
                int originX = Mathf.FloorToInt(centerX / stride);
                int originZ = Mathf.FloorToInt(centerZ / stride);
                float margin = .24f + .71f * stride;
                float outer = 3.3f * scale + margin;
                float inner = Mathf.Max(0, (ring == 0 ? .36f : .77f * scale) - margin);
                float tag = 4 * ring;
                for (int j = originZ - Radius; j < originZ + Radius; ++j)
                    for (int i = originX - Radius; i < originX + Radius; ++i)
                    {
                        uint seed = unchecked((uint)(i * 71432803 ^ j * 25189117 ^ ring * 73856093)) | 1u;
                        float east = (i + .5f) * stride, north = (j + .5f) * stride;
                        float dx = east - centerX, dz = north - centerZ;
                        float distance2 = dx * dx + dz * dz;
                        if (distance2 < inner * inner || distance2 > outer * outer)
                            continue;
                        float safe = 1.65f * stride;
                        if (Mathf.Abs(east) > 100 - safe || north < -20 + safe || north > 340 - safe)
                            continue;
                        Vector4 cuts = map.Cuts(east, north);
                        if (cuts.x < 1.3f + safe || cuts.y < safe || cuts.w < .3f + safe)
                            continue;
                        Cut(map, cuts, east, north, out float height, out _, out float patch, out Color tint);
                        // Keep the short turf continuous on the far side of a
                        // cut. Shorten only clumps that straddle the mowing line.
                        float kept = Mathf.SmoothStep(0, 1, Mathf.InverseLerp(-safe, safe, cuts.z));
                        height = Mathf.Lerp(.015f, height, kept);
                        int sprays = cuts.z <= 0 ? 1 : Sprays;
                        for (int k = 0; k < sprays; ++k)
                        {
                            float px = east + (Next(ref seed) - .5f) * stride;
                            float pz = north + (Next(ref seed) - .5f) * stride;
                            float angle = 3.14159f * (k + Next(ref seed)) / sprays;
                            float span = stride * (.77f + .36f * Next(ref seed));
                            float sideX = span * Mathf.Cos(angle), sideZ = span * Mathf.Sin(angle);
                            Vector3 Foot(float u, float v) =>
                                new Vector3(u, Sample(map.BladeGrid, u, v).x - .008f, v);
                            positions[n] = Foot(px - sideX, pz - sideZ);
                            positions[n + 1] = Foot(px + sideX, pz + sideZ);
                            float h = height * (.84f + .69f * Next(ref seed));
                            var slope = new Vector3((1.16f * patch - .85f + .82f * Next(ref seed)) * h,
                                                    h, (.82f * Next(ref seed) - .33f) * h);
                            positions[n + 2] = (positions[n] + positions[n + 1]) * .5f + slope;
                            var c = tint * (.90f + .22f * Next(ref seed));
                            float contrast = height < .02f ? .42f : 1f - .16f * ring;
                            colors[n] = c * (1 - .32f * contrast);
                            colors[n + 1] = c * (1 - .20f * contrast);
                            c *= 1 + .27f * contrast;
                            c.a = Next(ref seed);
                            colors[n + 2] = c;
                            // Offset each crown to vary the lay of its blades.
                            float crown = 1.5f + .23f * (Next(ref seed) - .5f);
                            bend[n] = new Vector4(0, 0, 0, tag + 1);
                            bend[n + 1] = new Vector4(0, 0, 0, tag + 2);
                            bend[n + 2] = new Vector4(slope.x, slope.y, slope.z, tag + crown);
                            n += 3;
                        }
                    }
                return n;
            }

            void Build(LinksTerrain map, int x, int z)
            {
                int n = 0;
                for (int j = z - Width / 2; j < z + Width / 2; ++j)
                    for (int i = x - Width / 2; i < x + Width / 2; ++i)
                    {
                        uint seed = unchecked((uint)(i * 73856093 ^ j * 19349663)) | 1u;
                        float east = (i + .5f) * Step;
                        float north = (j + .5f) * Step;
                        // Skip corners outside the 1.32-yard fade, even allowing
                        // for a cell of jitter and half a recentering interval.
                        float cellX = east - x * Step, cellZ = north - z * Step;
                        if (cellX * cellX + cellZ * cellZ > 1.6f * 1.6f)
                            continue;
                        Vector4 cut = map.Cuts(east, north);
                        // The putting surface uses filtered bentgrass grain. Individual
                        // stems shimmer at this height with a single sample per pixel.
                        if (cut.y < .07f || cut.w < .3f || cut.x <= .025f)
                            continue;
                        Cut(map, cut, east, north, out float height, out float width, out float patch,
                            out Color tint);
                        // Jitter one root inside every subcell. Random clusters can
                        // leave bare soil even when the average blade count is high.
                        bool trimmed = height < .02f;
                        int rows = trimmed ? 2 : 3;
                        int rotation = (int)(seed % 3);
                        float sweep = height > .04f ? 1.46f * patch - .60f : .22f;
                        float light = .77f + .5f * patch;
                        for (int k = 0; k < rows * rows; ++k)
                        {
                            float px = (i + (k % rows + .10f + .8f * Next(ref seed)) / rows) * Step;
                            float pz = (j + (k / rows + .10f + .8f * Next(ref seed)) / rows) * Step;
                            var at = Sample(map.BladeGrid, px, pz);
                            var root = new Vector3(px, at.x - .0009f, pz);
                            float angle = Next(ref seed) * 6.283185f;
                            float dx = Mathf.Cos(angle), dz = Mathf.Sin(angle);
                            // Broad, lower leaves spread between the upright tips.
                            // Vary the layer at each site without thinning whole cells.
                            bool low = !trimmed && (k + k / rows + rotation) % 3 == 0;
                            float h =
                                height * (low ? .53f : .98f) * (.84f + .47f * Next(ref seed)) * (.83f + .42f * patch);
                            float span = width * (trimmed ? 1.69f : low ? 2.85f : 1.59f);
                            var axis = new Vector3(-dz, 0, dx) * (span * (.79f + .45f * Next(ref seed)));
                            float lean = low ? .94f : .44f;
                            var tip = root + new Vector3(lean * dx + sweep, 1, lean * dz + .09f) * h;
                            float tone = light * (.73f + Next(ref seed) * .56f);
                            var c = tint * (trimmed ? .62f + .38f * tone : low ? tone * .91f : tone);
                            positions[n] = root - axis;
                            positions[n + 1] = root + axis;
                            positions[n + 2] = tip;
                            colors[n] = c * (trimmed ? .68f : .46f);
                            colors[n + 1] = c * (trimmed ? .74f : .59f);
                            // Tip alpha staggers the fade across neighboring stems.
                            c *= trimmed ? .99f : 1.22f;
                            c.a = low ? .8f + .2f * Next(ref seed) : Next(ref seed);
                            colors[n + 2] = c;
                            bend[n] = bend[n + 1] = Vector4.zero;
                            bend[n + 2] = tip - root;
                            n += 3;
                        }
                    }
                for (int ring = 0; ring < Rings; ++ring)
                    n = AddSprays(map, x, z, n, ring);
                mesh.Clear(false);
                if (n == 0)
                    return;
                mesh.SetVertices(positions, 0, n);
                mesh.SetColors(colors, 0, n);
                mesh.SetUVs(0, bend, 0, n);
                mesh.SetTriangles(indices, 0, n, 0);
            }
        }
    }
}
#endif
