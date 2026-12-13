using UnityEngine;
using System.Collections.Generic;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        public Texture2D cliff, cliffNormal, bark, sandBed, sandNormal, fescue, fescueNormal;
        public Shader grove;
        public Coastal.CoastalLibrary library;
        Camera eye;
        Transform ball, shadow;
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
            m.SetInt("_Depth", kind == 0 || kind == 2 || kind == 4 ? 0 : 1);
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
            eye.farClipPlane = 2100;
            eye.fieldOfView = 37;
            var sun = new GameObject("Afternoon sun").AddComponent<Light>();
            sun.type = LightType.Directional;
            sun.shadows = LightShadows.Hard;
            sun.transform.rotation = Quaternion.LookRotation(new Vector3(.86f, -.87f, -.38f));
            RenderSettings.sun = sun;
            land = Keep(new Material(surface));
            land.mainTexture = chart;
            land.SetTexture("_Grass", grass);
            land.SetTexture("_GreenCut", library.green);
            land.SetTexture("_FairwayCut", library.fairway);
            land.SetTexture("_RoughCut", library.rough);
            land.SetTexture("_SandCut", library.sand);
            land.SetTexture("_Rough", fescue);
            land.SetTexture("_RoughNormal", fescueNormal);
            land.SetTexture("_SandBed", sandBed);
            land.SetTexture("_SandNormal", sandNormal);
            land.SetTexture("_Cliff", cliff);
            Vector4[] circles = new Vector4[greens.Length];
            for (int i = 0; i < greens.Length; i++)
                circles[i] = new Vector4(greens[i].pos.x, greens[i].pos.y, greens[i].radius, 0);
            land.SetVectorArray("_Green", circles);
            land.SetVectorArray("_Sand", traps);
            overview = Keep(new RenderTexture(640, 1280, 0, RenderTextureFormat.ARGB32));
            land.SetFloat("_Overview", 1);
            Graphics.Blit(chart, overview, land);
            land.SetFloat("_Overview", 0);
            Landscape();
            var blue = Paint(8, Hex("346598"), 2250);
            var softShadow = Paint(2, Color.white, 2980);
            foreach (float x in new[] { -1.94f, 1.94f })
            {
                Part(null, PrimitiveType.Sphere, new Vector3(x, .074f, .12f), Vector3.one * .17f, blue);
                Part(null, PrimitiveType.Quad, new Vector3(x + .069f, .004f, .09f), new Vector3(.38f, .23f, 1),
                     softShadow)
                    .rotation = Quaternion.Euler(90, 0, 0);
            }
            ball = Instantiate(library.ball).transform;
            shadow = Part(null, PrimitiveType.Quad, new Vector3(.038f, .003f, -.01f),
                          new Vector3(.19f, .115f, 1), softShadow);
            shadow.rotation = Quaternion.Euler(90, 0, 0);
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
            var red = Paint(3, Hex("E95A3D"), 2210);
            var pole = Paint(5, new Color(1, .985f, .89f), 2200);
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
                     new Vector3(height * .025f, height * .5f, height * .025f), pole);
                var flag = Part(parent, PrimitiveType.Quad, pos + Vector3.up * (height * .69f),
                                new Vector3(height * .47f, height * .31f, 1), red);
                flag.GetComponent<MeshFilter>().sharedMesh = cloth;
            }
            foreach (var g in greens)
                Place(null, PinAt(g), 3.55f);
        }

        Vector2 Project(Vector3 world)
        {
            var q = eye.WorldToViewportPoint(world);
            return new Vector2(q.x * W, (1 - q.y) * H);
        }

        float heading = -10, scout = .42f, chase;
        bool surveying;
        Quaternion Facing => Quaternion.Euler(0, heading, 0);

        static readonly Vector3 TeeSeat = new Vector3(0, 1.92f, -5.5f);
        void TeeCamera()
        {
            var at = Vector3.Lerp(TeeSeat, new Vector3(0, 26, -19), scout);
            eye.transform.SetPositionAndRotation(Facing * at,
                                                 Facing * Quaternion.Euler(Mathf.Lerp(7.5f, 19, scout), 0, 0));
            eye.fieldOfView = Mathf.Lerp(37, 42, scout);
        }

        void MoveView()
        {
            if (live)
                return;
            if (inspecting)
            {
                var pin = PinAt(Pin);
                var seat = pin + new Vector3(-17, 6.2f, -21);
                seat.y = Mathf.Max(Ground(seat.x, seat.z) + 2.1f, seat.y);
                eye.transform.SetPositionAndRotation(seat,
                                                     Quaternion.LookRotation(pin - Vector3.up * .95f - seat));
                eye.fieldOfView = 48;
                return;
            }
            float f = 1 - Mathf.Exp(-Mathf.Min(.05f, Time.deltaTime) * 5);
            heading = Mathf.Lerp(heading, Aim, f);
            scout = Mathf.Lerp(scout, surveying ? 1 : 0, f);
            TeeCamera();
        }

        void ShowAddress()
        {
            approach = false;
            chase = 0;
            TeeCamera();
            shadow.gameObject.SetActive(true);
            ball.localScale = Vector3.one * .088f;
            ball.position = Vector3.up * .044f;
            ball.localRotation = Quaternion.identity;
            trail.positionCount = 0;
            land.SetVector("_Shadow", Vector4.zero);
        }

        void DrawShot(GolfFlight f, int sample, float u, float roll)
        {
            shadow.gameObject.SetActive(false);
            chase = Mathf.MoveTowards(chase, follow ? 1 : 0, Time.deltaTime * 1.5f);
            approach = follow && u >= .66f;
            // A continuous pursuit from the tee through the first bounce, with a steady horizon.
            float progress = Blend(.02f, .54f, u) * Blend(0, 1, chase);
            float descent = Blend(.55f, 1, u);
            var start = Facing * TeeSeat;
            var behind =
                Facing * new Vector3(6 * descent, Mathf.Lerp(9, 7.8f, descent), -Mathf.Lerp(25, 11, descent));
            var seat = current + behind;
            // Let the ball bounce independently of the camera.
            seat.y -= (current.y - f.path[f.impact].y) * Blend(.84f, 1, u);
            var cameraPos = Vector3.Lerp(start, seat, progress);
            cameraPos.y = Mathf.Max(cameraPos.y, Ground(cameraPos.x, cameraPos.z) + 1.1f);
            float gap = Vector3.Distance(cameraPos, current);
            Vector3 look = current - cameraPos;
            // Stabilize the roll view and keep both the cup and the ball visible.
            var focus = f.path[f.impact] / Yard;
            look += (focus - current) * (.48f * progress * Blend(.87f, 1, u));
            if (u < .13f)
                look = Vector3.Slerp(Facing * new Vector3(0, -.13f, 1), look.normalized, Blend(0, .13f, u));
            var rotation =
                Quaternion.LookRotation(look) * Quaternion.Euler(-Mathf.Lerp(2, 3, descent) * progress, 0, 0);
            eye.transform.SetPositionAndRotation(cameraPos, rotation);
            eye.fieldOfView = 37 + progress * (5 - 6 * descent);
            float diameter = Mathf.Clamp(gap * .0088f, .088f, .58f);
            ball.position = current + Vector3.up * (diameter * .5f - .0233f);
            ball.localScale = Vector3.one * diameter;
            ball.Rotate(Vector3.right, 720 * Time.deltaTime);
            float clearance = Mathf.Max(0, current.y - Ground(current.x, current.z));
            land.SetVector("_Shadow", new Vector4(current.x + .04f, current.z, 1 / (1 + clearance * .45f), 0));
            int first = Mathf.Max(0, sample - 48);
            trail.positionCount = sample - first + 2;
            trail.startWidth = .008f;
            trail.endWidth = diameter * .32f;
            trail.startColor = new Color(.77f, .89f, .95f, 0);
            trail.endColor = new Color(1, 1, .96f, .78f * (1 - roll));
            for (int i = first; i <= sample; i++)
                trail.SetPosition(i - first, f.path[i] / Yard);
            trail.SetPosition(sample - first + 1, ball.position);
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
