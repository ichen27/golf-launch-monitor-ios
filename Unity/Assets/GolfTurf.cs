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
        LinksTerrain fairways, practiceGround, pinGround;
        GameObject dome, holeDetails;
        Material grassMaterial, rockMaterial, bluffMaterial, practiceSea;
        Mesh drillGround, rangeWater, pinWater;
        readonly System.Collections.Generic.List<Mesh> fieldDetails = new(), holeMeshes = new();

        void LateUpdate()
        {
            if (!changingScene)
            {
#if !UNITY_WEBGL || UNITY_EDITOR
                FitView();
                UpdateCloseGrass();
                if (mode == Mode.Pebble)
                    yardage.Update(world, 2 * round.number + (daylight ? 0 : 1),
                                   Horizontal((Hole.Tee + Hole.Pin) * .5f), Horizontal(Hole.Direction),
                                   Hole.MapSize, embeddedCourse: display != null);
                else
                    yardage.Update(world, practice ? 40 : 41, new Vector3(0, 0, 160), Vector3.forward, 360,
                                   true);
#endif
                var p = ball.position;
                Shader.SetGlobalVector("_GolfBall", new Vector4(p.x, p.y, p.z, ball.localScale.x * .56f));
            }
        }

        Material Dressing(int kind, Texture main)
        {
            var m = new Material(style.grove) { mainTexture = main };
            m.SetFloat("_Kind", kind);
            m.SetTexture("_RockNormal", style.cliffNormal);
            return m;
        }

        void PrepareLinks()
        {
            dome = Instantiate(library.sky, eye.transform, false);
            grassMaterial = Dressing(3, null);
            rockMaterial = Dressing(2, style.cliff);
            bluffMaterial = Dressing(4, style.cliff);
            practiceSea = style.Sea(false);
            practiceGround = new LinksTerrain(LinksStyle.Layout.Range, null, model);
#if UNITY_WEBGL && !UNITY_EDITOR
            practiceGround.ReplayPlane = true;
#else
            pinGround = new LinksTerrain(LinksStyle.Layout.Pins);
#endif
        }

        void ClearHoleDetails()
        {
            if (holeDetails)
            {
                holeDetails.SetActive(false);
                Destroy(holeDetails);
            }
            foreach (var mesh in holeMeshes)
                Destroy(mesh);
            holeMeshes.Clear();
        }

        // The range's fairway outline spans the whole tee. Use the local deck
        // and widening apron from Links.shader before blending into that cut.
        static float RangeRough(float x, float z, Vector4 cut, float patch)
        {
            if (cut.x < .6f || cut.y < .2f)
                return 0;
            float deck = new Vector2(.87f * x, .66f * z).magnitude - 2.64f;
            float margin = Mathf.Abs(x) - (2.42f + .33f * Mathf.Max(0, z));
            float approach = Mathf.SmoothStep(0, 1, Mathf.InverseLerp(11, 28, z));
            float apron = Mathf.Lerp(margin, cut.z, approach);
            float clearance = Mathf.Min(deck, apron);
            float edge = Mathf.SmoothStep(0, 1, Mathf.InverseLerp(.25f, 1.5f, clearance));
            float cluster = Mathf.SmoothStep(0, 1, Mathf.InverseLerp(.32f, .58f, patch));
            return .7f * edge * cluster;
        }

        // Place the same Tour clumps and shelves along each map's own contours.
        void DressMap(LinksTerrain map, Mesh terrainMesh, Transform parent, Vector3 tee, Vector3 forward)
        {
            // The kit and its procedural planting sizes are authored in yards.
            float yard = map.Course ? PebbleCourse.Yard : 1;
            var meshes = map.Course ? holeMeshes : fieldDetails;
            if (map.Course)
            {
                ClearHoleDetails();
                holeDetails = new GameObject("Hole undergrowth");
                holeDetails.transform.SetParent(parent, false);
                parent = holeDetails.transform;
            }
            var random = new System.Random(map.Course ? 701 + round.number : map.pins ? 199 : 337);
            float R(float a, float b) => Mathf.Lerp(a, b, (float)random.NextDouble());
            var herbs = new Batch();
            var stone = new Batch();
            var brush = new Batch();
            var planting = new LinksPlanting(stone, herbs, random, map.water);
            var olive = Tint("#657626");
            var oat = Tint("#EAC177");
            var shortGrass = Tint("#629338");
            var roughGrass = Tint("#557D38");
            var deepGrass = Tint("#405E2E");
            var right = Vector3.Cross(Vector3.up, forward);
            void Plant(Vector3 p, int i, float size)
            {
                float yaw = R(0, 360);
                if (size <= 0)
                    return;
                var prefab = i % 5 == 0 ? library.lupine : i % 4 == 0 ? library.broom : library.fescue;
                var item = Instantiate(prefab, p, Quaternion.Euler(0, yaw, 0), parent);
                item.transform.localScale *= size * yard;
            }
            // Group trees off the shoulders of the tee. Preserve unwooded
            // coastal holes and keep crowns clear of the line to each target.
            void Specimen(float offset, float along, float scale, float yaw)
            {
                var pos = tee + forward * along + right * offset;
                var p = map.At(pos.x, pos.z);
                var groundCut = map.Cuts(p.x, p.z);
                if (p.y < map.water + 1 || groundCut.x < 1 || groundCut.y < 1)
                    return;
                if (map.Course && (groundCut.w < .8f || groundCut.z < .5f))
                    return;
                var item =
                    Instantiate(library.cypress, p - Vector3.up * .12f, Quaternion.Euler(0, yaw, 0), parent);
                item.transform.localScale *= scale * yard;
            }
            if (!map.Course)
            {
                Specimen(map.pins ? -17.8f : -16.5f, 17, 1.05f, 103);
                Specimen(-25.8f, 27, .88f, -47);
                Specimen(-35, 47, .92f, 74);
                Specimen(-40, 58, .97f, 99);
                Specimen(-58, 116, 1.21f, 152);
                Specimen(-64, 124, .85f, 30);
                Specimen(57, 151, 1.18f, 92);
                Specimen(64, 167, 1.06f, 182);
                Specimen(-55, 226, 1.18f, 109);
                if (!map.pins)
                    Specimen(23, 23, .87f, 36);
            }
            else if (round.number < 3 || (round.number >= 10 && round.number <= 15))
            {
                float side = round.number % 2 == 0 ? -1 : 1;
                Specimen(side * 10.3f, 18, 1.11f, 71 + round.number * 31);
                Specimen(side * 19, 29, .94f, 89 - round.number * 13);
            }
            // Mixed pine stands frame the inland holes and the outer practice banks.
            // Keep the open coastal holes and the approaches to the flags clear.
            if (!map.Course || round.number < 3 || (round.number >= 10 && round.number <= 15))
                for (int i = 0; i < 22; i++)
                {
                    float sign = (i < 9 ? -1 : 1);
                    float along = i < 9 ? 40 : 67;
                    float offset = map.Course ? (i < 9 ? 21 : 28) : (i < 9 ? 36 : 47);
                    var at = tee + right * (sign * (offset + R(-5, 9))) + forward * (along + R(-14, 18));
                    var p = map.At(at.x, at.z);
                    var cut = map.Cuts(p.x, p.z);
                    if (p.y < map.water + 1.45f || cut.x < 3 || cut.y < 2 ||
                        (map.Course && (cut.w < 2 || cut.z < 2)))
                        continue;
                    var pine = Instantiate(library.pine, p - Vector3.up * .23f, Quaternion.Euler(0, i * 137, 0),
                                           parent);
                    pine.transform.localScale *= R(.71f, 1.26f) * yard;
                }
            // Staggered understory gives depth to the tee without crossing the shot corridor.
            for (int i = 0; i < 18; i++)
            {
                float side = (i % 2 == 0 ? 1 : -1);
                float z = R(4, 33);
                float x = side * (R(3.1f, 6.9f) + z * R(.34f, .54f));
                var at = tee + right * x + forward * z;
                for (int j = 0; j < 9; j++)
                {
                    var root = map.At(at.x + R(-1.85f, 1.85f), at.z + R(-1.76f, 1.76f));
                    var cut = map.Cuts(root.x, root.z);
                    if (root.y < map.water + .58f || cut.y < .38f || cut.x < 1 || (map.Course && cut.w < .65f))
                        continue;
                    planting.Heath(brush, root, yard * R(.52f, 1.16f));
                    if (j == 0)
                        Plant(root, i, R(.86f, 1.47f));
                }
            }
            // A low, clean strip through the middle keeps the ball and markers visible.
            for (int i = 0; i < 12600; i++)
            {
                bool edge = i >= 5100;
                float z = R(-2.7f, edge ? 14 : 3.1f);
                float x =
                    edge ? (i % 2 == 0 ? 1 : -1) * (R(1.97f, 5.9f) + .32f * Mathf.Max(0, z)) : R(-3.3f, 3.3f);
                var pos = tee + right * x + forward * z;
                var surface = map.Cuts(pos.x, pos.z);
                var p = new Vector3(pos.x, map.Height(pos.x, pos.z, surface), pos.z);
                if (p.y <= map.water + .15f || (p - tee).sqrMagnitude < .012f)
                    continue;
                float patch = Mathf.PerlinNoise(x * .92f, z * .86f);
                float growth = 1;
#if UNITY_WEBGL && !UNITY_EDITOR
                // Keep tall tufts and wildflowers outside maintained tee decks,
                // adjoining fairways and greens, including the other tee boxes.
                if (edge && !map.ReplayPlane)
                {
                    if ((map.Course && surface.w < .35f) || surface.z < .25f ||
                        surface.x < .6f || surface.y < .2f)
                        continue;
                }
#else
                if (edge && map.layout == LinksStyle.Layout.Range)
                    growth = RangeRough(x, z, surface, patch);
#endif
                // Consume the same seeded draws even at excluded sites so the
                // rest of the grove, rocks and bunkers stay in place.
                if (edge && i % 239 == 0 && Mathf.Abs(x) > 3.75f)
                    Plant(p, i, R(.55f, 1.07f) * (growth > .35f ? growth : 0));
                float length = edge ? R(.13f, .82f) * patch * Mathf.InverseLerp(1.99f, 2.77f, Mathf.Abs(x))
                                    : R(.021f, .036f);
                planting.Tuft(p, yard * length * growth,
                              edge ? Color.Lerp(olive, oat, patch * R(.48f, 1.5f))
                                   : Color.Lerp(shortGrass, olive, R(0, .46f)),
                              growth == 1 || length * growth > .017f);
            }
            var vertices = terrainMesh.vertices;
            var normals = terrainMesh.normals;
            var cuts = new System.Collections.Generic.List<Vector4>();
            terrainMesh.GetUVs(2, cuts);
            var cover = new System.Collections.Generic.List<Vector3>(vertices.Length);
            terrainMesh.GetUVs(1, cover);
            int shelves = 0, clumps = 0, bushes = 0, heath = 0;
            var green = map.Course ? map.At(Hole.Pin) : Vector3.zero;
            for (int j = 0; j < vertices.Length; j++)
            {
                var p = vertices[j];
                var cut = cuts[j];
                bool coast = map.Course ? p.y > .8f && p.y < 3.3f : Mathf.Abs(cut.w) < 1.9f;
                if (map.Course && normals[j].y < .84f && cut.x > 1 && cut.y > 1 && cut.z > 1 && p.y > 2 &&
                    p.y < 22 && shelves < 900 && R(0, 1) < .20f)
                {
                    float width = yard * R(.6f, 1.8f);
                    planting.Outcrop(p - Vector3.up * .52f, new Vector3(width, yard * R(.71f, 1.8f), width * 1.11f));
                    shelves++;
                    continue;
                }
                if (!map.Course && cut.w > .5f && cut.w < 3.75f && cut.x > 2 && cut.y > .75f &&
                    Mathf.PerlinNoise(.24f * p.x, .29f * p.z) > .46f && R(0, 1) < .15f)
                {
                    for (int k = 0; k < 6; k++)
                    {
                        var root = map.At(p.x + R(-.3f, .3f), p.z + R(-.3f, .3f));
                        planting.Tuft(root, R(.53f, 1.32f), Color.Lerp(olive, oat, R(.12f, .78f)));
                    }
                    if (R(0, 1) > .73f)
                        planting.Heath(brush, p, R(.56f, 1.25f));
                }
                if (coast && shelves < 900 && R(0, 1) < (map.Course ? .15f : .13f))
                {
                    float size = yard * R(.36f, map.Course || map.pins ? 1.54f : .86f);
                    p.y = Mathf.Max(map.water - .26f, p.y - .19f);
                    planting.Outcrop(p, new Vector3(size, size * R(.44f, 1.08f), size * 1.27f));
                    shelves++;
                    continue;
                }
                if (p.y < map.water + .12f || cut.x < .66f || cut.y < .09f)
                    continue;
                if (map.Course && (p - tee).sqrMagnitude > 200 * 200 && (p - green).sqrMagnitude > 170 * 170)
                    continue;
                bool collar = cut.y < 1.15f;
                bool wild = cut.z > .75f && (!map.Course || cut.w > 1);
                if (!wild && !collar)
                    continue;
                // Reserve woody plants for the outer cuts. Keep all placement
                // trials so suppressing a shrub never moves the next outcrop.
                float outside = cover[j].z;
                bool scrub = outside > 5.5f;
                float noise = Mathf.PerlinNoise(.17f * p.x + 61, .17f * p.z + 17);
                if (wild && !collar && noise > .61f && heath < 620 && cut.x > 2.4f &&
                    (map.Course || Mathf.Abs(p.x) > 24) && R(0, 1) < .18f)
                {
                    planting.Heath(brush, p, yard * R(.48f, 1.17f), scrub);
                    heath++;
                }
                if (noise < .33f || R(0, 1) > (collar ? .68f : .095f))
                    continue;
                if (collar && cut.y > .25f && cut.y < .84f && noise > .44f)
                {
                    for (int k = 0; k < 8; k++)
                    {
                        var root = map.At(p.x + R(-.18f, .18f), p.z + R(-.18f, .18f));
                        planting.Tuft(root, yard * R(.08f, .27f), Color.Lerp(olive, oat, R(.26f, .90f)));
                    }
                }
                if (clumps < 6400)
                {
                    // The signed cuts saturate near four units. The extended
                    // distance lets deep grass and dry fescue form separate belts.
                    float deep = Mathf.SmoothStep(0, 1, Mathf.InverseLerp(5.25f, 6.75f, outside));
                    float meadow = Mathf.SmoothStep(0, 1, Mathf.InverseLerp(11, 15, outside + (noise - .5f) * 6));
                    float dry = meadow * Mathf.Lerp(.52f, 1, Mathf.InverseLerp(.31f, .74f, noise));
                    for (int k = 0; k < 4; k++)
                    {
                        float x = p.x + R(-.28f, .28f), z = p.z + R(-.28f, .28f);
                        var surface = map.Cuts(x, z);
                        var root = new Vector3(x, map.Height(x, z, surface), z);
                        if (collar)
                        {
                            planting.Tuft(root, yard * R(.08f, .22f) * noise, Color.Lerp(olive, oat, R(.13f, .93f)));
                            continue;
                        }
                        // Check each scattered root so a clump cannot straddle
                        // the putting surround or grow back onto the fairway.
                        bool open = surface.x > 1.40f && surface.z > .10f && surface.y > .10f;
                        bool secondary = surface.x < 2.8f || surface.z < 1.65f;
                        int count = secondary ? 1 : outside < 6 ? 2 : noise < .47f ? 3 : 4;
                        float length = secondary ? .044f : Mathf.Lerp(.088f, .19f, deep) + .28f * dry;
                        float width = secondary ? .003f : Mathf.Lerp(.0035f, .0055f, deep);
                        float height = yard * length * R(.78f, 1.21f);
                        float variation = R(0, 1);
                        var tint = secondary ? shortGrass : Color.Lerp(roughGrass, deepGrass, deep);
                        tint = Color.Lerp(tint, Color.Lerp(olive, oat, variation), dry);
                        planting.Tuft(root, height, tint, open && k < count, yard * width);
                    }
                    clumps++;
                }
                if (!wild || collar || bushes >= 80 || noise < .56f || R(0, 1) > .11f)
                    continue;
                if (!map.Course && Mathf.Abs(p.x) < 16)
                    continue;
                if (bushes % 3 == 0)
                    Plant(p, bushes, R(.63f, 1.25f) * (scrub ? 1 : 0));
                for (int k = 0; k < 14; k++)
                {
                    var start = map.At(p.x + R(-.88f, .88f), p.z + R(-.95f, .95f));
                    var end = start + new Vector3(R(-.48f, .48f), R(.29f, 1.04f), R(-.48f, .48f));
                    var tint = Color.Lerp(olive, oat, R(0, .39f));
                    if (scrub)
                        brush.Bough(start - Vector3.up * .11f, end, .48f, tint);
                }
                bushes++;
            }
            void Attach(Batch batch, string label, Material material, bool shadow)
            {
                if (batch.Count == 0)
                    return;
                var mesh = batch.Build(label);
                meshes.Add(mesh);
                var obj = new GameObject(label);
                obj.transform.SetParent(parent, false);
                obj.AddComponent<MeshFilter>().sharedMesh = mesh;
                var renderer = obj.AddComponent<MeshRenderer>();
                renderer.sharedMaterial = material;
                renderer.shadowCastingMode = shadow ? UnityEngine.Rendering.ShadowCastingMode.TwoSided
                                                    : UnityEngine.Rendering.ShadowCastingMode.Off;
            }
            Attach(herbs, "Fescue and collars", grassMaterial, false);
            Attach(stone, "Wave-cut shelves", rockMaterial, true);
            Attach(brush, "Scrub", groveLeaves, true);
            if (!map.Course)
                Attach(planting.Headlands(), "Distant bluffs", bluffMaterial, false);
        }
    }
}
