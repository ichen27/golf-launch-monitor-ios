using UnityEngine;
using System.Collections.Generic;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        Camera eye;
        Transform ball, shadow, scenery, links;
        LineRenderer trail;
        Material land;
        RenderTexture overview;
        readonly List<Object> resources = new();
        T Keep<T>(T item)
            where T : Object
        {
            resources.Add(item);
            return item;
        }

        Material Paint(int kind, Color color, int order)
        {
            var m = Keep(new Material(finish));
            m.SetFloat("_Kind", kind);
            m.SetColor("_Tint", color);
            m.renderQueue = order;
            return m;
        }
        Transform Part(Transform parent, PrimitiveType type, Vector3 pos, Vector3 scale, Material material)
        {
            var go = GameObject.CreatePrimitive(type);
            Destroy(go.GetComponent<Collider>());
            var tr = go.transform;
            tr.SetParent(parent, false);
            tr.localPosition = pos;
            tr.localScale = scale;
            go.GetComponent<MeshRenderer>().sharedMaterial = material;
            return tr;
        }

        void SetupWorld()
        {
            eye = gameObject.AddComponent<Camera>();
            eye.clearFlags = CameraClearFlags.SolidColor;
            eye.backgroundColor = new Color(.025f, .042f, .06f);
            eye.nearClipPlane = .05f;
            eye.farClipPlane = 900;
            var photo = Paint(0, Color.white, 2950);
            photo.mainTexture = tee;
            scenery =
                Part(null, PrimitiveType.Quad, new Vector3(W / 2, -H / 2, 10), new Vector3(W, H, 1), photo);
            land = Keep(new Material(surface));
            land.mainTexture = chart;
            land.SetTexture("_Grass", grass);
            Vector4[] circles = new Vector4[greens.Length];
            for (int i = 0; i < greens.Length; i++)
                circles[i] = new Vector4(greens[i].pos.x, greens[i].pos.y, greens[i].radius, 0);
            land.SetVectorArray("_Green", circles);
            land.SetVectorArray("_Sand", traps);
            overview = Keep(new RenderTexture(640, 1280, 0, RenderTextureFormat.ARGB32));
            land.SetFloat("_Overview", 1);
            Graphics.Blit(chart, overview, land);
            land.SetFloat("_Overview", 0);
            links = new GameObject("Landing camera").transform;
            var turf = Part(links, PrimitiveType.Quad, new Vector3(0, 0, 172), new Vector3(200, 400, 1), land);
            turf.localRotation = Quaternion.Euler(90, 0, 0);
            var border = Paint(5, new Color(.09f, .21f, .27f), 2450);
            var apron =
                Part(links, PrimitiveType.Quad, new Vector3(0, -.1f, 172), new Vector3(900, 900, 1), border);
            apron.localRotation = turf.localRotation;
            ball = Part(null, PrimitiveType.Sphere, Vector3.zero, Vector3.one, Paint(1, Color.white, 3060));
            shadow = Part(null, PrimitiveType.Quad, Vector3.zero, new Vector3(53, 17, 1),
                          Paint(2, Color.white, 2980));
            shadow.rotation = Quaternion.Euler(0, 0, -14);
            trail = new GameObject("Flight tracer").AddComponent<LineRenderer>();
            trail.sharedMaterial = Paint(4, Color.white, 3040);
            trail.numCornerVertices = 3;
            trail.numCapVertices = 4;
            trail.useWorldSpace = true;
            trail.startColor = new Color(1, .85f, .28f, .5f);
            trail.endColor = Color.white;
            trail.positionCount = 0;
            BuildFlags();
        }

        void BuildFlags()
        {
            var red = Paint(3, new Color(1, .22f, .055f), 3010);
            var pole = Paint(5, new Color(1, .985f, .89f), 3000);
            var cloth = Keep(new Mesh { name = "Flag" });
            var v = new Vector3[26];
            var uv = new Vector2[26];
            var ix = new int[72];
            for (int i = 0; i < 13; i++)
            {
                float u = i / 12f;
                v[2 * i] = new Vector3(u, .12f * u, 0);
                v[2 * i + 1] = new Vector3(u, 1 - .19f * u, 0);
                uv[2 * i] = new Vector2(u, 0);
                uv[2 * i + 1] = new Vector2(u, 1);
                if (i < 12)
                {
                    int k = i * 2;
                    int[] pair = { k, k + 1, k + 2, k + 2, k + 1, k + 3 };
                    pair.CopyTo(ix, i * 6);
                }
            }
            cloth.vertices = v;
            cloth.uv = uv;
            cloth.triangles = ix;
            cloth.RecalculateNormals();
            void Place(Transform parent, Vector3 pos, float height)
            {
                Part(parent, PrimitiveType.Cylinder, pos + Vector3.up * (height * .5f),
                     new Vector3(height * .043f, height * .5f, height * .043f), pole);
                var flag = Part(parent, PrimitiveType.Quad, pos + Vector3.up * (height * .69f),
                                new Vector3(height * .47f, height * .31f, 1), red);
                flag.GetComponent<MeshFilter>().sharedMesh = cloth;
            }
            var display = new GameObject("Flagsticks").transform;
            display.SetParent(scenery, false);
            display.localPosition = new Vector3(0, 0, -3);
            display.localScale = new Vector3(1 / W, 1 / H, 1);
            foreach (var g in greens)
            {
                Place(display, new Vector3(g.pixel.x - W / 2, H / 2 - g.pixel.y, 0),
                      Mathf.Lerp(40, 22, g.yards / 300f));
                Place(links, new Vector3(g.pos.x, 0, g.pos.y), 3.2f);
            }
        }

        // Piecewise pin calibration lets a tee-view trace and a survey view share one physical trajectory.
        Vector2 Project(Vector3 at)
        {
            float z = at.z, prev = 0, y = 773, scale = 60;
            foreach (var g in greens)
            {
                float t = Mathf.InverseLerp(prev, g.pos.y, z);
                y = Mathf.Lerp(y, g.pixel.y, t);
                scale = Mathf.Lerp(scale, (g.pixel.x - W / 2) / g.pos.x, t);
                if (z <= g.pos.y)
                    break;
                prev = g.pos.y;
            }
            if (z > greens[4].pos.y)
            {
                y = Mathf.Max(371, y - (z - greens[4].pos.y) * .23f);
                scale *= greens[4].pos.y / z;
            }
            float rise = at.y * scale;
            return new Vector2(W / 2 + at.x * scale, y - rise / (1 + Mathf.Max(0, rise) * .00118f));
        }

        Vector3 TeePoint(Vector3 pos)
        {
            var q = Project(pos);
            return new Vector3(q.x, -q.y, -2);
        }

        void SetView(bool aerial)
        {
            approach = aerial;
            links.gameObject.SetActive(aerial);
            scenery.gameObject.SetActive(!aerial);
            eye.orthographic = !aerial;
            eye.orthographicSize = H / 2;
            eye.fieldOfView = 43;
            eye.transform.SetPositionAndRotation(new Vector3(W / 2, -H / 2, -100), Quaternion.identity);
            trail.startWidth = aerial ? .06f : 2.6f;
            trail.endWidth = aerial ? .08f : 4;
        }

        void ShowAddress()
        {
            SetView(false);
            shadow.gameObject.SetActive(true);
            shadow.position = new Vector3(855, -786, 0);
            ball.position = new Vector3(W / 2, -773, -35);
            ball.localScale = Vector3.one * 26;
            ball.localRotation = Quaternion.identity;
            trail.positionCount = 0;
        }

        void DrawShot(GolfFlight f, int sample, float u, float roll)
        {
            shadow.gameObject.SetActive(false);
            int first = approach ? Mathf.Max(0, sample - 56) : 0;
            trail.endColor = new Color(1, 1, 1, Mathf.Lerp(1, .15f, roll));
            trail.startColor = new Color(1, .85f, .28f, Mathf.Lerp(.5f, .08f, roll));
            trail.positionCount = sample - first + 1;
            for (int i = first; i <= sample; i++)
            {
                var p = f.path[i] / Yard;
                trail.SetPosition(i - first, approach ? p + Vector3.up * .1f : TeePoint(p));
            }
            if (approach)
            {
                var anchor = new Vector3(current.x, 0, current.z);
                float t = Mathf.InverseLerp(.66f, 1, u);
                var cam = anchor + new Vector3(0, current.y + Mathf.Lerp(39, 13, t), -Mathf.Lerp(25, 15, t));
                eye.transform.position = cam;
                eye.transform.LookAt(anchor + Vector3.up * current.y * .62f +
                                     Vector3.forward * (1 - roll) * 1.5f);
                ball.position = current + Vector3.up * .10f;
                ball.localScale = Vector3.one * Mathf.Lerp(.6f, .235f, t);
                land.SetVector("_Shadow",
                               new Vector4(current.x + .1f, current.z, 1 / (1 + current.y * .33f), 0));
            }
            else
            {
                ball.position = TeePoint(current) + Vector3.back * 27;
                ball.localScale = Vector3.one * Mathf.Lerp(26, 8, Mathf.SmoothStep(0, 1, u * 9));
            }
            ball.Rotate(Vector3.right, 12 * Time.deltaTime * 60);
        }

        void OnDestroy()
        {
            if (overview)
                overview.Release();
            foreach (var obj in resources)
                if (obj)
                    Destroy(obj);
        }
    }
}
