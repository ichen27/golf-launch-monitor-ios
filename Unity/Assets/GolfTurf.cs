using SwingScope.Coastal;
using UnityEngine;

namespace SwingScope
{
    internal static class FlagCloth
    {
        public static Mesh Create()
        {
            var cloth = new Mesh { name = "Flag" };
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
            return cloth;
        }
    }

    public sealed partial class CoveRange
    {
        Mesh teeGrass;
        Material grassMaterial;
        MeshFilter courseGrass;

        void LateUpdate()
        {
            if (!changingScene)
            {
                var p = ball.position;
                Shader.SetGlobalVector("_GolfBall", new Vector4(p.x, p.y, p.z, ball.localScale.x * .56f));
            }
        }

        Material Turf(string map)
        {
            var m = new Material(Resources.Load<Shader>("PebbleLand"));
            m.mainTexture = Resources.Load<Texture2D>(map);
            m.SetFloat("_Practice", map == "PebbleTurf" ? 0 : 1);
            m.SetTexture("_Green", library.green);
            m.SetTexture("_Fairway", library.fairway);
            m.SetTexture("_Rough", library.rough);
            m.SetTexture("_Sand", library.sand);
            return m;
        }

        MeshFilter GrassPatch(Transform parent)
        {
            var patch = new GameObject("Tee blades");
            patch.transform.SetParent(parent, false);
            var r = patch.AddComponent<MeshRenderer>();
            r.sharedMaterial = grassMaterial;
            r.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off;
            return patch.AddComponent<MeshFilter>();
        }

        void CreateTeeGrass()
        {
            grassMaterial = new Material(groveBark.shader);
            grassMaterial.SetFloat("_Kind", 3);
            teeGrass = Blades(false);
            GrassPatch(mat.transform).sharedMesh = teeGrass;
            foreach (int side in new[] { -1, 1 })
                for (int i = 0; i < 18; i++)
                {
                    var pos = new Vector3(side * (4.45f + .55f * Mathf.Sin(11 * i)), 0, i * .38f - 2.5f);
                    var model = i % 11 == 0 ? library.lupine : library.fescue;
                    var item = Instantiate(model, pos, Quaternion.Euler(0, i * 123, 0), mat.transform);
                    item.transform.localScale *= .68f + .17f * Mathf.Cos(5 * i);
                }
        }

        void PlaceTeeGrass()
        {
            if (!courseGrass)
                courseGrass = GrassPatch(coastline.transform);
            if (courseGrass.sharedMesh)
                Destroy(courseGrass.sharedMesh);
            courseGrass.sharedMesh = Blades(true);
        }

        Mesh Blades(bool course)
        {
            var blades = new Batch();
            var rng = new System.Random(course ? round.number + 320 : 520);
            float R() => (float)rng.NextDouble();
            var dark = Tint("#346126");
            var light = Tint("#97bd53");
            for (int i = 0; i < 16500; i++)
            {
                float a = R() * 6.283f, r = Mathf.Sqrt(R()) * 3.8f;
                if (r < .056f)
                    continue;
                var delta = new Vector2(Mathf.Cos(a), Mathf.Sin(a)) * r;
                var p = course ? coast.Ground(Hole.Tee + delta) : Horizontal(delta);
                var root = p - Vector3.up * .009f;
                var side = new Vector3(Mathf.Cos(i), 0, Mathf.Sin(i)) * .007f;
                var tip = p + new Vector3(.009f, .009f + .021f * R(), .008f * R());
                var color = Color.Lerp(dark, light, .18f + .82f * R());
                int k = blades.Count;
                blades.Add(root - side, color * .79f, 0, 0);
                blades.Add(root + side, color * .79f, 1, 0);
                blades.Add(tip, color, .5f, .12f);
                blades.Tri(k, k + 1, k + 2);
            }
            return blades.Build("Tee grass");
        }
    }
}
