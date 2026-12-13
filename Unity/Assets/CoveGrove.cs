using System.Collections.Generic;
using UnityEngine;

namespace SwingScope
{
    // Build a grove in one mesh, with the same anchors as the overhead map.
    // Each winding trunk has a low fork and overlapping, wind-shaped crowns.
    sealed class CoveGrove
    {
        readonly System.Random random = new System.Random(411);
        readonly List<Vector3> vertices = new List<Vector3>();
        readonly List<int>[] faces = { new List<int>(), new List<int>(), new List<int>(), new List<int>() };
        float Next() => (float)random.NextDouble();

        void Branch(Vector3 start, Vector3 end, float radius)
        {
            int first = vertices.Count;
            var axis = (end - start).normalized;
            var u = Vector3.Cross(axis, Vector3.forward).normalized * radius;
            var v = Vector3.Cross(axis, u);
            for (int i = 0; i < 6; i++)
            {
                float a = i * Mathf.PI / 3;
                var offset = Mathf.Cos(a) * u + Mathf.Sin(a) * v;
                vertices.Add(start + offset);
                vertices.Add(end + offset * .55f);
                int left = first + 2 * i, right = first + 2 * ((i + 1) % 6);
                faces[0].AddRange(new[] { left, right, left + 1, right, right + 1, left + 1 });
            }
        }

        void Crown(Vector3 center, Vector3 radius, int color)
        {
            const int sides = 8;
            int first = vertices.Count;
            vertices.Add(center - Vector3.up * radius.y);
            for (int ring = -1; ring <= 1; ring++)
            for (int i = 0; i < sides; i++)
            {
                float a = (i + .43f * ring) * (2 * Mathf.PI / sides);
                float size = (ring == 0 ? 1 : .73f) * (.81f + Next() * .38f);
                var p = new Vector3(Mathf.Cos(a) * size, ring * .62f + Next() * .2f, Mathf.Sin(a) * size);
                vertices.Add(center + Vector3.Scale(p, radius));
            }
            int top = vertices.Count;
            vertices.Add(center + Vector3.up * radius.y);
            for (int i = 0; i < sides; i++)
            {
                int a = first + 1 + i, b = first + 1 + (i + 1) % sides;
                faces[color].AddRange(new[] { first, a, b });
                for (int j = 0; j < 2; j++, a += sides, b += sides)
                    faces[color].AddRange(new[] { a, a + sides, b, b, a + sides, b + sides });
                faces[color].AddRange(new[] { a, top, b });
            }
        }

        public Mesh Build(CoveModel.Tree[] trees)
        {
            foreach (var tree in trees)
            {
                var foot = new Vector3(tree.x, tree.y - .3f, tree.z);
                float h = tree.h, w = tree.w;
                var fork = foot + new Vector3(.14f * w, .35f * h, 0);
                Branch(foot, fork, h * .034f);
                float turn = Next() * 6.28f;
                for (int j = 0; j < 7; j++)
                {
                    float a = turn + j * 2.4f;
                    float spread = j == 0 ? 0 : w * (.54f + Next() * .54f);
                    float y = j == 0 ? .86f : .57f + Next() * .22f;
                    var center = foot + new Vector3(Mathf.Cos(a) * spread + .18f*w, h*y, Mathf.Sin(a)*spread);
                    Branch(fork, center, h * .016f);
                    Crown(center, new Vector3(.82f*w, h*(.11f+.07f*Next()), .74f*w),
                        j == 0 ? 3 : (y < .65f ? 1 : 2));
                }
            }
            var mesh = new Mesh { name = "Cypress grove", indexFormat = UnityEngine.Rendering.IndexFormat.UInt32, subMeshCount = faces.Length };
            mesh.SetVertices(vertices);
            for (int i = 0; i < faces.Length; i++) mesh.SetTriangles(faces[i], i);
            mesh.RecalculateNormals();
            return mesh;
        }
    }
}
