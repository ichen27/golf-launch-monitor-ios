#if UNITY_EDITOR
// This fixture runs in a disposable copy of the range. See ../README.md.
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

        static string Output => Environment.GetEnvironmentVariable("TURF_OUTPUT");

        public static void ProveTurf()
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
            string[] split = { "before", "after" };
            foreach (string part in split)
                Directory.CreateDirectory(Path.Combine(Output, part));
            testPlayer = true;
            display = new DisplayFrame { view = new Rect(0, 0, 1, 1) };
            Switch(Mode.Range);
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
            var current = lanes.shader;
            var old = AssetDatabase.LoadAssetAtPath<Shader>("Assets/Original.shader");
            if (!old || !current || ShaderUtil.ShaderHasError(old) || ShaderUtil.ShaderHasError(current))
                throw new Exception("Bad shaders");
            var renderer = range.GetComponentsInChildren<Renderer>().First(r => r.sharedMaterial == lanes);
            var original = new Material(lanes);
            original.shader = old;
            original.CopyPropertiesFromMaterial(lanes);
            foreach (string prop in new[] { "_Tee", "_Pin", "_PinSize" })
            {
                Debug.Log($"TURF {prop} {lanes.GetVector(prop)} {original.GetVector(prop)}");
                original.SetVector(prop, lanes.GetVector(prop));
            }
            var grass = lanes.GetTexture("_FairwayCut");
            var rough = lanes.GetTexture("_Rough");
            Debug.Log(
                $"TURF {Application.unityVersion} {SystemInfo.graphicsDeviceType} samples={asset.msaaSampleCount} {width}x{height} {current.name} {renderer.name} grass={grass.name} aniso={grass.anisoLevel} rough={rough.anisoLevel} {QualitySettings.anisotropicFiltering} color={QualitySettings.activeColorSpace}");
            static Vector3 V(float[] v) => new Vector3(v[0], v[1], v[2]);
            Time.captureFramerate = 24;
            for (int j = 0; j < 3; j++)
            {
                eye.Render();
                yield return null;
            }
            // Reapply the same unexposed layout vectors after shader warm-up.
            foreach (var m in new[] { lanes, original })
            {
                m.SetVector("_Tee", new Vector4(0, 0, 0, 1));
                m.SetVector("_Pin", new Vector4(model.spots[0].x, model.spots[0].z, 0, 0));
                m.SetVector("_PinSize", new Vector4(GolfScale.PoleHeight, GolfScale.FlagWidth, GolfScale.FlagHeight,
                                                    GolfScale.CupRadius) /
                                            PebbleCourse.Yard);
            }
            // Key 300 uses the embedded camera for the same contact as track frame 180.
            foreach (int k in templates)
            {
                int idx = k == 300 ? 180 : k;
                var p = movie[idx];
                if (k == 300)
                {
                    // Call the app's range camera with one sample at fairway contact.
                    display.mode = (int)Mode.Range;
                    display.path = new[] { p.ball[2] * PebbleCourse.Yard, 0f, GolfScale.BallRadius };
                    display.progress = 1;
                    display.downrange = display.path[0];
                    DrawSession();
                }
                else
                {
                    ball.position = V(p.ball);
                    eye.transform.position = V(p.eye);
                    eye.transform.LookAt(V(p.aim));
                    eye.fieldOfView = p.fov;
                }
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
                for (int pass = 0; pass < 2; pass++)
                {
                    renderer.sharedMaterial = pass == 0 ? original : lanes;
                    eye.Render();
                    var prev = RenderTexture.active;
                    RenderTexture.active = rt;
                    image.ReadPixels(new Rect(0, 0, width, height), 0, 0, false);
                    RenderTexture.active = prev;
                    File.WriteAllBytes(Path.Combine(Output, split[pass], k.ToString("D4") + ".png"),
                                       image.EncodeToPNG());
                }
                yield return null;
            }
            if (ShaderUtil.ShaderHasError(old) || ShaderUtil.ShaderHasError(current))
                throw new Exception("Shader compilation failed");
            eye.targetTexture = null;
            rt.Release();
            Destroy(image);
            Destroy(original);
            Destroy(rt);
        }
    }
}
#endif
