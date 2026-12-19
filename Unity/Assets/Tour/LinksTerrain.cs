using System;
using System.IO;
using System.IO.Compression;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.Rendering;

namespace SwingScope
{
    // Map samples use (east, south). World positions use (east, up, north).
    // Pebble is in metres, both practice maps are in yards.
    internal sealed class LinksTerrain
    {
        readonly byte[] field;
        readonly int width, height;
        readonly PebbleCourse course;
        readonly CoveModel range;
        public readonly bool pins;
        public readonly float water;
        public readonly LinksStyle.Layout layout;
        public bool Course => course != null;
#if !UNITY_WEBGL || UNITY_EDITOR
        public TurfSurface Surface { get; private set; }
        Vector3 tee, forward;

        // The fourth contour is water on the ranges but a tee box on
        // Pebble. Normalize the meaning at the visual boundary, never in
        // Cuts(), which also determines physical surface elevation.
        Vector4 BladeCuts(float x, float z)
        {
            Vector4 cut = Cuts(x, z);
            if (Course)
            {
                cut /= PebbleCourse.Yard;
                cut.z = Mathf.Min(cut.z, cut.w);
                cut.w = (Surface.Sample(x, z).x - water) / PebbleCourse.Yard;
            }
            float yard = Surface.yard;
            float dx = (x - tee.x) / yard, dz = (z - tee.z) / yard;
            float along = dx * forward.x + dz * forward.z;
            float across = dx * forward.z - dz * forward.x;
            float deck = new Vector2(.87f * across, .66f * along).magnitude - 2.64f;
            // Only the practice fields have a manufactured apron. On a
            // measured hole use every surveyed tee and the actual fairway.
            if (!Course && along >= -4 && along < 28)
            {
                float margin = Mathf.Abs(across) - (2.42f + .33f * Mathf.Max(0, along));
                cut.z = Mathf.Lerp(margin, cut.z, Blend(11, 28, along));
            }
            cut.z = Mathf.Min(deck, cut.z);
            return cut;
        }
#endif
        public LinksTerrain(LinksStyle.Layout layout, PebbleCourse course = null, CoveModel range = null)
        {
            this.layout = layout;
            this.course = course;
            this.range = range;
            pins = layout == LinksStyle.Layout.Pins;
            water = Course ? 1 : pins ? -13 : -9;
            width = Course ? course.width : 400;
            height = Course ? course.height : 720;
            field = new byte[checked(width * height * 4)];
            var asset = Resources.Load<TextAsset>("Links" + layout);
            using var input = new GZipStream(new MemoryStream(asset.bytes), CompressionMode.Decompress);
            for (int pos = 0; pos < field.Length;)
            {
                int n = input.Read(field, pos, field.Length - pos);
                if (n == 0)
                    throw new InvalidDataException("Incomplete terrain contours for " + layout);
                pos += n;
            }
        }
#if UNITY_WEBGL && !UNITY_EDITOR
        public bool ReplayPlane { get; set; }

        // Keep 1 m surface boundaries even where distant terrain uses a coarse
        // mesh. A 20 m triangle alone can miss an entire bunker or green.
        public void BindContours(Material land)
        {
            if (Mathf.Max(width, height) > SystemInfo.maxTextureSize)
                return; // Older GPUs can still show the mesh's interpolated cuts.
            var cuts = new Texture2D(width, height, TextureFormat.RGBA32, false, true)
            {
                name = "Course contours", wrapMode = TextureWrapMode.Clamp
            };
            cuts.LoadRawTextureData(field);
            cuts.Apply(false, true);
            land.SetTexture("_ArcCuts", cuts);
            land.SetVector("_ArcScale", new Vector4(1f / width, -1f / height, 0, 0));
        }

#endif
#if UNITY_WEBGL
        List<float> eastAxis, southAxis;

        // The full-resolution elevation can dip under a long triangle on a
        // cliff far from the active hole. Follow the same diagonal as Build.
        public Vector3 CameraGround(float east, float south)
        {
            static int Lower(List<float> axis, float at)
            {
                int i = axis.BinarySearch(at);
                return Mathf.Clamp(i < 0 ? ~i - 1 : i, 0, axis.Count - 2);
            }
            int x = Lower(eastAxis, east), y = Lower(southAxis, south);
            float u = Mathf.InverseLerp(eastAxis[x], eastAxis[x + 1], east);
            float v = Mathf.InverseLerp(southAxis[y], southAxis[y + 1], south);
            float H(int col, int row) => At(eastAxis[col], -southAxis[row]).y;
            float topRight = H(x + 1, y), bottomLeft = H(x, y + 1);
            float floor = u + v <= 1
                ? (1 - u - v) * H(x, y) + u * topRight + v * bottomLeft
                : (u + v - 1) * H(x + 1, y + 1) + (1 - v) * topRight + (1 - u) * bottomLeft;
            return new Vector3(east, Mathf.Max(floor, water), -south);
        }
#endif
        Vector4 Read(int i) => new Vector4(field[i] - 128, field[i + 1] - 128, field[i + 2] - 128,
                                           field[i + 3] - 128);
        public Vector4 Cuts(float x, float z)
        {
            float u = Mathf.Clamp((Course ? x : (x + 100) * 2) - .5f, 0, width - 1.001f);
            float v = Mathf.Clamp((Course ? -z : (340 - z) * 2) - .5f, 0, height - 1.001f);
            int i = ((int)u + (int)v * width) * 4;
            float a = u - (int)u;
            int j = i + width * 4;
            return Vector4.LerpUnclamped(Vector4.LerpUnclamped(Read(i), Read(i + 4), a),
                                         Vector4.LerpUnclamped(Read(j), Read(j + 4), a), v - (int)v) /
                   32;
        }
        static float Blend(float a, float b, float t) => Mathf.SmoothStep(0, 1, Mathf.InverseLerp(a, b, t));

        float Banks(float x, float z)
        {
            float u = Mathf.Clamp((x + 100) * .5f, 0, 99.999f), v = Mathf.Clamp((340 - z) * .5f, 0, 179.999f);
            int i = (int)u + 101 * (int)v;
            var h = range.heights;
            return Mathf.Lerp(Mathf.Lerp(h[i], h[i + 1], u - (int)u),
                              Mathf.Lerp(h[i + 101], h[i + 102], u - (int)u), v - (int)v);
        }

        public Vector3 At(float x, float z) => new Vector3(x, Height(x, z, Cuts(x, z)), z);
        public Vector3 At(Vector2 point) => At(point.x, -point.y);
        // Place visible objects on the triangles actually drawn. Between grid
        // vertices the smooth height field can miss a sloping lie by a ball or more.
        // Keep At/Height for generating the grid and for the flight reference.
        public Vector3 RenderedPoint(float x, float z)
        {
#if !UNITY_WEBGL || UNITY_EDITOR
            if (Surface != null && Surface.Contains(x, z, 0))
                return new Vector3(x, Surface.Sample(x, z).x, z);
#endif
            return At(x, z);
        }

        public float Height(float x, float z, Vector4 cut)
        {
#if UNITY_WEBGL && !UNITY_EDITOR
            // Arc Lab's supplied range traces use a level plane, even on a mismatched landing lie.
            if (layout == LinksStyle.Layout.Range && ReplayPlane)
                return 0;
#endif
            float turf = Blend(0, 3.8f, cut.x);
            float sand = LinksStyle.Bunker(1 + cut.y * .22f, x, z) * Blend(-.3f, .55f, cut.x);
            float folds = .49f * Mathf.Sin(.19f * x + .057f * z) + .38f * Mathf.Sin(.22f * z - .068f * x);
            if (Course)
            {
                float h = course.Elevation(new Vector2(x, -z));
                // Keep the measured slopes and protected tees and greens. Small
                // relief around sand and in the rough is presentation only.
                return h + Blend(1.35f, 3.5f, h) * Blend(-.5f, 1.2f, cut.w) *
                               (sand + .33f * folds * turf * Blend(-1, 3, cut.z) * Blend(0, 3, cut.y));
            }
            float fan = Blend(3, 26, z + Mathf.Abs(x) * .48f);
            // Roll away immediately beyond the level tee so the near flags clear the lip.
            float descent = 1 - Mathf.Exp(-.067f * Mathf.Max(0, z - 2.5f));
            float valley = -(pins ? 10.6f : 7.4f) * descent + 5.65f * Blend(65, 322, z);
            float side = Blend(26, 78, Mathf.Abs(x));
            float banks = pins ? side * (5 + 2 * folds) : Banks(x, z);
            float y = valley + fan * (banks + turf * folds * (.7f + side) + .32f * (1 - turf) + sand);
            // A larger drop on the ocean side, a rounded bank at the pond.
            if (cut.w < 3.95f)
                y = Mathf.Lerp(water - 1.3f, y, Blend(-2.2f, 3.95f, cut.w));
            return y;
        }

        // Signed contour bytes saturate just below four scene units. Seed from
        // the reliable part of that band and extend only the visual distance
        // outside greens and fairways. Leave the original signed cuts intact.
        void ExtendRoughDistance(Vector3[] grid, Vector4[] cuts, Vector3[] cover, int width)
        {
            const float seedBand = 3.5f, limit = 24f;
            for (int i = 0; i < grid.Length; i++)
            {
                float edge = Mathf.Min(cuts[i].x, cuts[i].z);
                // Only the coastal course stores maintained tee contours in W.
                if (Course)
                    edge = Mathf.Min(edge, cuts[i].w);
                cover[i].z = edge <= seedBand ? Mathf.Max(0, edge) : limit;
            }

            // A forward and reverse chamfer sweep in the horizontal plane.
            // The course grid coarsens from 1 to 20 m, and the replay has
            // large horizon cells. A fixed pixel cost would compress the cuts.
            void Visit(int to, int from)
            {
                float d = cover[from].z;
                if (d >= cover[to].z) return;
                float dx = grid[to].x - grid[from].x, dz = grid[to].z - grid[from].z;
                cover[to].z = Mathf.Min(cover[to].z, d + Mathf.Sqrt(dx * dx + dz * dz));
            }

            void Sweep(int step)
            {
                for (int k = 0; k < grid.Length; k++)
                {
                    int i = step > 0 ? k : grid.Length - 1 - k;
                    if (cover[i].z <= seedBand) continue;
                    int col = k % width;
                    if (col > 0) Visit(i, i - step);
                    if (k < width) continue;
                    int prev = i - step * width;
                    Visit(i, prev);
                    if (col > 0) Visit(i, prev - step);
                    if (col + 1 < width) Visit(i, prev + step);
                }
            }
            Sweep(1);
            Sweep(-1);
        }

        // All mapped layouts use the same indexed ground, shadow and surf channels.
        // The axis spacing is denser at the active hole and around the tee.
        public void Build(Mesh ground, Mesh sea, List<float> xs, List<float> ys, CoveModel.Tree[] trees,
                          Vector3 daylightRay, Vector3? teePosition = null, Vector3? direction = null)
        {
#if UNITY_WEBGL
            eastAxis = xs;
            southAxis = ys;
#endif
            int w = xs.Count, h = ys.Count;
            var grid = new Vector3[w * h];
            var cuts = new Vector4[grid.Length];
            var waves = new Vector3[grid.Length];
            var depths = new Vector2[grid.Length];
            var cover = new Vector3[grid.Length];
            var indices = new int[(w - 1) * (h - 1) * 6];
            int t = 0;
            for (int row = 0; row < h; row++)
                for (int col = 0; col < w; col++)
                {
                    int i = col + row * w;
                    float x = xs[col], z = -ys[row];
                    var cut = cuts[i] = Cuts(x, z);
                    float y = Height(x, z, cut);
                    grid[i] = new Vector3(x, y, z);
                    float edge;
                    if (Course)
                    {
                        edge = y > water ? 0 : Mathf.Max(0, water - y) * 28;
                        if (y <= water && (course.Elevation(new Vector2(x + 4, -z)) > water ||
                                           course.Elevation(new Vector2(x - 4, -z)) > water ||
                                           course.Elevation(new Vector2(x, -z + 4)) > water ||
                                           course.Elevation(new Vector2(x, -z - 4)) > water))
                            edge = 3;
                    }
                    else
                        edge = cut.w <= -3.9f ? 44 : Mathf.Max(0, -cut.w * 3);
                    // The range contour is an enclosed pond. Carry its tag across
                    // the sloping bank so the transition lies under dry ground.
                    // The extended horizon vertices keep the ocean treatment.
                    bool pond = layout == LinksStyle.Layout.Range && cut.w < 3.95f;
                    depths[i] = new Vector2(edge, pond ? 1 : 0);
                    waves[i] = new Vector3(col == 0       ? -3700
                                           : col == w - 1 ? 6000
                                                          : x,
                                           water,
                                           row == 0       ? 3700
                                           : row == h - 1 ? -6000
                                                          : z);
                    if (row == 0 || col == 0)
                        continue;
                    indices[t++] = i - w - 1;
                    indices[t++] = i - w;
                    indices[t++] = i - 1;
                    indices[t++] = i - 1;
                    indices[t++] = i - w;
                    indices[t++] = i;
                }

            ExtendRoughDistance(grid, cuts, cover, w);
#if !UNITY_WEBGL || UNITY_EDITOR
            tee = teePosition ?? Vector3.zero;
            forward = direction ?? Vector3.forward;
            Surface = new TurfSurface(xs, ys, grid, cover, BladeCuts, water, Course ? PebbleCourse.Yard : 1);
#endif

            void Shade(float x, float z, float radius, bool cast)
            {
                int first = xs.BinarySearch(x - radius), top = ys.BinarySearch(-z - radius);
                for (int r = top < 0 ? ~top : top; r < h && ys[r] <= -z + radius; r++)
                    for (int c = first < 0 ? ~first : first; c < w && xs[c] <= x + radius; c++)
                    {
                        float dx = xs[c] - x, dz = ys[r] + z;
                        float shade = 1 - (dx * dx + dz * dz) / (radius * radius);
                        int i = r * w + c;
                        if (cast)
                            cover[i].x = Mathf.Max(cover[i].x, shade);
                        else
                            cover[i].y = Mathf.Max(cover[i].y, shade);
                    }
            }
            // Match the far canopy shadows to the daylight angle used by the near meshes.
            Vector3 crownOffset = daylightRay * (.83f / -daylightRay.y);
            foreach (var tree in trees)
            {
                Shade(tree.x, tree.z, tree.w * 1.23f, false);
                Shade(tree.x + crownOffset.x * tree.h, tree.z + crownOffset.z * tree.h, tree.w * 1.54f, true);
            }
            ground.Clear();
            ground.indexFormat = IndexFormat.UInt32;
            ground.vertices = grid;
            ground.SetUVs(1, cover);
            ground.SetUVs(2, cuts);
            ground.triangles = indices;
            ground.RecalculateNormals();
            sea.Clear();
            sea.indexFormat = IndexFormat.UInt32;
            sea.vertices = waves;
            sea.uv = depths;
            sea.triangles = indices;
        }
    }
}
