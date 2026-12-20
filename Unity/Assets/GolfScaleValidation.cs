#if UNITY_EDITOR
using UnityEditor;
using UnityEditor.Build;
using UnityEditor.Build.Reporting;
using UnityEngine;

namespace SwingScope
{
    // Exercise the imported mesh, placement code and cameras before exporting any player.
    public sealed class GolfScaleValidation : IPreprocessBuildWithReport
    {
        public int callbackOrder => 0;
        public void OnPreprocessBuild(BuildReport report) => Validate();

        [MenuItem("SwingScope/Validate golf scale")]
        public static void Validate()
        {
            var style = AssetDatabase.LoadAssetAtPath<LinksStyle>("Assets/Tour/LinksStyle.asset");
            if (!style || !style.library || !style.library.ball)
                throw new BuildFailedException("Missing playable golf ball in LinksStyle.");
            var root = new GameObject("Scale check") { hideFlags = HideFlags.HideAndDontSave };
            try
            {
                var ball = Object.Instantiate(style.library.ball, root.transform, false);
                CheckBall(ball.transform, 1);
                CheckBall(ball.transform, PebbleCourse.Yard);
                CheckMap(root.transform, 408, 700, embeddedCourse: true);
                CheckMap(root.transform, 500, 900, practice: true);
                CheckMap(root.transform, 450, 900);
                CheckTurfSurface(new[] { -1f, -.5f, 0f }, new[] { -2f, -1.5f, -1f }, 1);
                CheckTurfSurface(new[] { 985.5f, 1005.5f, 1006.5f }, new[] { 1368.5f, 1372.5f, 1392.5f },
                                 PebbleCourse.Yard);
                CheckRenderedCourse(style);
                Debug.Log("Golf scale verified for both ball units and all three map formats.");
            }
            finally
            {
                Object.DestroyImmediate(root);
            }
        }

        // Independent centroids catch wrong row orientation, using a flat
        // step on the coastal grid, and switching to bilinear interpolation.
        static void CheckTurfSurface(float[] east, float[] south, float yard)
        {
            int width = east.Length;
            var grid = new Vector3[width * south.Length];
            var cover = new Vector3[grid.Length];
            for (int i = 0; i < grid.Length; ++i)
            {
                grid[i] = new Vector3(east[i % width], i * i * .13f, -south[i / width]);
                cover[i].z = (i + 1) * yard;
            }
            var surface = new TurfSurface(new(east), new(south), grid, cover, (x, z) => Vector4.zero, -9, yard);
            void Check(int a, int b, int c)
            {
                var center = (grid[a] + grid[b] + grid[c]) / 3;
                var grass = surface.Sample(center.x, center.z);
                float distance = 1 + (a + b + c) / 3f;
                if (!(Mathf.Abs(grass.x - center.y) < .002f && Mathf.Abs(grass.y - distance) < .002f))
                    throw new BuildFailedException($"Grass missed triangle at {center}.");
            }
            for (int row = 1; row < south.Length; ++row)
                for (int col = 1; col < width; ++col)
                {
                    int i = row * width + col;
                    Check(i - width - 1, i - width, i - 1);
                    Check(i - 1, i - width, i);
                }
        }

        // Exercise both triangular halves, changing grid spacing and the
        // water floor at the seventh. Follow the mesh indices independently
        // so even a change to the diagonal will break the check.
        static void CheckRenderedCourse(LinksStyle style)
        {
            var course = new LinksTerrain(LinksStyle.Layout.Course, PebbleCourse.Load());
            var land = new Mesh();
            var water = new Mesh();
            try
            {
                course.Build(land, water, new() { 985.5f, 1005.5f, 1009.5f, 1010.5f, 1030.5f },
                             new() { 1368.5f, 1372.5f, 1392.5f, 1465.5f, 1510.5f },
                             System.Array.Empty<CoveModel.Tree>(), style.DaylightRay);
                var vertices = land.vertices;
                var indices = land.triangles;
                for (int i = 0; i < indices.Length; i += 3)
                {
                    var p = (vertices[indices[i]] + vertices[indices[i + 1]] + vertices[indices[i + 2]]) / 3;
                    var contact = course.RenderedPoint(p.x, p.z);
                    if (!(Vector3.Distance(p, contact) < .002f))
                        throw new BuildFailedException($"Turf contact missed the rendered triangle at {p}.");
#if UNITY_WEBGL
                    p.y = Mathf.Max(p.y, course.water);
                    var floor = course.CameraGround(p.x, -p.z);
                    if (!(Vector3.Distance(p, floor) < .002f))
                        throw new BuildFailedException($"Course camera lost the rendered surface at {p}.");
#endif
                }
                Debug.Log($"Turf contact verified on {indices.Length / 3} shoreline triangles.");
            }
            finally
            {
                Object.DestroyImmediate(land);
                Object.DestroyImmediate(water);
            }
        }

        static void CheckBall(Transform ball, float metresPerUnit)
        {
            GolfScale.PlaceBall(ball, Vector3.zero, metresPerUnit);
            var renderers = ball.GetComponentsInChildren<MeshRenderer>();
            if (renderers.Length == 0)
                throw new BuildFailedException("The golf ball has no visible mesh.");
            var bounds = renderers[0].bounds;
            foreach (var renderer in renderers)
                bounds.Encapsulate(renderer.bounds);
            var mm = bounds.size * (1000 * metresPerUnit);
            // The dimpled shell falls just inside the nominal sphere at the axes.
            for (int i = 0; i < 3; i++)
                if (!(Mathf.Abs(mm[i] - 42.67f) < .25f))
                    throw new BuildFailedException($"Expected a 42.67 mm ball, measured {mm:F3} mm.");
            var centre = bounds.center * (1000 * metresPerUnit);
            if (!(Vector3.Distance(centre, Vector3.up * 21.335f) < .1f))
                throw new BuildFailedException($"Ball centre should be one radius above turf, got {centre:F3} mm.");
        }

        static void CheckMap(Transform root, int width, int height, bool practice = false,
                             bool embeddedCourse = false)
        {
            var map = new LinksMap();
            try
            {
                const float span = 360;
                map.Update(root, 0, Vector3.zero, Vector3.forward, span, practice, embeddedCourse);
                var camera = root.GetComponentInChildren<Camera>();
                var rect = new Rect(0, 0, width, height);
                if (map.Image.width != width || map.Image.height != height)
                    throw new BuildFailedException($"Unexpected yardage map size. Expected {width} x {height}.");
                foreach (var axis in new[] { Vector3.right, Vector3.forward })
                {
                    var world = axis * 20;
                    var uv = camera.WorldToViewportPoint(world);
                    var pixel = new Vector2(uv.x * width, (1 - uv.y) * height);
                    if (!(Mathf.Abs(Vector2.Distance(pixel, rect.center) - 20 * height / span) < .01f &&
                          Vector2.Distance(pixel, map.Plot(rect, world)) < .01f &&
                          Vector3.Distance(world, map.Point(rect, pixel)) < .01f))
                        throw new BuildFailedException($"Map projection or tap scale mismatch at {width} x {height}.");
                }
            }
            finally
            {
                var camera = root.GetComponentInChildren<Camera>();
                if (camera) Object.DestroyImmediate(camera.gameObject);
                if (map.Image) Object.DestroyImmediate(map.Image);
            }
        }
    }
}
#endif
