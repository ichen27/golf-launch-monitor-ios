using System.Collections.Generic;
using System.Linq;
using UnityEngine;
using UnityEngine.Rendering;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        PebbleCourse coast;
        GameObject coastline;
        Mesh terrain, sea, pines;
        Material coastSky, landMaterial, seaMaterial;
        Texture2D charts;
        Transform flag, teeMarkers;
        bool daylight, aerial;
        int builtHole = -1;

        void LoadCoast()
        {
            if (coast != null)
                return;
            coast = PebbleCourse.Load();
            charts = Resources.Load<Texture2D>("PebbleMaps");
            coastline = new GameObject("Pebble Beach");
            coastline.transform.SetParent(transform, false);
            group = coastline.transform;
            coastSky = new Material(Resources.Load<Shader>("PebbleSky"));
            landMaterial = new Material(Resources.Load<Shader>("PebbleLand"));
            landMaterial.mainTexture = Resources.Load<Texture2D>("PebbleTurf");
            seaMaterial = new Material(Resources.Load<Shader>("PebbleSea"));
            terrain = Layer("Monterey Peninsula", landMaterial);
            sea = Layer("Pacific", seaMaterial);
            flag = new GameObject("Hole").transform;
            flag.SetParent(group, false);
            group = flag;
            Shape(PrimitiveType.Cylinder, Vector3.up * 1.45f, new Vector3(.067f, 1.45f, .067f), "#fffeed");
            Shape(PrimitiveType.Cube, new Vector3(.52f, 2.58f, 0), new Vector3(1.05f, .65f, .04f), "#ff512e");
            teeMarkers = new GameObject("Blue tees").transform;
            teeMarkers.SetParent(coastline.transform, false);
            group = teeMarkers;
            foreach (int side in new[] { -1, 1 })
                Shape(PrimitiveType.Sphere, Vector3.right * (side * 2.5f) + Vector3.up * .12f,
                      Vector3.one * .32f, "#1663d9");
            group = null;
        }

        Mesh Layer(string label, Material material)
        {
            var go = new GameObject(label);
            go.transform.SetParent(group, false);
            var mesh = new Mesh { name = label, indexFormat = IndexFormat.UInt32 };
            go.AddComponent<MeshFilter>().sharedMesh = mesh;
            go.AddComponent<MeshRenderer>().sharedMaterial = material;
            return mesh;
        }

        // A continuous grid retains 1 m detail around this hole and coarsens toward the horizon.
        static List<float> Axis(float lo, float hi, int size)
        {
            var values = new List<float>();
            for (int i = 0; i < size;)
            {
                values.Add(i + .5f);
                float gap = Mathf.Max(lo - i, i - hi);
                i += gap < 65 ? 1 : gap < 180 ? 4 : 20;
            }
            return values;
        }

        void BuildHole()
        {
            if (builtHole == round.number)
                return;
            builtHole = round.number;
            var points = Hole.route;
            float left = points.Min(p => p.x), right = points.Max(p => p.x);
            float top = points.Min(p => p.y), bottom = points.Max(p => p.y);
            var xs = Axis(left, right, coast.width);
            var ys = Axis(top, bottom, coast.height);
            var vertices = new Vector3[xs.Count * ys.Count];
            var water = new Vector3[vertices.Length];
            var depths = new Vector2[vertices.Length];
            int[] indices = new int[6 * (xs.Count - 1) * (ys.Count - 1)];
            int t = 0;
            for (int y = 0; y < ys.Count; y++)
                for (int x = 0; x < xs.Count; x++)
                {
                    var pos = new Vector2(xs[x], ys[y]);
                    int i = y * xs.Count + x;
                    vertices[i] = coast.Ground(pos);
                    float edge = vertices[i].y > 1 ? 0
                                 : coast.Elevation(pos + Vector2.up * 3) > 1 ||
                                         coast.Elevation(pos - Vector2.up * 3) > 1 ||
                                         coast.Elevation(pos + Vector2.right * 3) > 1 ||
                                         coast.Elevation(pos - Vector2.right * 3) > 1
                                     ? 1
                                     : 4;
                    depths[i] = new Vector2(edge, 0);
                    water[i] = new Vector3(x == 0              ? -3700
                                           : x == xs.Count - 1 ? 6000
                                                               : pos.x,
                                           1,
                                           y == 0              ? 3700
                                           : y == ys.Count - 1 ? -6000
                                                               : -pos.y);
                    if (x == xs.Count - 1 || y == ys.Count - 1)
                        continue;
                    int j = i + xs.Count;
                    indices[t++] = i;
                    indices[t++] = i + 1;
                    indices[t++] = j;
                    indices[t++] = j;
                    indices[t++] = i + 1;
                    indices[t++] = j + 1;
                }
            terrain.Clear();
            terrain.vertices = vertices;
            terrain.triangles = indices;
            terrain.RecalculateNormals();
            sea.Clear();
            sea.vertices = water;
            sea.uv = depths;
            sea.triangles = indices;
            if (pines)
            {
                Destroy(coastline.transform.Find("Windward cypress").gameObject);
                Destroy(pines);
            }
            group = coastline.transform;
            pines = Grove(coast.trees
                              .Where(a => a.x >= left - 160 && a.x <= right + 160 && -a.z >= top - 160 &&
                                          -a.z <= bottom + 160)
                              .ToArray());
            group = null;
            flag.position = coast.Ground(Hole.Pin);
            teeMarkers.position = coast.Ground(Hole.Tee);
            teeMarkers.rotation = Quaternion.LookRotation(Horizontal((Hole.route[1] - Hole.Tee).normalized));
            foreach (Transform marker in teeMarkers)
            {
                var point = marker.position;
                point.y = coast.Elevation(new Vector2(point.x, -point.z)) + .12f;
                marker.position = point;
            }
        }

        static Vector3 Horizontal(Vector2 d) => new Vector3(d.x, 0, -d.y);

        void Address()
        {
            var origin = coast.Ground(round.pos);
            var forward = Horizontal(heading);
            ball.position = origin + Vector3.up * .09f;
            ball.localScale = Vector3.one * .18f;
            trace.positionCount = 0;
            trace.widthMultiplier = .105f;
            flag.rotation = Quaternion.LookRotation(forward);
            eye.fieldOfView = aerial ? 51 : 43;
            eye.transform.position =
                origin - forward * (aerial ? 29 : 5.8f) + Vector3.up * (aerial ? 60 : 2.15f);
            if (aerial)
                eye.transform.LookAt(origin + forward * 46);
            else
            {
                // Keep the ball above the controls even on an uphill lie.
                var cam = eye.transform.position;
                cam.y = Mathf.Max(cam.y, coast.Elevation(new Vector2(cam.x, -cam.z)) + .85f);
                eye.transform.position = cam;
                float pitch = Mathf.Atan2(cam.y - ball.position.y, 5.8f) - .207f;
                eye.transform.rotation = Quaternion.LookRotation(forward - Vector3.up * Mathf.Tan(pitch));
            }
        }

        void DisposeCoast()
        {
            foreach (Object asset in new Object[] { terrain, sea, pines, coastSky, landMaterial, seaMaterial })
                if (asset)
                    Destroy(asset);
        }
    }
}
