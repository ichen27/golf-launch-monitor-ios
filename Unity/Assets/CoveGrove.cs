using System.Linq;
using SwingScope.Coastal;
using UnityEngine;
using UnityEngine.Rendering;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        Material groveBark, groveLeaves;

        // Spend the detail budget along the line of play, including the approach
        // on doglegs. The overhead maps and 3D scenery share the same anchors.
        float DistanceToPlay(CoveModel.Tree tree, bool course)
        {
            var p = new Vector2(tree.x, -tree.z);
            if (!course)
                return tree.x * tree.x + tree.z * tree.z * .14f;
            var route = Hole.route;
            float best = float.MaxValue;
            for (int i = 1; i < route.Length; i++)
            {
                var line = route[i] - route[i - 1];
                var offset = p - route[i - 1];
                float t = Mathf.Clamp01(Vector2.Dot(offset, line) / Mathf.Max(.01f, line.sqrMagnitude));
                best = Mathf.Min(best, (offset - line * t).sqrMagnitude);
            }
            return best;
        }

#if UNITY_WEBGL && !UNITY_EDITOR
        // The outer stands share the grove's two batches. Three sloping sprays
        // cover the crown both in profile and from the north-up camera.
        static void DistantTree(Batch wood, Batch leaves, Vector3 foot, float h, float w, float phase)
        {
            var fork = foot + new Vector3(-.14f * w, .43f * h, 0);
            wood.Limb(foot, fork, Mathf.Min(.18f, .029f * h), .012f * h);
            bool pine = h > w * 3.14f;
            var shade = new Color(.12f, .30f, .21f);
            var light = new Color(.46f, .53f, .26f);
            for (int j = 0; j < 3; j++)
            {
                float angle = phase + j * (2 * Mathf.PI / 3);
                var spread = new Vector3(Mathf.Cos(angle), 0, Mathf.Sin(angle));
                float rise = h * ((pine ? .48f : .36f) + .047f * Mathf.Sin(angle * 4));
                var tip = fork + spread * (w * (pine ? .65f : 1.1f)) + Vector3.up * rise;
                var tint = Color.Lerp(shade, light, .44f + .31f * Mathf.Cos(phase + j * 2));
                leaves.Bough(fork, tip, w * 1.12f, tint);
            }
        }
#endif

        Mesh Grove(CoveModel.Tree[] trees, LinksTerrain map)
        {
            var root = new GameObject("Windward cypress");
            root.transform.SetParent(group, false);
            bool course = coastline && group == coastline.transform;
            bool pins = group.name == "Field";
            if (!groveBark)
            {
                groveBark = new Material(
                    library.cypress.transform.Find("Trunk").GetComponent<MeshRenderer>().sharedMaterial);
                groveLeaves = new Material(groveBark.shader) { mainTexture = library.needles };
                groveLeaves.SetFloat("_Kind", 1);
            }
            var wood = new Batch();
            var leaves = new Batch();
            var up = Vector3.up;
            int budget = Application.isMobilePlatform ? 14 : 32;
            foreach (var tree in trees.OrderBy(t => DistanceToPlay(t, course)))
            {
#if UNITY_WEBGL && !UNITY_EDITOR
                // Sample the rendered triangle, especially where the distant
                // mesh spans several metres of sloped ground.
                var ground = course ? map.CameraGround(tree.x, -tree.z) : map.At(tree.x, tree.z);
                var foot = ground - up * .24f;
#else
                var foot = map.At(tree.x, tree.z) - Vector3.up * .24f;
#endif
                if (foot.y <= map.water)
                    continue;
                float h = tree.h, w = tree.w;
                float phase = Mathf.Repeat(tree.x * 7.81f + tree.z * 3.71f, 6.28f);
#if UNITY_WEBGL && !UNITY_EDITOR
                if (course && DistanceToPlay(tree, true) > 160f * 160f)
                {
                    DistantTree(wood, leaves, foot, h, w, phase);
                    continue;
                }
#endif
                if (budget-- > 0)
                {
                    bool pine = h > w * 3.14f;
                    bool willow = !course && !pine && (pins ? tree.x > 12 : tree.x > 0 && tree.z < 106);
                    var prefab = pine ? library.pine : willow ? library.willow : library.cypress;
                    var go = Instantiate(prefab, foot, Quaternion.Euler(0, phase * Mathf.Rad2Deg, 0),
                                         root.transform);
                    float width = w / (pine ? 3.3f : 5.5f);
                    go.transform.localScale = new Vector3(width, h / (pine ? 15f : 9.4f), width);
                    continue;
                }
                // The rest of the grove shares two draws instead of duplicating
                // detailed meshes for hundreds of distant trees on each hole.
                var fork = foot + new Vector3(-.17f * w, .34f * h, 0);
                wood.Limb(foot, fork, h * .036f, h * .023f);
                for (int j = 0; j < 8; j++)
                {
                    float angle = phase + j * 2.4f;
                    var dir = new Vector3(Mathf.Cos(angle), 0, Mathf.Sin(angle));
                    var center = fork + dir * w * (j == 0 ? .1f : .91f) +
                                 up * h * (j == 0 ? .38f : .26f + .08f * Mathf.Sin(3 * angle));
                    wood.Limb(fork, center, h * .015f, h * .006f);
                    var color =
                        Color.Lerp(Tint("#1e5035"), Tint("#829744"), .44f + .33f * Mathf.Sin(angle * 4));
                    leaves.Bough(center - up * .08f * h, center + dir * w * .66f + up * h * .29f, w * 1.07f,
                                 color);
                }
            }
            Mesh trunks = wood.Build("Trunks"), sprays = leaves.Build("Sprays");
            var mesh = new Mesh { name = "Distant grove", indexFormat = IndexFormat.UInt32 };
            mesh.CombineMeshes(
                new[] { new CombineInstance { mesh = trunks }, new CombineInstance { mesh = sprays } }, false,
                false);
            Destroy(trunks);
            Destroy(sprays);
            root.AddComponent<MeshFilter>().sharedMesh = mesh;
            root.AddComponent<MeshRenderer>().sharedMaterials = new[] { groveBark, groveLeaves };
            return mesh;
        }
    }
}
