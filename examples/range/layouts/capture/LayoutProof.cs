#if UNITY_EDITOR
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.Rendering.Universal;

namespace SwingScope
{
    // Copy to Assets in an isolated checkout for matched before/after frames.
    // Use the same fixture for both versions, including builds without CloseGrass.
    internal sealed class LayoutProof
    {
        internal static string Output => Environment.GetEnvironmentVariable("COVE_OUTPUT");
        readonly bool verify = Environment.GetEnvironmentVariable("COVE_VERIFY_LAYOUTS") == "1";
        readonly HashSet<string> only = new((Environment.GetEnvironmentVariable("LAYOUT_ONLY") ?? "")
                                               .Split(new[] { ',' }, StringSplitOptions.RemoveEmptyEntries));
        readonly HashSet<string> written = new();
        readonly RenderTexture target;
        readonly Texture2D image;
        int peak;

        readonly bool gameplay;
        internal LayoutProof(bool gameplay = false)
        {
            this.gameplay = gameplay;
            int w = gameplay ? 1748 : int.Parse(Environment.GetEnvironmentVariable("PIXELS") ?? "1280");
            int h = gameplay ? 804 : w * 9 / 16;
            Directory.CreateDirectory(Output);
            ShaderUtil.allowAsyncCompilation = false;
            QualitySettings.anisotropicFiltering = AnisotropicFiltering.Enable;
            var asset = (UniversalRenderPipelineAsset)GraphicsSettings.currentRenderPipeline;
            asset.msaaSampleCount = 1;
            target = new RenderTexture(w, h, 24, RenderTextureFormat.ARGB32) { antiAliasing = 1 };
            if (!target.Create())
                throw new InvalidOperationException("Failed to create capture surface");
            image = new Texture2D(w, h, TextureFormat.RGB24, false);
            Time.captureFramerate = 24;
            Debug.Log($"LAYOUT {Application.unityVersion} {SystemInfo.graphicsDeviceType} {w}x{h} verify={verify}");
        }

        internal void Prepare(Camera camera)
        {
            camera.enabled = false;
            camera.allowMSAA = false;
            camera.targetTexture = target;
            camera.aspect = (float)image.width / image.height;
            camera.rect = new Rect(0, 0, 1, 1);
        }

        // Keep height, direction, ball size and crop independent of vegetation.
        // Landing and inspection points are actual vertices of each terrain mesh.
        internal static void Lie(Camera camera, Transform ball, Vector3 ground, Vector3 direction,
                                 float metresPerUnit, float behind, float lift, bool towardPin = false)
        {
            GolfScale.PlaceBall(ball, ground, metresPerUnit);
            direction.y = 0;
            camera.fieldOfView = 39;
            camera.transform.position = ground - direction.normalized * behind + Vector3.up * lift;
            camera.transform.LookAt(ball.position + Vector3.up * (.091f * behind));
            // Place an on-axis pin on a pixel centre. At one sample per pixel
            // a regulation pole can otherwise fall between both centre columns.
            if (towardPin)
            {
                float slope = Mathf.Tan(camera.fieldOfView * Mathf.Deg2Rad * .5f) / camera.pixelHeight;
                camera.transform.Rotate(0, Mathf.Atan(slope) * Mathf.Rad2Deg, 0, Space.Self);
            }
        }

        // Exercise the runtime hook while the rest of the controller is paused.
        static void Refresh(MonoBehaviour owner, Transform ball)
        {
            var b = ball.position;
            Shader.SetGlobalVector("_GolfBall", new Vector4(b.x, b.y, b.z, ball.localScale.x * .56f));
            owner.SendMessage("UpdateCloseGrass", SendMessageOptions.DontRequireReceiver);
        }

        void CheckGrass(string key, MonoBehaviour owner, Camera camera, Transform ball)
        {
            var obj = GameObject.Find("Grass around the ball");
            if (!obj || obj.scene != owner.gameObject.scene || !obj.GetComponent<MeshRenderer>().enabled)
                throw new InvalidOperationException("No active grass in " + key);
            var mesh = obj.GetComponent<MeshFilter>().sharedMesh;
            int count = mesh.vertexCount / 3;
            var b = ball.position;
            var nearest = mesh.bounds.ClosestPoint(b);
            if (count < 1 || count > 65700 || Vector3.Distance(b, nearest) > .35f)
                throw new InvalidOperationException($"Stale grass at {key}, ball={b} bounds={mesh.bounds}");
            peak = Mathf.Max(peak, count);
            Debug.Log($"LAYOUT triangles {key} {count}");
            if (!key.EndsWith("-fescue"))
                return;

            // Verify that this location has actual stems near the ball and all
            // three distant layers in yards, including on the metre-based course.
            var vertices = mesh.vertices;
            var tips = new List<Vector4>(vertices.Length);
            mesh.GetUVs(0, tips);
            float yard = PebbleCourse.Yard * ball.localScale.x / GolfScale.BallDiameter;
            int[] bands = new int[4];
            for (int i = 2; i < vertices.Length; i += 3)
            {
                var root = vertices[i] - (Vector3)tips[i];
                float d = new Vector2(root.x - b.x, root.z - b.z).magnitude / yard;
                if (tips[i].w == 0)
                {
                    if (d < .3f)
                        bands[0]++;
                    continue;
                }
                int layer = Mathf.FloorToInt(tips[i].w / 4);
                if (layer < 0 || layer > 2 || d > 14.8f)
                    throw new InvalidOperationException($"Invalid grass extent at {key}, band={layer} d={d}");
                if (d >= (1 << layer) && d < (2 << layer))
                    bands[layer + 1]++;
            }
            if (bands.Any(n => n == 0))
                throw new InvalidOperationException("Missing grass layer at " + key);
            Debug.Log($"LAYOUT layers {key} " + string.Join(",", bands));

            var renderer = obj.GetComponent<MeshRenderer>();
            void Expect(bool visible, string reason)
            {
                Refresh(owner, ball);
                if ((renderer.enabled && obj.activeInHierarchy) != visible)
                    throw new InvalidOperationException($"Incorrect grass visibility during {reason} in {key}");
            }
            camera.orthographic = true;
            Expect(false, "overview");
            camera.orthographic = false;
            Expect(true, "return from overview");
            ball.position = b + Vector3.up * 2;
            Expect(false, "flight");
            ball.position = b;
            Expect(true, "landing");
            var from = camera.transform.position;
            camera.transform.position = from + Vector3.up * 40;
            Expect(false, "flyover");
            camera.transform.position = from;
            Expect(true, "return from flyover");
        }

        internal void Capture(string name, MonoBehaviour owner, Camera camera, Transform ball)
        {
            Refresh(owner, ball);
            if (verify && !gameplay)
                CheckGrass(name, owner, camera, ball);
            if (only.Count != 0 && !only.Contains(name))
                return;
            if (!written.Add(name))
                throw new InvalidOperationException("Duplicate frame " + name);
            var b = ball.position;
            var center = camera.WorldToViewportPoint(b);
            if (!(center.z > 0 && center.x > 0 && center.x < 1 && center.y > 0 && center.y < 1))
                throw new InvalidOperationException($"Ball outside {name} at {center}");
            Debug.Log($"LAYOUT frame {name} ball={b:F4} eye={camera.transform.position:F4} " +
                      $"direction={camera.transform.forward:F5} fov={camera.fieldOfView:F3} center={center:F5}");
            camera.Render();
            var previous = RenderTexture.active;
            try
            {
                RenderTexture.active = target;
                image.ReadPixels(new Rect(0, 0, image.width, image.height), 0, 0, false);
            }
            finally
            {
                RenderTexture.active = previous;
            }
            if (gameplay)
                File.WriteAllBytes(Path.Combine(Output, name + ".jpg"), image.EncodeToJPG(94));
            else
                File.WriteAllBytes(Path.Combine(Output, name + ".png"), image.EncodeToPNG());
        }

        internal void Finish(LinksStyle style, int expected = 62)
        {
            target.Release();
            UnityEngine.Object.Destroy(target);
            UnityEngine.Object.Destroy(image);
            foreach (var shader in new[] { style.surface, style.grove, style.finish })
                if (!shader || !shader.isSupported || ShaderUtil.ShaderHasError(shader))
                    throw new InvalidOperationException("Unsupported layout shader " + shader);
            if (only.Count == 0 ? written.Count != expected : !written.SetEquals(only))
                throw new InvalidOperationException("Incomplete layout set, wrote " + written.Count);
            Debug.Log($"LAYOUT frames={written.Count} peak={peak}");
        }
    }

    public sealed partial class CoveRange
    {
        // The session fixture is optional. The older comparison project can
        // still compile this file without the new terrain sampling types.
        partial void SelectSessionProof(ref IEnumerator sequence);

        public static void ProveLayouts()
        {
            EditorSceneManager.OpenScene("Assets/CypressCove.unity");
            GolfScaleValidation.Validate();
            ShaderUtil.allowAsyncCompilation = false;
            EditorApplication.EnterPlaymode();
        }

        [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.AfterSceneLoad)]
        static void RunLayouts()
        {
            if (string.IsNullOrEmpty(LayoutProof.Output))
                return;
            try
            {
                var owner = FindFirstObjectByType<CoveRange>();
                if (!owner || !owner.eye || !owner.lanes)
                    throw new InvalidOperationException("Cypress Cove did not initialize");
                var sequence = owner.InspectLayouts();
                owner.SelectSessionProof(ref sequence);
                owner.StartCoroutine(StepLayouts(sequence));
            }
            catch (Exception ex)
            {
                Debug.LogException(ex);
                EditorApplication.Exit(1);
            }
        }

        static IEnumerator StepLayouts(IEnumerator sequence)
        {
            while (true)
            {
                bool more;
                try
                {
                    more = sequence.MoveNext();
                }
                catch (Exception ex)
                {
                    Debug.LogException(ex);
                    EditorApplication.Exit(1);
                    yield break;
                }
                if (!more)
                    break;
                yield return sequence.Current;
            }
            Debug.Log("LAYOUT COMPLETE");
            EditorApplication.Exit(0);
        }

        IEnumerator InspectLayouts()
        {
            testPlayer = true;
            enabled = false;
            display = new DisplayFrame { view = new Rect(0, 0, 1, 1) };
            var proof = new LayoutProof();
            proof.Prepare(eye);
            Switch(Mode.Range);
            for (int i = 0; i < 3; i++)
            {
                eye.Render();
                yield return null;
            }
            void Capture(string name) => proof.Capture(name, this, eye, ball);
            // Preserve the tee and flag uniforms even on older materials
            // whose unlisted vector properties were reset on shader warmup.
            foreach (var field in new[] { lanes, targets })
            {
                var deck = field.GetVector("_Tee");
                Debug.Log($"LAYOUT tee direction {field.GetFloat("_Layout")} {deck}");
                if (deck.w < .99f && Environment.GetEnvironmentVariable("COVE_VERIFY_LAYOUTS") == "1")
                    throw new InvalidOperationException("Missing tee direction after warmup.");
                field.SetVector("_Tee", new Vector4(0, 0, 0, 1));
                field.SetVector("_PinSize", new Vector4(GolfScale.PoleHeight, GolfScale.FlagWidth,
                    GolfScale.FlagHeight, GolfScale.CupRadius) / PebbleCourse.Yard);
            }
            lanes.SetVector("_Pin", new Vector4(model.spots[0].x, model.spots[0].z, 0, 0));
            Capture("range-tee");
            LayoutProof.Lie(eye, ball, practiceGround.At(-43, 94), new Vector3(.45f, 0, 1),
                            PebbleCourse.Yard, 1.55f, .58f);
            Capture("range-fescue");
            yield return null;

            Switch(Mode.Pins);
            Capture("pin-tee");
            foreach (var pin in model.pins)
            {
                Select(pin);
                float z = .5f * Mathf.Round(2 * (pin.z - pin.radius - 1.5f));
                var lie = pinGround.At(pin.x, z);
                LayoutProof.Lie(eye, ball, lie, Vector3.forward, PebbleCourse.Yard, 3.1f, .83f, true);
                Capture($"pin-{pin.yd:D3}");
                yield return null;
            }
            LayoutProof.Lie(eye, ball, pinGround.At(41, 95), new Vector3(-1, 0, .68f),
                            PebbleCourse.Yard, 1.77f, .65f);
            var seat = eye.transform.position;
            if (seat.y - pinGround.At(seat.x, seat.z).y < .25f)
                throw new InvalidOperationException("Rough inspection camera too close to terrain");
            Capture("pin-rough");
            LayoutProof.Lie(eye, ball, pinGround.At(-68, 270), new Vector3(.7f, 0, 1),
                            PebbleCourse.Yard, 1.55f, .61f);
            Capture("pin-fescue");
            yield return null;

            // Fixed 1 m DEM cells, not calculated shot results. Use a fairway
            // at driving distance or the front surround on the four par threes.
            Vector2Int[] cells = {
                new(352, 449), new(613, 512), new(727, 669), new(882, 882), new(1103, 1040), new(1152, 1144),
                new(1020, 1453), new(1198, 1333), new(1530, 1365), new(1770, 1637), new(1918, 1634),
                new(1862, 1441), new(1655, 1357), new(1318, 1113), new(1160, 692), new(901, 680),
                new(616, 975), new(451, 853)
            };
            round = new Round { number = 0, pos = coast.holes[0].Tee };
            Switch(Mode.Pebble);
            for (int i = 0; i < coast.holes.Length; i++)
            {
                if (i != 0)
                    StartHole(i); // testPlayer suppresses writes to the saved round.
                yield return null;
                if (Environment.GetEnvironmentVariable("COVE_VERIFY_LAYOUTS") == "1")
                {
                    // Compare each vertex within the signed contour band to
                    // the original map. On Pebble the fourth field is the tee.
                    var cuts = new List<Vector4>();
                    var cover = new List<Vector3>();
                    terrain.GetUVs(2, cuts);
                    terrain.GetUVs(1, cover);
                    int teeSamples = 0;
                    for (int j = 0; j < cuts.Count; ++j)
                    {
                        var c = cuts[j];
                        if (c.w <= 0 || c.w > 3.5f || c.w >= Mathf.Min(c.x, c.z))
                            continue;
                        if (Mathf.Abs(cover[j].z - c.w) > .001f)
                            throw new InvalidOperationException("Rough missed a surveyed tee");
                        teeSamples++;
                    }
                    if (teeSamples == 0)
                        throw new InvalidOperationException("No tee boundary to test");
                    Debug.Log($"LAYOUT tee samples {i + 1} {teeSamples}");
                }
                Capture($"pebble-{i + 1:D2}-tee");
                var p = new Vector2(cells[i].x + .5f, cells[i].y + .5f);
                var cut = fairways.Cuts(p.x, -p.y);
                if (cut.y <= 0 || cut.w <= 0 || (Hole.par == 3 ? cut.x <= 0 || cut.x > 1.3f : cut.z >= 0))
                    throw new InvalidOperationException($"Landing cell changed on hole {i + 1}: {cut}");
                LayoutProof.Lie(eye, ball, fairways.At(p), Horizontal(Hole.Pin - p), 1, 2.8f, .73f, true);
                Capture($"pebble-{i + 1:D2}-landing");
                if (i == 5)
                {
                    LayoutProof.Lie(eye, ball, fairways.At(1176.5f, -1154.5f), new Vector3(-1, 0, -.48f),
                                    1, 1.75f, .51f);
                    Capture("pebble-rough");
                    LayoutProof.Lie(eye, ball, fairways.At(1191.5f, -1160.5f), new Vector3(-1, 0, -.37f),
                                    1, 1.57f, .62f);
                    Capture("pebble-fescue");
                }
                yield return null;
            }

            eye.targetTexture = null;
            display.mode = 3;
            var enter = EnterTour();
            while (enter.MoveNext())
                yield return enter.Current;
            if (!tour || world.gameObject.activeInHierarchy)
                throw new InvalidOperationException("Tour layout not activated");
            foreach (var step in tour.InspectTourLayouts(proof))
                yield return step;
            var leave = LeaveTour();
            while (leave.MoveNext())
                yield return leave.Current;
            if (tour || !world.gameObject.activeInHierarchy || round.number != 17)
                throw new InvalidOperationException("Failed to restore the Pebble layout");
            proof.Finish(style);
        }
    }

    public sealed partial class TourRange
    {
        internal IEnumerable InspectTourLayouts(LayoutProof proof)
        {
            enabled = false;
            proof.Prepare(eye);
            heading = Aim;
            scout = 0;
            ShowAddress();
            void Capture(string name) => proof.Capture(name, this, eye, ball);
            Capture("tour-tee");
            shadow.gameObject.SetActive(false);
            // Chosen to clear the seven individual sand traps around the greens.
            Vector2[] points = { new(-13.5f, 66.5f), new(26.5f, 96.5f), new(-4.5f, 148),
                                 new(-46, 197), new(27.5f, 259) };
            void Lie(float x, float z, Vector3 direction, float behind, float lift, bool towardPin = false)
            {
                var at = new Vector3(x, Ground(x, z), z);
                LayoutProof.Lie(eye, ball, at, direction, Yard, behind, lift, towardPin);
                land.SetVector("_Shadow", new Vector4(x + GolfScale.BallRadius / Yard, z, 1, 0));
            }
            for (int i = 0; i < greens.Length; i++)
            {
                var p = points[i];
                var g = greens[i];
                var to = new Vector3(g.pos.x - p.x, 0, g.pos.y - p.y);
                Lie(p.x, p.y, to, 3.2f, .83f, true);
                Capture($"tour-{g.yards:D3}");
                yield return null;
            }
            Lie(-48, 128, new Vector3(1, 0, .48f), 1.85f, .55f);
            Capture("tour-rough");
            Lie(-61, 130, new Vector3(.69f, 0, 1), 1.55f, .63f);
            Capture("tour-fescue");

            // Use the real in-game tracking camera at impact, with a synthetic
            // stock practice shot. Previewing the samples does not record a score.
            var shot = Simulate(80, 0, 0).flight;
            current = shot.path[shot.impact] / Yard;
            follow = true;
            chase = 1;
            DrawShot(shot, shot.impact, 1, 0);
            float gap = Vector3.Distance(eye.transform.position, ball.position);
            if (gap < 14 || gap > 18)
                throw new InvalidOperationException("Expected the wide Tour follow camera");
            Capture("tour-impact");
            eye.targetTexture = null;
        }
    }
}
#endif
