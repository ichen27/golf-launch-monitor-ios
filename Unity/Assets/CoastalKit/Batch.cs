using System.Collections.Generic;
using UnityEngine;
using UnityEngine.Rendering;

namespace SwingScope.Coastal
{
    // Split by material so the opaque bark and stone don't pay for foliage overdraw.
    public sealed class Batch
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
        public void Limb(Vector3 a, Vector3 b, float root, float tip)
        {
            int sides = root > .18f ? 10 : 5;
            var axis = (b - a).normalized;
            var side = Vector3.Cross(axis, Vector3.forward).normalized;
            var across = Vector3.Cross(axis, side);
            for (int j = 0; j <= sides; j++)
            {
                float t = j / (float)sides;
                var d = side * Mathf.Cos(t * 6.283f) + across * Mathf.Sin(t * 6.283f);
                int i = Count;
                Add(a + d * root - axis * root * .5f, Color.white, t, 0);
                Add(b + d * tip + axis * tip * .6f, Color.white, t, Vector3.Distance(a, b) * .65f);
                if (j > 0)
                    Quad(i - 2, i, i + 1, i - 1);
            }
        }

        public void Bough(Vector3 root, Vector3 end, float width, Color tint)
        {
            var axis = (end - root).normalized;
            var side = Vector3.Cross(axis, Vector3.up).normalized;
            for (int j = 0; j < 3; j++)
            {
                var s = Quaternion.AngleAxis(j * 60f, axis) * side * width;
                int i = Count;
                Add(root - s, tint * .53f, 0, 0);
                Add(root + s, tint * .53f, 1, 0);
                Add(end + s, tint, 1, 1);
                Add(end - s, tint, 0, 1);
                Quad(i, i + 1, i + 2, i + 3);
            }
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

}
