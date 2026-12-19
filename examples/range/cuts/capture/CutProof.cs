#if UNITY_EDITOR
using System;
using System.Collections;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.Rendering.Universal;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        [Serializable]
        class CapturePose
        {
            public float[] eye, aim, ball;
            public float fov;
        }
        [Serializable]
        class Track
        {
            public CapturePose[] poses;
        }
        static string Output => Environment.GetEnvironmentVariable("COVE_OUTPUT");
        public static void ProveCourse()
        {
            EditorSceneManager.OpenScene("Assets/CypressCove.unity");
            ShaderUtil.allowAsyncCompilation = false;
            EditorApplication.EnterPlaymode();
        }
        [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.AfterSceneLoad)]
        static void RunTurf()
        {
            if (string.IsNullOrEmpty(Output))
                return;
            try
            {
                var controller = FindFirstObjectByType<CoveRange>();
                if (!controller || !controller.eye || !controller.lanes)
                    throw new Exception("Uninitialized scene");
                controller.StartCoroutine(StepTurf(controller.GetTurfFrames()));
            }
            catch (Exception e)
            {
                Debug.LogException(e);
                EditorApplication.Exit(1);
            }
        }
        static IEnumerator StepTurf(IEnumerator it)
        {
            while (true)
            {
                bool more;
                try
                {
                    more = it.MoveNext();
                }
                catch (Exception e)
                {
                    Debug.LogException(e);
                    EditorApplication.Exit(1);
                    yield break;
                }
                if (!more)
                    break;
                yield return it.Current;
            }
            Debug.Log("TURF COMPLETE");
            EditorApplication.Exit(0);
        }
        IEnumerator GetTurfFrames()
        {
            var movie = JsonUtility
                            .FromJson<Track>(
                                "{\"poses\":" + File.ReadAllText(Path.Combine(Output, "../track/frames.json")) + "}")
                            .poses;
            int width = int.Parse(Environment.GetEnvironmentVariable("PIXELS"));
            int height = width * 9 / 16;
            var templates = Environment.GetEnvironmentVariable("KEYS").Split(',').Select(int.Parse).ToArray();
            Directory.CreateDirectory(Output);
            testPlayer = true;
            display = new DisplayFrame { view = new Rect(0, 0, 1, 1) };
            Switch(Mode.Range);
            var vertices = banks.vertices;
            var cover = new System.Collections.Generic.List<Vector3>();
            banks.GetUVs(1, cover);
            var cuts = new System.Collections.Generic.List<Vector4>();
            banks.GetUVs(2, cuts);
            bool hasCuts = cover.Any(v => v.z > 0);
            if (hasCuts)
            {
                int[] bins = new int[5];
                for (int i = 0; i < cover.Count; i++)
                {
                    float v = cover[i].z;
                    float origin = Mathf.Max(0, Mathf.Min(cuts[i].x, cuts[i].z));
                    if (float.IsNaN(v) || float.IsInfinity(v) || v < 0 || v > 24 ||
                        (origin <= 3.5f && Mathf.Abs(v - origin) > .001f))
                        throw new Exception($"Invalid cut at {i}");
                    ++bins[v == 0 ? 0 : v <= 3.5f ? 1 : v <= 8 ? 2 : v <= 16 ? 3 : 4];
                }
                Debug.Log("TURF bins " + string.Join(",", bins));
            }
            var grass =
                range.GetComponentsInChildren<MeshFilter>().First(m => m.sharedMesh.name == "Fescue and collars");
            Debug.Log("TURF grass triangles " + grass.sharedMesh.vertexCount / 3);
            enabled = false;
            eye.enabled = false;
            QualitySettings.anisotropicFiltering = AnisotropicFiltering.Enable;
            eye.allowMSAA = false;
            var asset = (UniversalRenderPipelineAsset)GraphicsSettings.currentRenderPipeline;
            asset.msaaSampleCount = 1;
            ShaderUtil.allowAsyncCompilation = false;
            var rt = new RenderTexture(width, height, 24, RenderTextureFormat.ARGB32);
            rt.antiAliasing = 1;
            rt.Create();
            eye.targetTexture = rt;
            eye.aspect = 16f / 9;
            eye.rect = new Rect(0, 0, 1, 1);
            trace.sharedMaterial = Surface("#ff512e");
            trace.widthMultiplier = .038f;
            var image = new Texture2D(width, height, TextureFormat.RGB24, false);
            var groundShader = lanes.shader;
            var waterShader = practiceSea.shader;
            void CheckShaders()
            {
                if (ShaderUtil.ShaderHasError(groundShader) || ShaderUtil.ShaderHasError(waterShader) ||
                    ShaderUtil.ShaderHasError(style.grove))
                    throw new Exception("Surface or water shader failed");
            }
            CheckShaders();
            Debug.Log(
                $"TURF {Application.unityVersion} {SystemInfo.graphicsDeviceType} samples={asset.msaaSampleCount} {width}x{height} {groundShader.name} {waterShader.name}");
            static Vector3 V(float[] v) => new Vector3(v[0], v[1], v[2]);
            Time.captureFramerate = 24;
            for (int j = 0; j < 3; j++)
            {
                eye.Render();
                yield return null;
            }
            lanes.SetVector("_Tee", new Vector4(0, 0, 0, 1));
            lanes.SetVector("_Pin", new Vector4(model.spots[0].x, model.spots[0].z, 0, 0));
            lanes.SetVector("_PinSize", new Vector4(GolfScale.PoleHeight, GolfScale.FlagWidth, GolfScale.FlagHeight,
                                                    GolfScale.CupRadius) /
                                            PebbleCourse.Yard);
            bool hidePatch = Environment.GetEnvironmentVariable("COVE_HIDE_PATCH") == "1";
            int maxBlades = 0, framesWithBlades = 0;
            MeshRenderer batch = null;
            foreach (int k in templates)
            {
                int idx = k == 300 ? 180 : k >= 301 ? 0 : k;
                var p = movie[idx];
                ball.position = V(p.ball);
                eye.orthographic = false;
                eye.transform.position = V(p.eye);
                eye.transform.LookAt(V(p.aim));
                eye.fieldOfView = p.fov;
                void Inspect(Vector3 from, Vector3 to, float fov)
                {
                    eye.transform.position = from;
                    eye.transform.LookAt(to);
                    eye.fieldOfView = fov;
                }
                if (k == 300 || k == 303)
                {
                    display.mode = (int)Mode.Range;
                    display.path =
                        k == 300 ? new[] { p.ball[2] * PebbleCourse.Yard, 0f, GolfScale.BallRadius } : null;
                    display.progress = k == 300 ? 1 : 0;
                    display.downrange = k == 300 ? display.path[0] : 0;
                    display.aim = k == 300 ? 0 : Mathf.Atan2(model.spots[1].x, model.spots[1].z);
                    shotIndex =
                        Array.FindIndex(model.shots, s => s.club == (k == 300 ? "Driver" : "GW") && s.power == 100);
                    DrawSession();
                }
                if (k == 301)
                    Inspect(new Vector3(17, -2.797689f, 41), new Vector3(36, -7.2f, 61), 41);
                if (k == 302)
                    Inspect(new Vector3(-12, -4.869163f, 44), new Vector3(-20, -5.098018f, 48), 40);
                if (k == 304)
                    Inspect(new Vector3(14, -5.2f, 48), new Vector3(39, -8, 61), 44);
                if (k >= 305 && k <= 309)
                {
                    var spot = model.spots[k - 305];
                    Vector3 pin = practiceGround.At(spot.x, spot.z);
                    Inspect(pin + new Vector3(8, 5, -14), pin + Vector3.up * .25f, 39);
                }
                if (k == 310)
                    Inspect(new Vector3(-6, -1.55f, 37), new Vector3(-20, -5.3f, 48), 37);
                if (k == 311)
                {
                    eye.orthographic = true;
                    eye.orthographicSize = 180;
                    eye.transform.SetPositionAndRotation(new Vector3(0, 230, 160), Quaternion.Euler(90, 0, 0));
                }
                if (k == 312)
                    Inspect(new Vector3(.58f, 1.88f, -4.2f), new Vector3(0, .1f, 5.1f), 47);
                // Survey the same lie on the triangulated half-yard mesh in both versions.
                if ((k >= 400 && k < 430) || (k >= 500 && k < 692))
                {
                    Vector3 At(float x, float z)
                    {
                        float u = 2 * (x + 100), v = 2 * (340 - z);
                        int a = (int)u + 401 * (int)v;
                        u -= (int)u;
                        v -= (int)v;
                        var p0 = vertices[a];
                        var p1 = vertices[a + 1];
                        var p2 = vertices[a + 401];
                        var p3 = vertices[a + 402];
                        return u + v <= 1 ? p0 + (p1 - p0) * u + (p2 - p0) * v
                                          : p3 + (p2 - p3) * (1 - u) + (p1 - p3) * (1 - v);
                    }
                    void Lie(float x, float z, float bearing, float span = 1.05f, float lift = .46f)
                    {
                        var here = At(x, z);
                        GolfScale.PlaceBall(ball, here, PebbleCourse.Yard);
                        var direction = Quaternion.Euler(0, bearing, 0) * Vector3.forward;
                        var from = here - direction * span;
                        from.y = At(from.x, from.z).y + lift;
                        Inspect(from, ball.position + Vector3.up * span * .081f, 38);
                        var cut = practiceGround.Cuts(x, z);
                        var wide =
                            cover.Count > 0
                                ? cover[Mathf.RoundToInt(2 * (x + 100)) + 401 * Mathf.RoundToInt(2 * (340 - z))].z
                                : 0;
                        Debug.Log($"LIE key={k} at={here} cut={cut} wide={wide:F2}");
                    }
                    // Two four-second inspection moves. Keep the ball at a fixed
                    // world coordinate while the camera rises and turns.
                    if (k >= 500)
                    {
                        float t = Mathf.SmoothStep(0, 1, (k - 500) % 96 / 95f);
                        if (k < 596)
                            Lie(-43, 94, 28 - 22 * t, 1.52f + .61f * t, .49f + .51f * t);
                        else
                            Lie(46.5f, 265, 13 - 24 * t, 2.16f - .56f * t, .97f - .55f * t);
                    }
                    switch (k)
                    {
                    case 400:
                        Lie(-18, 48, -66);
                        break;
                    case 401:
                        Lie(-10.8f, 48, -22);
                        break;
                    case 402:
                        Lie(39.95f, 265, -22);
                        break;
                    case 403:
                        Lie(20, 265, 3);
                        break;
                    case 404:
                        Lie(42.6f, 265, -20);
                        break;
                    case 405:
                        Lie(48.4f, 265, -18, 1.1f, .54f);
                        break;
                    case 406:
                        Lie(58.5f, 265, -19, 1.2f, .64f);
                        break;
                    case 407:
                        Inspect(At(-5, 36) + Vector3.up * 6, At(-20, 48), 40);
                        break;
                    case 408:
                        Inspect(At(42, 247) + Vector3.up * 9, At(43, 275), 43);
                        break;
                    case 409:
                        Inspect(At(22, 148) + Vector3.up * 11, At(36, 169), 45);
                        break;
                    case 410:
                        Lie(-20, 54.9f, -141);
                        break;
                    case 411:
                        Lie(-22.9f, 94, 32);
                        break;
                    case 412:
                        Lie(-26.5f, 94, 25);
                        break;
                    case 413:
                        Lie(-33, 94, 12, 1.1f, .54f);
                        break;
                    case 414:
                        Lie(-43, 94, 19, 1.2f, .64f);
                        break;
                    case 415:
                        Lie(-19, 47.2f, -46, .78f, .39f);
                        break;
                    case 416:
                        Lie(0, 235.5f, 9, .82f, .36f);
                        break;
                    case 417:
                        Inspect(At(-26, 75) + Vector3.up * 8, At(-25, 100), 44);
                        break;
                    case 418:
                        Inspect(At(33, 254) + Vector3.up * 11, At(45, 270), 47);
                        break;
                    case 419:
                        Inspect(At(-6, 50) + Vector3.up * 3.5f, At(-18, 48), 39);
                        break;
                    case 420:
                        Lie(59.5f, 267, -62, 1.43f, .90f);
                        break;
                    case 421:
                        Lie(47.5f, 268, -45, 1.25f, .72f);
                        break;
                    case 422:
                        Lie(42.5f, 264, -30, 1.12f, .54f);
                        break;
                    case 423:
                        Lie(-43, 94, 28, 1.52f, .49f);
                        break;
                    case 424:
                        Lie(56.25f, 264, -31, 1.72f, .51f);
                        break;
                    case 425:
                        Lie(46.5f, 265, -6, 1.6f, .42f);
                        break;
                    case 426:
                        Lie(-42, 96, 36, 3.2f, 1.6f);
                        break;
                    case 427:
                        Lie(50, 255, 8, 4.4f, 2.18f);
                        break;
                    }
                }
                trace.positionCount = Math.Max(0, idx - 36 + 1);
                for (int j = 36; j <= idx; ++j)
                    trace.SetPosition(j - 36, V(movie[j].ball));
                if (k == 300)
                    trace.SetPosition(trace.positionCount - 1, ball.position);
                Vector3 b = ball.position;
                Shader.SetGlobalVector("_GolfBall", new Vector4(b.x, b.y, b.z, ball.localScale.x * .56f));
                SendMessage("UpdateCloseGrass", SendMessageOptions.DontRequireReceiver);
                if (hasCuts)
                {
                    if (!batch)
                        batch = range.transform.Find("Grass around the ball")?.GetComponent<MeshRenderer>();
                    bool active = batch && batch.enabled;
                    if ((k >= 401 && k <= 406 || k == 0 || k == 240 || k >= 500) && !active)
                        throw new Exception($"Missing near grass at {k}");
                    if ((k == 94 || k == 180 || k == 311 || k == 407 || k == 408) && active)
                        throw new Exception($"Unexpected grass at {k}");
                    if (active)
                    {
                        var grassMesh = batch.GetComponent<MeshFilter>().sharedMesh;
                        int count = grassMesh.vertexCount / 3;
                        if (k == 400)
                        {
                            // Outer clumps can be visible across the putting green.
                            foreach (var v in grassMesh.vertices)
                                if (new Vector2(v.x - b.x, v.z - b.z).sqrMagnitude < 1)
                                    throw new Exception("Grass in the putting sample");
                        }
                        if (k == 414 && Environment.GetEnvironmentVariable("COVE_VERIFY_DISTANCE") == "1")
                        {
                            var tips = new System.Collections.Generic.List<Vector4>();
                            grassMesh.GetUVs(0, tips);
                            int[] layers = new int[3];
                            var roots = grassMesh.vertices;
                            for (int v = 2; v < roots.Length; v += 3)
                            {
                                if (tips[v].w == 0)
                                    continue;
                                int layer = Mathf.FloorToInt(tips[v].w / 4);
                                if (layer < 0 || layer >= layers.Length)
                                    throw new Exception("Invalid grass band");
                                var root = roots[v] - (Vector3)tips[v];
                                float d = new Vector2(root.x - b.x, root.z - b.z).magnitude;
                                if (d >= (1 << layer) && d < (2 << layer))
                                    ++layers[layer];
                            }
                            if (layers.Any(number => number == 0))
                                throw new Exception("Missing grass band");
                            Debug.Log("TURF grass bands " + string.Join(",", layers));
                        }
                        if (count < 1 || count > 56064)
                            throw new Exception($"Invalid blade count at {k}");
                        maxBlades = Math.Max(maxBlades, count);
                        framesWithBlades++;
                        if (hidePatch)
                            batch.enabled = false;
                    }
                }
                var center = eye.WorldToViewportPoint(b);
                Debug.Log(
                    $"TURF frame {k} center={center.x:F5},{1-center.y:F5} range={Vector3.Distance(b,eye.transform.position):F3} fov={eye.fieldOfView:F3}");
                eye.Render();
                var prev = RenderTexture.active;
                RenderTexture.active = rt;
                image.ReadPixels(new Rect(0, 0, width, height), 0, 0, false);
                RenderTexture.active = prev;
                File.WriteAllBytes(Path.Combine(Output, k.ToString("D4") + ".png"), image.EncodeToPNG());
                yield return null;
            }
            CheckShaders();
            Debug.Log($"TURF near grass peak={maxBlades} frames={framesWithBlades}/{templates.Length}");
            eye.targetTexture = null;
            rt.Release();
            Destroy(image);
            Destroy(rt);
        }
    }
}
#endif
