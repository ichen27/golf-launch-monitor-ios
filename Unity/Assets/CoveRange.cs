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
        public LinksStyle style;
        Coastal.CoastalLibrary library => style.library;
        CoveModel model;
        CoveModel.Flag target;
        int shotIndex, aim, hits, attempts;
        string result;
        bool flying;
        Camera eye;
        Transform ball;
        LineRenderer trace;
        Material lit, accent;
        readonly LinksMap yardage = new();
        Mesh banks, rangeTrees, drillTrees;
        Material lanes, targets;
        Light sun;
        Transform world;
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
#if UNITY_WEBGL && !UNITY_EDITOR
            // The Web linker needs concrete references for flagpoles and tee markers.
            if (type == PrimitiveType.Cylinder) Destroy(obj.GetComponent<CapsuleCollider>());
            else Destroy(obj.GetComponent<SphereCollider>());
#else
            Destroy(obj.GetComponent<Collider>());
#endif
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

        void Awake()
        {
            model = CoveModel.Load();
            lit = Resources.Load<Material>("CoveLit");
            accent = Resources.Load<Material>("CoveAccent");
            if (!lit || !accent)
                throw new InvalidOperationException("Use SwingScope > Prepare golf scene.");
            Application.targetFrameRate = 60;
            world = new GameObject("Golf scenery").transform;
            world.SetParent(transform, false);
            eye = new GameObject("Tee camera").AddComponent<Camera>();
            eye.transform.SetParent(world, false);
            eye.fieldOfView = 41;
            eye.nearClipPlane = .07f;
            eye.backgroundColor = Tint("#96c8e1");
            eye.clearFlags = CameraClearFlags.Skybox;
            sun = new GameObject("Coastal sun").AddComponent<Light>();
            sun.transform.SetParent(world, false);
            style.Sunlight(sun, false);
            PrepareLinks();
            BuildField();
            ball = Instantiate(library.ball, world, false).transform;
            trace = new GameObject("Shot path").AddComponent<LineRenderer>();
            trace.transform.SetParent(world, false);
            trace.sharedMaterial = Surface("#fffeed");
            trace.widthMultiplier = .038f;
            trace.positionCount = 0;
#if UNITY_STANDALONE_OSX && !UNITY_EDITOR
            testPlayer = Environment.GetCommandLineArgs().Contains("-rangeSmoke");
#endif
#if UNITY_WEBGL && !UNITY_EDITOR
            PrepareArcReplay();
#else
            Switch(Mode.Pebble);
#endif
        }

        GameObject Ground(string key, LinksTerrain map, CoveModel.Tree[] trees)
        {
            group = new GameObject(key).transform;
            group.SetParent(world, false);
            var land = style.Land(map.layout);
            land.SetVector("_Tee", new Vector4(0, 0, 0, 1));
            var bed = Layer("Practice terrain", land);
            var waves = Layer("Shore", practiceSea);
            var xs = new List<float>();
            var ys = new List<float>();
#if UNITY_WEBGL && !UNITY_EDITOR
            if (map.ReplayPlane)
            {
                // Continue the flat test ground beyond the authored map for long shots.
                // A yard grid retains the mapped cuts without a second full-resolution practice field.
                xs.Add(-1400);
                for (int x = -100; x <= 100; x++)
                    xs.Add(x);
                xs.Add(1400);
                ys.Add(-1400);
                for (int y = -340; y <= 20; y++)
                    ys.Add(y);
                ys.Add(1400);
            }
            else
#endif
            {
                for (int x = -200; x <= 200; x++)
                    xs.Add(x * .5f);
                for (int y = -680; y <= 40; y++)
                    ys.Add(y * .5f);
            }
            map.Build(bed, waves, xs, ys, trees, style.DaylightRay);
            var grove = Grove(trees, map);
            DressMap(map, bed, group, Vector3.zero, Vector3.forward);
#if UNITY_WEBGL && !UNITY_EDITOR
            if (map == explorerGround)
            {
                explorerLanes = land;
                fieldDetails.Add(bed);
                fieldDetails.Add(waves);
                fieldDetails.Add(grove);
                return group.gameObject;
            }
#endif
            if (map.pins)
            {
                targets = land;
                drillGround = bed;
                pinWater = waves;
                drillTrees = grove;
            }
            else
            {
                lanes = land;
                banks = bed;
                rangeWater = waves;
                rangeTrees = grove;
            }
            return group.gameObject;
        }

        Mesh flagMesh;
        void Flag(Vector3 foot, float metresPerUnit, string color)
        {
            float height = GolfScale.PoleHeight / metresPerUnit;
            float diameter = GolfScale.PoleDiameter / metresPerUnit;
            float clothHeight = GolfScale.FlagHeight / metresPerUnit;
            Shape(PrimitiveType.Cylinder, foot + Vector3.up * height * .5f,
                  new Vector3(diameter, height * .5f, diameter), "#fffeed");
            var cloth = new GameObject("Flag");
            cloth.transform.SetParent(group, false);
            cloth.transform.localPosition = foot + Vector3.up * (height - clothHeight);
            cloth.transform.localScale = new Vector3(GolfScale.FlagWidth / metresPerUnit, clothHeight, 1);
            cloth.AddComponent<MeshFilter>().sharedMesh = flagMesh;
            string key = "Flag " + color;
            if (!colors.TryGetValue(key, out var paint))
            {
                paint = new Material(library.ball.GetComponentInChildren<MeshRenderer>().sharedMaterial);
                paint.SetFloat("_Kind", 3);
                paint.SetColor("_Tint", Tint(color));
                paint.renderQueue = 2210;
                colors.Add(key, paint);
            }
            cloth.AddComponent<MeshRenderer>().sharedMaterial = paint;
        }

        void BuildField()
        {
            flagMesh = FlagCloth.Create();
            range = Ground("Lanes", practiceGround, model.woods);
            lanes.SetVector("_Pin", new Vector4(model.spots[0].x, model.spots[0].z, 0, 0));
            foreach (var spot in model.spots)
                Flag(practiceGround.RenderedPoint(spot.x, spot.z), PebbleCourse.Yard, "#ed4226");
#if !UNITY_WEBGL || UNITY_EDITOR
            challenge = Ground("Field", pinGround, model.trees);
            foreach (var p in model.pins)
                Flag(pinGround.RenderedPoint(p.x, p.z), PebbleCourse.Yard, p.color);
#endif
            mat = new GameObject("Hitting mat");
            mat.transform.SetParent(world, false);
            group = mat.transform;
            float marker = GolfScale.MarkerDiameter / PebbleCourse.Yard;
            foreach (int side in new[] { -1, 1 })
                Shape(PrimitiveType.Sphere, new Vector3(side * 1.6f, marker / 2, .12f), Vector3.one * marker,
                      "#24549c");
            group = null;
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
            Select(model.pins.First(p => p.yd == 150));
            if (practice)
                shotIndex = Array.FindIndex(model.shots, s => s.club == "7 iron" && s.power == 100);
            ResetStats();
        }

        void Select(CoveModel.Flag pin)
        {
            target = pin;
            targets.SetVector("_Pin", new Vector4(pin.x, pin.z, 0, 0));
            shotIndex = model.Stock(pin);
            aim = 0;
            Tee();
        }

        void Tee()
        {
            result = "";
            trace.positionCount = 0;
            GolfScale.PlaceBall(ball, Vector3.zero, PebbleCourse.Yard);
            var facing = Quaternion.LookRotation(practice ? Vector3.forward : Direction);
            eye.fieldOfView = 40;
            mat.transform.rotation = facing;
            eye.transform.SetPositionAndRotation(facing * new Vector3(0, 2.68f, -7.15f),
                                                 facing * Quaternion.Euler(9.7f, 0, 0));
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
                float finishHeight = Mathf.Max(practiceGround.water, practiceGround.RenderedPoint(end.x, end.z).y);
                float start = Time.time;
                while (true)
                {
                    float f = Mathf.Clamp01((Time.time - start) / 2.8f);
                    var sample = Shot.Position(dir, f);
                    float floor = Mathf.Max(practiceGround.water, practiceGround.RenderedPoint(sample.x, sample.z).y);
                    sample.y = Mathf.Max(floor + GolfScale.BallRadius / PebbleCourse.Yard,
                                         sample.y + f * finishHeight);
                    ball.position = sample;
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
            yardage.Release();
#if !UNITY_WEBGL || UNITY_EDITOR
            if (closeGrass != null)
                Destroy(closeGrass.material);
#endif
            DisposeCoast();
            if (flagMesh)
                Destroy(flagMesh);
            if (banks)
                Destroy(banks);
            if (rangeTrees)
                Destroy(rangeTrees);
            if (drillTrees)
                Destroy(drillTrees);
#if UNITY_WEBGL && !UNITY_EDITOR
            if (explorerLanes)
                Destroy(explorerLanes);
#endif
            if (lanes)
                Destroy(lanes);
            if (targets)
                Destroy(targets);
            ClearHoleDetails();
            foreach (var mesh in fieldDetails)
                Destroy(mesh);
            foreach (var obj in new UnityEngine.Object[] { grassMaterial, rockMaterial, bluffMaterial,
                                                           practiceSea, drillGround, rangeWater, pinWater })
                if (obj)
                    Destroy(obj);
            if (groveBark)
                Destroy(groveBark);
            if (groveLeaves)
                Destroy(groveLeaves);
            foreach (var material in colors.Values)
                Destroy(material);
        }
    }
}
