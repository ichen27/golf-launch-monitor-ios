using System;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    // Coordinates are in yards, with +Z straight ahead from the hitting mat.
    public sealed partial class CoveRange : MonoBehaviour
    {
        CoveModel model;
        CoveModel.Flag target;
        int shotIndex, aim, hits, attempts;
        string result;
        bool flying;
        Camera eye;
        Transform ball;
        LineRenderer trace;
        Material lit, accent;
        Texture2D chart;
        Mesh banks, rangeTrees, drillTrees;
        Material sky;
        GameObject range, challenge, mat;
        bool practice = true;
        float totalCarry;
        Transform group;
        readonly List<Vector3> marks = new List<Vector3>();
        readonly Dictionary<string, Material> colors = new Dictionary<string, Material>();
        CoveModel.Shot Shot => model.shots[shotIndex];
        Vector3 Direction =>
            Quaternion.Euler(0, aim, 0) * (practice ? Vector3.forward : target.Center.normalized);

        static Color Tint(string hex) => ColorUtility.TryParseHtmlString(hex, out var c) ? c : Color.white;

        GameObject Shape(PrimitiveType type, Vector3 center, Vector3 size, string hex)
        {
            var obj = GameObject.CreatePrimitive(type);
            Destroy(obj.GetComponent<Collider>());
            obj.transform.SetParent(group ? group : transform, false);
            obj.transform.localPosition = center;
            obj.transform.localScale = size;
            obj.GetComponent<Renderer>().sharedMaterial = Surface(hex);
            return obj;
        }

        Material Surface(string hex)
        {
            if (!colors.TryGetValue(hex, out var material))
            {
                bool bright = hex == "#ffffff" || hex == "#ff512e" || hex == "#fffeed" || hex == "#f7f5da" ||
                              model.pins.Any(pin => pin.color == hex);
                material = new Material(bright ? accent : lit) { color = Tint(hex) };
                if (!bright)
                    material.SetFloat("_Smoothness", .12f);
                colors.Add(hex, material);
            }
            return material;
        }

        Mesh Grove(CoveModel.Tree[] trees)
        {
            var grove = new GameObject("Windward cypress");
            grove.transform.SetParent(group, false);
            var mesh = new CoveGrove().Build(trees);
            grove.AddComponent<MeshFilter>().sharedMesh = mesh;
            grove.AddComponent<MeshRenderer>().sharedMaterials =
                new[] { Surface("#624832"), Surface("#315c42"), Surface("#467548"), Surface("#799751") };
            return mesh;
        }

        void Awake()
        {
            model = CoveModel.Load();
            lit = Resources.Load<Material>("CoveLit");
            accent = Resources.Load<Material>("CoveAccent");
            if (!lit || !accent)
                throw new InvalidOperationException("Use SwingScope > Prepare golf scene.");
            Application.targetFrameRate = 60;
            eye = new GameObject("Tee camera").AddComponent<Camera>();
            eye.fieldOfView = 41;
            eye.nearClipPlane = .07f;
            eye.backgroundColor = Tint("#96c8e1");
            eye.clearFlags = CameraClearFlags.Skybox;
            sky = new Material(Resources.Load<Shader>("CoveSky"));
            RenderSettings.skybox = sky;
            var sun = new GameObject("Coastal sun").AddComponent<Light>();
            sun.type = LightType.Directional;
            sun.color = Tint("#fff2d6");
            sun.intensity = .95f;
            sun.transform.rotation = Quaternion.Euler(32, 190, 0);
            sun.shadows = LightShadows.Hard;
            sun.shadowStrength = .55f;
            RenderSettings.sun = sun;
            RenderSettings.ambientMode = UnityEngine.Rendering.AmbientMode.Flat;
            RenderSettings.ambientLight = Tint("#86949e");
            RenderSettings.fog = true;
            RenderSettings.fogColor = Tint("#ffdfc7");
            RenderSettings.fogMode = FogMode.ExponentialSquared;
            RenderSettings.fogDensity = .0022f;
            BuildField();
            ball = Shape(PrimitiveType.Sphere, Vector3.zero, Vector3.one * .32f, "#ffffff").transform;
            trace = gameObject.AddComponent<LineRenderer>();
            trace.sharedMaterial = Surface("#fffeed");
            trace.widthMultiplier = .19f;
            trace.positionCount = 0;
#if UNITY_STANDALONE_OSX && !UNITY_EDITOR
            testPlayer = Environment.GetCommandLineArgs().Contains("-rangeSmoke");
#endif
            Switch(Mode.Pebble);
        }

        // Same two-yard grid as the web renderer, starting at the far left.
        Mesh RangeMesh()
        {
            const int columns = 101, rows = 181;
            var vertices = new Vector3[columns * rows];
            var uv = new Vector2[vertices.Length];
            var triangles = new int[6 * (columns - 1) * (rows - 1)];
            int offset = 0;
            for (int row = 0; row < rows; row++)
                for (int col = 0; col < columns; col++)
                {
                    int i = row * columns + col;
                    vertices[i] = new Vector3(2 * col - 100, model.heights[i], 340 - 2 * row);
                    uv[i] = new Vector2(col / 100f, 1 - row / 180f);
                    if (col == columns - 1 || row == rows - 1)
                        continue;
                    triangles[offset++] = i;
                    triangles[offset++] = i + 1;
                    triangles[offset++] = i + columns;
                    triangles[offset++] = i + columns;
                    triangles[offset++] = i + 1;
                    triangles[offset++] = i + columns + 1;
                }
            var mesh =
                new Mesh { name = "Practice terrain", vertices = vertices, uv = uv, triangles = triangles };
            mesh.RecalculateNormals();
            return mesh;
        }

        GameObject Ground(string key, string color, string border)
        {
            group = new GameObject(key).transform;
            group.SetParent(transform, false);
            var field = Shape(PrimitiveType.Quad, new Vector3(0, 0, 160), new Vector3(200, 360, 1), color);
            if (key == "Lanes")
            {
                field.transform.localPosition = Vector3.zero;
                field.transform.localScale = Vector3.one;
                banks = RangeMesh();
                field.GetComponent<MeshFilter>().sharedMesh = banks;
            }
            else
                field.transform.localRotation = Quaternion.Euler(90, 0, 0);
            field.GetComponent<Renderer>().sharedMaterial.mainTexture = Resources.Load<Texture2D>(key);
            Shape(PrimitiveType.Plane, Vector3.down * (key == "Lanes" ? 2.1f : .15f), Vector3.one * 160,
                  border);
            return group.gameObject;
        }

        void BuildField()
        {
            range = Ground("Lanes", "#fffefd", "#3c7045");
            rangeTrees = Grove(model.woods);
            foreach (var spot in model.spots)
            {
                var root = new Vector3(spot.x, spot.y, spot.z);
                Shape(PrimitiveType.Cylinder, root + Vector3.up * 1.6f, new Vector3(.15f, 2.2f, .15f),
                      "#fffeed");
                Shape(PrimitiveType.Cube, root + new Vector3(.83f, 3.3f, 0), new Vector3(1.66f, 1, .08f),
                      "#ff512e");
            }
            challenge = Ground("Field", "#fffefe", "#428c97");
            drillTrees = Grove(model.trees);
            foreach (var p in model.pins)
            {
                Shape(PrimitiveType.Cylinder, p.Center + Vector3.up * 2, new Vector3(.18f, 2, .18f), "#f7f5da");
                Shape(PrimitiveType.Cube, p.Center + new Vector3(1.1f, 3.4f, 0), new Vector3(2.25f, 1.28f, .1f),
                      p.color);
            }
            mat = new GameObject("Hitting mat");
            mat.transform.SetParent(transform, false);
            group = mat.transform;
            foreach (int side in new[] { -1, 1 })
                Shape(PrimitiveType.Cube, new Vector3(side * 3.4f, .12f, 0), new Vector3(.5f, .24f, .34f),
                      "#16342e");
            group = null;
            StaticBatchingUtility.Combine(gameObject);
        }

        void ResetStats()
        {
            totalCarry = hits = attempts = 0;
            marks.Clear();
            Tee();
        }

        void SetMode(bool drivingRange)
        {
            practice = drivingRange;
            range.SetActive(practice);
            challenge.SetActive(!practice);
            chart = Resources.Load<Texture2D>(practice ? "Range" : "Chart");
            Select(model.pins.First(p => p.yd == 150));
            if (practice)
                shotIndex = Array.FindIndex(model.shots, s => s.club == "7 iron" && s.power == 100);
            ResetStats();
        }

        void Select(CoveModel.Flag pin)
        {
            target = pin;
            shotIndex = model.Stock(pin);
            aim = 0;
            Tee();
        }

        void Tee()
        {
            result = "";
            trace.positionCount = 0;
            ball.position = Vector3.up * .16f;
            ball.localScale = Vector3.one * .32f;
            eye.transform.position = practice ? new Vector3(0, 12, -29) : Direction * -20 + Vector3.up * 5.4f;
            eye.transform.LookAt(practice ? Vector3.forward * 27 : Direction * 24);
        }

        IEnumerator Play()
        {
            flying = true;
            result = "";
            Vector3 dir = Direction, end = dir * Shot.carry;
            if (!practice)
            {
                var spec = coast.clubs.First(c => c.name == Shot.club);
                var flight =
                    GolfFlight.Launch(null, Vector2.zero, new Vector2(dir.x, -dir.z), Shot.speed, spec.loft,
                                      spec.spin, Vector2.zero, 0, target.radius * PebbleCourse.Yard,
                                      -target.z * PebbleCourse.Yard, target.x * PebbleCourse.Yard);
                yield return WatchShot(flight, true);
                flying = true;
                end = new Vector3(flight.first.x, 0, -flight.first.y) / PebbleCourse.Yard;
            }
            else
            {
                var startView = eye.transform.position;
                float start = Time.time;
                while (true)
                {
                    float f = Mathf.Clamp01((Time.time - start) / 2.8f);
                    ball.position = Shot.Position(dir, f);
                    ball.localScale = Vector3.one * Mathf.Lerp(.32f, .7f, Mathf.Sin(Mathf.PI * f));
                    trace.positionCount++;
                    trace.SetPosition(trace.positionCount - 1, ball.position);
                    eye.transform.position = startView + dir * (Mathf.Max(0, f - .14f) * Shot.carry * .94f) +
                                             Vector3.up * (Mathf.Sin(Mathf.PI * f) * Shot.peak * .66f + f * 14);
                    eye.transform.LookAt(Vector3.Lerp(ball.position, end, .24f));
                    if (f >= 1)
                        break;
                    yield return null;
                }
            }
            marks.Add(end);
            if (marks.Count > 100)
                marks.RemoveAt(0);
            attempts++;
            float miss = Vector3.Distance(target.Center, end);
            totalCarry += Shot.carry;
            bool record = !practice && ScorePin(miss);
            yield return new WaitForSeconds(.75f);
            Tee();
            string side = Mathf.Abs(end.x) < .05f
                              ? "Center"
                              : $"{Mathf.Abs(end.x):F1} yd {(end.x < 0 ? "left" : "right")}";
            result = $"{Shot.carry:F1} yd carry     " +
                     (practice ? side
                               : $"{miss*3:F1} ft   " + (record                  ? "New best"
                                                         : miss <= target.radius ? "On green"
                                                                                 : "Off green"));
            flying = false;
        }

        void OnDestroy()
        {
            DisposeCoast();
            if (banks)
                Destroy(banks);
            if (rangeTrees)
                Destroy(rangeTrees);
            if (drillTrees)
                Destroy(drillTrees);
            if (sky)
                Destroy(sky);
            foreach (var material in colors.Values)
                Destroy(material);
        }
    }
}
