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
        Transform flag, teeMarkers;
        bool daylight = true, aerial;
        int builtHole = -1;

        void LoadCoast()
        {
            if (coast != null)
                return;
            coast = PebbleCourse.Load();
            coastline = new GameObject("Pebble Beach");
            coastline.transform.SetParent(world, false);
            group = coastline.transform;
            coastSky = new Material(Resources.Load<Shader>("PebbleSky"));
            coastSky.mainTexture = library.sky.GetComponent<MeshRenderer>().sharedMaterial.mainTexture;
            fairways = new LinksTerrain(LinksStyle.Layout.Course, coast);
            landMaterial = style.Land(fairways.layout);
            seaMaterial = style.Sea(false);
            terrain = Layer("Monterey Peninsula", landMaterial);
            sea = Layer("Pacific", seaMaterial);
            flag = new GameObject("Hole").transform;
            flag.SetParent(group, false);
            group = flag;
            Flag(Vector3.zero, 1, "#ff512e");
            teeMarkers = new GameObject("Blue tees").transform;
            teeMarkers.SetParent(coastline.transform, false);
            group = teeMarkers;
            foreach (int side in new[] { -1, 1 })
                Shape(PrimitiveType.Sphere, new Vector3(side * 1.78f, 0, .11f),
                      Vector3.one * GolfScale.MarkerDiameter,
                      "#24549c");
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
#if UNITY_WEBGL && !UNITY_EDITOR
                // The free camera can fly beyond the active hole. Retain
                // intermediate ridges without tessellating the entire map at 1 m.
                i += gap < 65 ? 1 : gap < 180 ? 3 : gap < 360 ? 7 : 14;
#else
                i += gap < 65 ? 1 : gap < 180 ? 4 : 20;
#endif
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
#if UNITY_WEBGL && !UNITY_EDITOR
            // The full grove also supplies the canopy shade in the overhead view.
            var trees = coast.trees;
#else
            var trees = coast.trees
                            .Where(a => a.x >= left - 160 && a.x <= right + 160 && -a.z >= top - 160 &&
                                        -a.z <= bottom + 160)
                            .ToArray();
#endif
            var tee = fairways.At(Hole.Tee);
            var forward = Horizontal((Hole.route[1] - Hole.Tee).normalized);
            fairways.Build(terrain, sea, xs, ys, trees, style.DaylightRay, tee, forward);
            if (pines)
            {
                var old = coastline.transform.Find("Windward cypress").gameObject;
                old.SetActive(false);
                Destroy(old);
                Destroy(pines);
            }
            group = coastline.transform;
            pines = Grove(trees, fairways);
            group = null;
            flag.position = fairways.RenderedPoint(Hole.Pin.x, -Hole.Pin.y);
            teeMarkers.position = tee;
            landMaterial.SetVector("_Tee", new Vector4(tee.x, tee.z, forward.x, forward.z));
            landMaterial.SetVector("_Pin", new Vector4(flag.position.x, flag.position.z, 0, 0));
            DressMap(fairways, terrain, coastline.transform, tee, forward);
            teeMarkers.rotation = Quaternion.LookRotation(forward);
            foreach (Transform marker in teeMarkers)
            {
                var point = marker.position;
                point.y = fairways.RenderedPoint(point.x, point.z).y + GolfScale.MarkerDiameter / 2;
                marker.position = point;
            }
        }

        static Vector3 Horizontal(Vector2 d) => new Vector3(d.x, 0, -d.y);

        void Address()
        {
            var origin = fairways.RenderedPoint(round.pos.x, -round.pos.y);
            var forward = Horizontal(heading);
            GolfScale.PlaceBall(ball, origin, 1);
            trace.positionCount = 0;
            trace.widthMultiplier = .038f;
            flag.rotation = Quaternion.LookRotation(forward);
            eye.fieldOfView = aerial ? 51 : 39;
            eye.transform.position =
                origin - forward * (aerial ? 29 : 5.8f) + Vector3.up * (aerial ? 60 : 2.15f);
            if (aerial)
                eye.transform.LookAt(origin + forward * 46);
            else
            {
                // Keep the ball above the controls even on an uphill lie.
                var cam = eye.transform.position;
                cam.y = Mathf.Max(cam.y, fairways.At(cam.x, cam.z).y + .85f);
#if !UNITY_WEBGL || UNITY_EDITOR
                // The seat itself can clear the terrain while a bunker lip
                // still hides the ball. Raise it just enough for the sightline
                // to clear the intervening mesh, with room for grass at the rim.
                var centre = ball.position;
                var surface = fairways.Surface;
                for (int step = 1; step < 32; ++step)
                {
                    float t = step / 32f;
                    var probe = Vector3.Lerp(centre, cam, t);
                    if (!surface.Contains(probe.x, probe.z, 0))
                        break;
                    float rim = surface.Sample(probe.x, probe.z).x + Mathf.Min(.13f, t * 1.15f);
                    cam.y = Mathf.Max(cam.y, centre.y + (rim - centre.y) / t);
                }
#endif
                eye.transform.position = cam;
                // The iPhone controls and home indicator take up the lower quarter.
                float pitch = Mathf.Atan2(cam.y - ball.position.y, 5.8f) - (display == null ? .207f : .12f);
                eye.transform.rotation = Quaternion.LookRotation(forward - Vector3.up * Mathf.Tan(pitch));
            }
        }

        void DisposeCoast()
        {
#if UNITY_WEBGL && !UNITY_EDITOR
            if (landMaterial)
                Destroy(landMaterial.GetTexture("_ArcCuts"));
#endif
            foreach (Object asset in new Object[] { terrain, sea, pines, coastSky, landMaterial, seaMaterial })
                if (asset)
                    Destroy(asset);
        }
    }
}
