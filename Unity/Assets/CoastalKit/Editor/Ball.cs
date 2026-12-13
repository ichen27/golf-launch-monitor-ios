using UnityEngine;
using System.Collections.Generic;
using static UnityEngine.Mathf;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        static GameObject Ball(Material shell)
        {
            // Subdivide an icosahedron, then sink a circular cup into each dual cell.
            // Shared cell borders keep the shell closed, including the twelve pentagons.
            var points = new List<Vector3>();
            var cells = new Dictionary<Vector3, List<int>>();
            var colors = new List<Color32>();
            var triangles = new List<int>();
            int Vertex(Vector3 p, float value)
            {
                points.Add(.5f * p);
                colors.Add(Color.white * value);
                return points.Count - 1;
            }
            void Grid(Vector3 a, Vector3 b, Vector3 c)
            {
                const int frequency = 6;
                Vector3 P(int i, int j) => (a * (frequency - i - j) + b * i + c * j).normalized;
                for (int i = 0; i < frequency; i++)
                    for (int j = 0; j < frequency - i; j++)
                    {
                        Face(P(i, j), P(i + 1, j), P(i, j + 1));
                        if (i + j < frequency - 1)
                            Face(P(i + 1, j), P(i + 1, j + 1), P(i, j + 1));
                    }
            }
            void Face(Vector3 a, Vector3 b, Vector3 c)
            {
                int corner = Vertex((a + b + c).normalized, 1);
                foreach (var key in new[] { a, b, c })
                {
                    if (!cells.TryGetValue(key, out var list))
                        cells.Add(key, list = new List<int>());
                    list.Add(corner);
                }
            }
            float phi = (1 + Sqrt(5)) * .5f;
            var v = new List<Vector3>();
            foreach (int x in new[] { -1, 1 })
                foreach (int y in new[] { -1, 1 })
                {
                    v.Add(new Vector3(x, y * phi, 0).normalized);
                    v.Add(new Vector3(y * phi, 0, x).normalized);
                    v.Add(new Vector3(0, x, y * phi).normalized);
                }
            for (int a = 0; a < 12; a++)
                for (int b = a + 1; b < 12; b++)
                    for (int c = b + 1; c < 12; c++)
                        if (Vector3.Dot(v[a], v[b]) > 0 && Vector3.Dot(v[b], v[c]) > 0 &&
                            Vector3.Dot(v[c], v[a]) > 0)
                            Grid(v[a], v[b], v[c]);
            if (cells.Count != 362)
                throw new System.InvalidOperationException("Ball topology");
            foreach (var cell in cells)
            {
                Vector3 n = cell.Key;
                var ring = cell.Value;
                Vector3 axis = Vector3.Cross(n, Abs(n.y) < .9f ? Vector3.up : Vector3.right).normalized;
                Vector3 other = Vector3.Cross(n, axis);
                float Angle(int i) => Atan2(Vector3.Dot(points[i], other), Vector3.Dot(points[i], axis));
                ring.Sort((a, b) => Angle(a).CompareTo(Angle(b)));
                int count = ring.Count;
                int core = Vertex(n * .992f, .88f);
                int previous = -1;
                for (int j = 0; j < 3; j++)
                {
                    int start = points.Count;
                    for (int i = 0; i < count * 2; i++)
                    {
                        int a = ring[i / 2], b = ring[((i + 1) / 2) % count];
                        var dir = Vector3.ProjectOnPlane(points[a] + points[b], n).normalized;
                        float r = j == 0 ? .039f : j == 1 ? .071f : .082f;
                        float depth = j == 0 ? .006f : j == 1 ? .001f : 0;
                        Vertex((n + dir * r).normalized * (1 - depth), j == 0 ? .9f : j == 1 ? .97f : 1);
                    }
                    for (int i = 0; i < count * 2; i++)
                    {
                        int k = (i + 1) % (count * 2);
                        if (j == 0)
                            triangles.AddRange(new[] { core, start + i, start + k });
                        else
                            triangles.AddRange(new[] { previous + i, start + i, start + k, previous + i,
                                                       start + k, previous + k });
                        if (j == 2 && i % 2 == 0)
                        {
                            int a = ring[i / 2], b = ring[(i / 2 + 1) % count];
                            triangles.AddRange(new[] { start + i, a, start + k, start + k, a, b, start + k, b,
                                                       start + (i + 2) % (count * 2) });
                        }
                    }
                    previous = start;
                }
            }
            var mesh = new Mesh();
            mesh.SetVertices(points);
            mesh.SetColors(colors);
            mesh.SetTriangles(triangles, 0);
            mesh.RecalculateNormals();
            var go = new GameObject("Pearl Ball");
            Part(go, "Shell", mesh, shell);
            go.transform.localScale = Vector3.one * (.04267f / .9144f);
            return Finish(go);
        }
    }
}
