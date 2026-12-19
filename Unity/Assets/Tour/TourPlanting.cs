using SwingScope.Coastal;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.Rendering;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        void DressShore(Vector3[] grid, int columns, Vector3[] cover, Vector4[] cuts)
        {
            // The main light resolves individual branches near the camera. Project a
            // coarser copy of each crown onto the grid for the distant tree shadows.
            var ray = RenderSettings.sun.transform.forward;
            void Occlude(Vector3 point, float radius, bool cast)
            {
                var centre = point;
                if (cast)
                    for (int k = 0; k < 2; k++)
                        centre = point + ray * ((Ground(centre.x, centre.z) - point.y) / ray.y);
                int col = Mathf.RoundToInt((centre.x + 120) * 2);
                int row = Mathf.RoundToInt((centre.z + 32) * 2);
                int span = Mathf.CeilToInt(radius * 2);
                for (int r = Mathf.Max(0, row - span); r <= Mathf.Min(grid.Length / columns - 1, row + span);
                     r++)
                    for (int c = Mathf.Max(0, col - span); c <= Mathf.Min(columns - 1, col + span); c++)
                    {
                        int index = r * columns + c;
                        Vector3 delta = grid[index] - centre;
                        float weight =
                            1 - Mathf.Clamp01((delta.x * delta.x + delta.z * delta.z) / (radius * radius));
                        if (cast)
                            cover[index].x = Mathf.Max(cover[index].x, weight);
                        else
                            cover[index].y = Mathf.Max(cover[index].y, weight);
                    }
            }
            var random = new System.Random(171);
            float R(float a, float b) => Mathf.Lerp(a, b, (float)random.NextDouble());
            var wood = new Batch();
            var leaves = new Batch();
            var stone = new Batch();
            var herbs = new Batch();
            var up = Vector3.up;
            Vector3 Radial(float angle) => new Vector3(Mathf.Cos(angle), 0, Mathf.Sin(angle));
            Vector3 OnGround(float x, float z) => new Vector3(x, Ground(x, z), z);
            // Use the library near the player and project a broad canopy shadow
            // for the part of a flyover beyond the realtime shadow distance.
            void MatureCypress(float x, float z, float size, float yaw)
            {
                var foot = OnGround(x, z) - up * .15f;
                var tree = Instantiate(library.cypress, foot, Quaternion.Euler(0, yaw, 0));
                tree.transform.localScale *= size;
                var crown = tree.transform.Find("Crown").GetComponent<MeshRenderer>().bounds;
                Occlude(foot, 4.6f * size, false);
                Occlude(crown.center, 5.8f * size, true);
            }
            MatureCypress(-15.4f, 14, 1.19f, 103);
            MatureCypress(-18, 25, 1.12f, -47);
            MatureCypress(-30, 42, .88f, 77);
            MatureCypress(-23, 169, 1.06f, 8);
            MatureCypress(-49, 175, 1.03f, 114);
            MatureCypress(31, 189, 1.07f, 46);
            MatureCypress(41, 193, .81f, -116);

            // Preserve the original seeded layout of the distant grove, stone
            // shelves and rough. The seven replaced trees consumed 4,462 draws each.
            for (int i = 0; i < 7 * 4462; i++)
                random.NextDouble();
            // Keep the distant grove in just two shared meshes.
            void Cypress(float x, float z, float scale)
            {
                var foot = OnGround(x, z) - up * .38f;
                Occlude(foot, 5.4f * scale, false);
                var bend = Radial(R(0, 6.28f)) * .58f - Vector3.right * .45f;
                var fork = foot + (up * R(2.0f, 3.25f) + bend) * scale;
                wood.Limb(foot, fork, .56f * scale, .31f * scale);
                const int leaders = 9;
                float phase = R(0, 6.28f);
                for (int i = 0; i < leaders; i++)
                {
                    var d = Radial(phase + i * 2.4f);
                    float reach = R(2.6f, 5.4f);
                    var elbow = fork + (d * reach * .48f + up * R(.55f, 2.55f) + bend * .48f) * scale;
                    var fan = fork + (d * reach + up * (6.15f - reach * .65f + R(-.62f, .62f)) + bend) * scale;
                    Occlude(fan + up * scale, 3.4f * scale, true);
                    wood.Limb(fork, elbow, .22f * scale, .13f * scale);
                    wood.Limb(elbow, fan, .145f * scale, .047f * scale);
                    const int tips = 6;
                    var shade = Color.Lerp(Hex("37632C"), Hex("859348"), R(0, .88f));
                    for (int j = 0; j < tips; j++)
                    {
                        var spread = Radial(j * 2.4f + phase);
                        var tip = fan + (spread * R(.6f, 2.45f) + up * R(.15f, 1.17f)) * scale;
                        wood.Limb(fan, tip, .06f * scale, .018f * scale);
                        for (int k = 0; k < 3; k++)
                        {
                            var radial = Radial(R(0, 6.28f));
                            var end =
                                tip + (up * R(.35f, 1.52f) + radial * R(.54f, 1.9f) + spread * .45f) * scale;
                            float lit = Mathf.Clamp01(.46f + .27f * (end.y - tip.y) / scale - .24f * radial.x);
                            var tint = Color.Lerp(Hex("10392E"), shade, lit) * R(.73f, 1.24f);
                            leaves.Bough(Vector3.Lerp(fan, tip, .78f), end, scale * 1.22f, tint);
                        }
                    }
                }
            }
            for (int i = 0; i < 34; i++)
                Cypress(R(-97, -54), R(34, 307), R(.78f, 1.68f));
            for (int i = 0; i < 10; i++)
                Cypress(R(-64, 0), R(289, 323), R(.65f, 1.43f));

            var planting = new LinksPlanting(stone, herbs, random, SeaLevel, Occlude);
            for (int i = 0; i < 610; i++)
            {
                float z = R(1, 319), x = Shore(z) + R(.2f, 18), size = R(.42f, 3.2f);
                planting.Outcrop(new Vector3(x, Mathf.Max(SeaLevel - .48f, Ground(x, z)), z),
                                 new Vector3(size, size * R(.55f, 1.65f), size * 1.14f));
            }
            for (int i = 0; i < 48; i++)
            {
                float z = R(16, 310), x = Shore(z) - R(.5f, 2.7f);
                planting.Outcrop(OnGround(x, z), new Vector3(2.1f, R(.44f, 1.44f), R(1.6f, 3.7f)));
            }

            var oat = Hex("EAC177");
            var olive = Hex("657626");
            for (int i = 0; i < 11500; i++)
            {
                float z = R(-3, 18), x = (i % 2 == 0 ? 1 : -1) * (R(2.32f, 6.3f) + .4f * Mathf.Max(z, 0));
                if (x > Shore(z) - 1)
                    continue;
                float patch = Mathf.PerlinNoise(x * .92f, z * .86f);
                // Feather the long grass beyond the actual mowing line.
                // Suppressed tufts consume the same draws as the original grove.
                float growth = Blend(.25f, 1.5f, FairwayEdge(x, z)) * Blend(.32f, .58f, patch);
                float height = R(.08f, .64f) * patch * growth;
                planting.Tuft(OnGround(x, z), height, Color.Lerp(olive, oat, patch * R(.55f, 1.45f)),
                              height > .017f && CoastEdge(x, z) < -2);
            }
            // Fine tufts at the transition between the teeing ground and rough.
            for (int j = 0; j < 8400; j++)
            {
                float x = R(-3.48f, 3.48f), z = R(-2, 2.49f);
                float edge = Blend(.05f, .9f, FairwayEdge(x, z));
                float height = R(.012f, .026f) + edge * R(.04f, .127f);
                planting.Tuft(OnGround(x, z), height, Color.Lerp(Hex("5E893A"), Hex("88A656"), R(0, 1)),
                              x * x + z * z > .012f && CoastEdge(x, z) < -2);
            }
            var trap = traps[2];
            for (int i = 0; i < 3900; i++)
            {
                float x = trap.x + R(-9, 9), z = trap.y + R(-6, 6);
                float d = TrapDistance(x, z, trap);
                if (d > 1.045f && d < 1.34f && greens[2].Contour(x, z) > 1)
                    planting.Tuft(OnGround(x, z), R(.065f, .2f), Color.Lerp(olive, oat, R(0, .68f)));
            }

            // Scrub on the cliff edge in irregular groups, with gaps for views of the sea.
            for (int j = 0; j < 92; j++)
            {
                float z = R(15, 292), x = Shore(z) - R(1.3f, 4.2f);
                var centre = OnGround(x, z);
                if (centre.y < SeaLevel + 2)
                    continue;
                Occlude(centre, 2.45f, false);
                for (int i = 0; i < 18; i++)
                {
                    var start = OnGround(x + R(-1, 1), z + R(-1.7f, 1.7f));
                    var end = start + Radial(R(0, 6.28f)) * .58f + up * R(.46f, 1.23f);
                    leaves.Bough(start - up * .16f, end, .55f,
                                 Color.Lerp(Hex("46562F"), Hex("A6A253"), R(0, 1)));
                }
            }

            foreach (var anchor in new[] { new Vector2(-5.65f, 6), new Vector2(5.85f, 8.4f),
                                           new Vector2(-15, 21), new Vector2(-26, 165), new Vector2(36, 185) })
                for (int i = 0; i < 17; i++)
                {
                    var root = OnGround(anchor.x + R(-1.8f, 1.8f), anchor.y + R(-1.6f, 3.4f));
                    if (root.y > SeaLevel + 3 && root.x < Shore(root.z) - 1)
                        planting.Heath(leaves, root, R(.54f, 1.18f));
                }

            // Follow the contour of every bunker with irregular islands of fine fescue.
            foreach (var bunker in traps)
                for (int i = 0; i < 1600; i++)
                {
                    float a = R(0, 6.28f), d = R(.94f, 1.41f);
                    float x = bunker.x + Mathf.Cos(a) * bunker.z * d;
                    float z = bunker.y + Mathf.Sin(a) * bunker.w * d;
                    float edge = TrapDistance(x, z, bunker);
                    if (edge < 1.04f || edge > 1.29f || Mathf.PerlinNoise(x * .46f, z * .46f) < .36f)
                        continue;
                    if (System.Array.Exists(greens, g => g.Contour(x, z) < 1.14f))
                        continue;
                    planting.Tuft(OnGround(x, z), R(.08f, .235f), Color.Lerp(olive, oat, R(.19f, .89f)));
                }

            void Install(Batch batch, string label, int kind, Texture texture, bool casts)
            {
                var mat = Keep(new Material(style.grove));
                mat.mainTexture = texture;
                mat.SetInt("_Kind", kind);
                mat.SetTexture("_RockNormal", style.cliffNormal);
                var renderer = Geometry(label, Keep(batch.Build(label)), mat);
                renderer.shadowCastingMode = casts ? ShadowCastingMode.TwoSided : ShadowCastingMode.Off;
            }
            var hills = planting.Headlands();
            // Extend the rough through the middle distance. Sample one root
            // per jittered 1.5-yard cell, after all seeded scenery is complete.
            for (int row = 0; row + 2 < grid.Length / columns; row += 3)
                for (int col = 0; col + 2 < columns; col += 3)
                {
                    int i = (row + random.Next(3)) * columns + col + random.Next(3);
                    var p = grid[i];
                    var cut = cuts[i];
                    if (p.z < 8 || cut.z < .20f || cut.x < 1.45f || cut.y < .4f || cut.w < .6f)
                        continue;
                    float outside = cover[i].z;
                    float noise = Mathf.PerlinNoise(p.x * .17f + 61, p.z * .17f + 17);
                    // Cross-fade with the tee clumps and scatter the outer
                    // edge so no strip ends at a fixed distance from play.
                    float density = Blend(8, 21, p.z) * (1 - Blend(17, 35, cut.z));
                    if (noise < .31f || density <= R(0, 1))
                        continue;
                    bool trimmed = cut.x < 2.8f || cut.z < 1.65f;
                    planting.RoughTuft(p, 1, outside, noise, trimmed);
                }

            Install(hills, "Distant bluffs", 4, style.cliff, false);
            Install(wood, "Cypress trunks", 0, style.bark, true);
            Install(leaves, "Cypress sprays", 1, library.needles, true);
            Install(stone, "Sea stacks", 2, style.cliff, true);
            Install(herbs, "Fescue", 3, null, false);
        }
    }
}
