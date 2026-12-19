#if UNITY_EDITOR
// Copy this fixture only into the disposable capture project described in ../README.md.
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

        void ReviewMeshes()
        {
            // Compare the ranges in model space, independent of what the camera sees.
            var turf = range.GetComponentsInChildren<MeshFilter>()
                           .First(m => m.sharedMesh.name == "Fescue and collars")
                           .sharedMesh;
            var grass = turf.vertices;
            int shortBlades = 0, tallBlades = 0;
            for (int i = 0; i + 2 < grass.Length; i += 3)
            {
                Vector3 root = (grass[i] + grass[i + 1]) * .5f;
                if (Mathf.Abs(root.x) > 3 || Mathf.Abs(root.z) > 1.75f)
                    continue;
                if (grass[i + 2].y - root.y > .075f)
                    ++tallBlades;
                else
                    ++shortBlades;
            }
            // A content check on geometry outside the edited patch. Compare the two logs.
            var scenery = range.GetComponentsInChildren<MeshFilter>();
            using (var file = new BinaryWriter(File.Open(Path.Combine(Output, "scenery.bin"), FileMode.Create)))
            {
                foreach (var filter in scenery)
                {
                    var mesh = filter.sharedMesh;
                    if (!mesh || !mesh.isReadable)
                        continue;
                    if (mesh.name == "Fescue and collars" || mesh.name == "Wave-cut shelves" || mesh.name == "Scrub")
                    {
                        foreach (var v in mesh.vertices)
                        {
                            if (mesh.name == "Fescue and collars" && Mathf.Abs(v.x) < 12 && v.z < 16)
                                continue;
                            file.Write(v.x);
                            file.Write(v.y);
                            file.Write(v.z);
                        }
                    }
                    else if (filter.transform.position.z >= 16 || Mathf.Abs(filter.transform.position.x) >= 12)
                    {
                        file.Write(mesh.name);
                        var transformMatrix = filter.transform.localToWorldMatrix;
                        for (int j = 0; j < 16; j++)
                            file.Write(transformMatrix[j]);
                    }
                }
            }
            var tags = rangeWater.uv;
            var heights = banks.vertices;
            int wet = 0, unmarked = 0;
            for (int i = 0; i < heights.Length; ++i)
            {
                if (heights[i].y > practiceGround.water)
                    continue;
                ++wet;
                if (tags[i].y < .5f)
                    ++unmarked;
            }
            int atSea = pinWater.uv.Count(v => v.y > .5f);
            Debug.Log(
                $"TURF geometry blades={grass.Length/3} shortNear={shortBlades} tallNear={tallBlades} water={wet} untagged={unmarked} seaTags={atSea}");
            if (Environment.GetEnvironmentVariable("VERIFY_COVE") == "1" &&
                (shortBlades == 0 || tallBlades != 0 || wet == 0 || unmarked != 0 || atSea != 0))
                throw new Exception("Check the tee clearances and water mesh tags");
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
            ReviewMeshes();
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
                if (ShaderUtil.ShaderHasError(groundShader) || ShaderUtil.ShaderHasError(waterShader))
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
            // Frame keys 300 and above are inspection cameras. See the capture table.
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
                trace.positionCount = Math.Max(0, idx - 36 + 1);
                for (int j = 36; j <= idx; ++j)
                    trace.SetPosition(j - 36, V(movie[j].ball));
                if (k == 300)
                    trace.SetPosition(trace.positionCount - 1, ball.position);
                Vector3 b = ball.position;
                Shader.SetGlobalVector("_GolfBall", new Vector4(b.x, b.y, b.z, ball.localScale.x * .56f));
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
            eye.targetTexture = null;
            rt.Release();
            Destroy(image);
            Destroy(rt);
        }
    }
}
#endif
