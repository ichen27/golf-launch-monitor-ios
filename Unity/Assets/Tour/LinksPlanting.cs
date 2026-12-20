using SwingScope.Coastal;
using UnityEngine;

namespace SwingScope
{
    internal sealed class LinksPlanting
    {
        readonly Batch stone, herbs;
        readonly System.Random random;
        readonly float SeaLevel;
        readonly System.Action<Vector3, float, bool> Occlude;
        readonly Vector3 up = Vector3.up;
        public LinksPlanting(Batch stone, Batch herbs, System.Random random, float water,
                             System.Action<Vector3, float, bool> occlude = null)
        {
            this.stone = stone;
            this.herbs = herbs;
            this.random = random;
            SeaLevel = water;
            Occlude = occlude;
        }
        float R(float a, float b) => Mathf.Lerp(a, b, (float)random.NextDouble());
        static Vector3 Radial(float angle) => new Vector3(Mathf.Cos(angle), 0, Mathf.Sin(angle));
        static float Blend(float a, float b, float x) => Mathf.SmoothStep(0, 1, Mathf.InverseLerp(a, b, x));
        static Color Hex(string value) => ColorUtility.TryParseHtmlString("#" + value, out var c) ? c
                                                                                                  : Color.white;
        // Tilted, fractured rings form asymmetric shelves rather than spheres.
        internal void Outcrop(Vector3 centre, Vector3 radii)
        {
            const int sides = 9;
            int first = stone.Count;
            float pitch = R(-.4f, .4f), phase = R(0, 6.28f);
            var tint = Color.white * R(.58f, 1);
            if (Occlude != null && centre.y > SeaLevel + 1)
            {
                Occlude(centre, 1.45f * radii.x, false);
                Occlude(centre + up * radii.y, 1.32f * radii.x, true);
            }
            for (int r = 0; r < 4; r++)
                for (int j = 0; j < sides; j++)
                {
                    float angle = phase + j * 6.283f / sides;
                    var rim = Radial(angle) * R(.74f, 1.23f) * (r == 3 ? .28f : 1);
                    rim.y = (r == 0   ? -1
                             : r == 1 ? .08f
                             : r == 2 ? .71f
                                      : .88f) +
                            R(-.14f, .14f) + pitch * rim.x;
                    int at = stone.Count;
                    stone.Add(centre + Vector3.Scale(radii, rim), tint, 0, 0);
                    if (r > 0)
                    {
                        int next = j == sides - 1 ? at - sides + 1 : at + 1;
                        stone.Quad(at - sides, at, next, next - sides);
                    }
                    if (r == 3 && j > 1)
                        stone.Tri(first + 3 * sides, at, at - 1);
                }
        }
        static readonly Color Short = Hex("629338"), Rough = Hex("557D38"), Deep = Hex("405E2E"),
                              Olive = Hex("657626"), Oat = Hex("EAC177");

        // Shared middle distance between individual blades and the field
        // shader. Sites may be rejected without shifting the seeded scenery.
        internal void RoughTuft(Vector3 root, float yard, float outside, float noise, bool secondary,
                                bool emit = true)
        {
            float deep = Blend(5.25f, 6.75f, outside);
            float meadow = Blend(11, 15, outside + (noise - .5f) * 6);
            float dry = meadow * Mathf.Lerp(.52f, 1, Mathf.InverseLerp(.31f, .74f, noise));
            float length = secondary ? .044f : Mathf.Lerp(.088f, .19f, deep) + .28f * dry;
            float width = secondary ? .003f : Mathf.Lerp(.0035f, .0055f, deep);
            float height = yard * length * R(.78f, 1.21f);
            var tint = secondary ? Short : Color.Lerp(Rough, Deep, deep);
            tint = Color.Lerp(tint, Color.Lerp(Olive, Oat, R(0, 1)), dry);
            Tuft(root, height, tint, emit, yard * width);
        }

        // Clumps of tapered blades. Short collars leave a clean edge around the tee.
        internal void Tuft(Vector3 p, float h, Color tint, bool emit = true, float width = .013f)
        {
            for (int j = 0; j < 6; j++)
            {
                // Suppressed blades still advance the shared planting sequence.
                float angle = R(0, 6.28f), spread = R(.01f, .086f), reach = R(.54f, 1.17f);
                float bend = R(0, 6.28f), brightness = R(.72f, 1.23f);
                if (!emit)
                    continue;
                var side = Radial(angle);
                var a = p + side * spread - up * .017f;
                var b = a + (up * reach + Radial(bend) * .44f) * h;
                int k = herbs.Count;
                herbs.Add(a - side * width, tint * .39f, 0, 0);
                herbs.Add(a + side * width, tint * .49f, 1, 0);
                herbs.Add(b, tint * brightness, .5f, 1);
                herbs.Tri(k, k + 1, k + 2);
            }
        }

        // Layer broad shadowed sprays below staggered sunlit tips in each coastal shrub.
        internal void Heath(Batch leaves, Vector3 root, float scale, bool emit = true)
        {
            float rust = Mathf.PerlinNoise(root.x * .26f + 123, root.z * .26f + 31);
            Color baseTint = Color.Lerp(Hex("294725"), Hex("778238"), R(.13f, .83f));
            Color tip = Color.Lerp(Hex("9CA243"), Hex("C7632B"), Blend(.48f, .76f, rust));
            for (int i = 0; i < 12; i++)
            {
                var side = Radial(i * 2.4f) * R(.22f, 1.05f);
                float light = R(.62f, 1.09f);
                if (!emit)
                    continue;
                var centre = root + side * (.31f * scale);
                var top = centre + (side * .54f + up * (1.04f - .48f * side.magnitude)) * scale;
                leaves.Bough(centre - up * .09f, top, scale * .36f, baseTint * light);
                if (i % 3 == 0)
                    leaves.Bough(Vector3.Lerp(centre, top, .65f), top + up * (.155f * scale), .22f * scale,
                                 tip);
            }
        }

        internal Batch Headlands()
        {
            // Place two rocky headlands across the bay. Keep an opening to the ocean.
            var hills = new Batch();
            for (int k = 0; k < 2; k++)
            {
                const int steps = 416;
                for (int j = 0; j <= 36; j++)
                    for (int i = 0; i <= steps; i++)
                    {
                        float u = i / (float)steps, v = j / 36f;
                        float height = Mathf.PerlinNoise(u * 8 + k * 21, v * 2) * .73f +
                                       Mathf.PerlinNoise(u * 34, v * 7) * .25f +
                                       Mathf.PerlinNoise(u * 115, v * 29) * .105f + R(-.023f, .023f);
                        float t = Blend(0, .075f, u) * Blend(1, .73f, u);
                        float x = Mathf.Lerp(-1050, k == 0 ? 187 : -43, u);
                        float z = 530 + 380 * v - 190 * k + 91 * Mathf.Sin(u * 13) + R(-3, 3);
                        float y = SeaLevel - 3 + (k == 0 ? 88 : 60) * height * t * Blend(0, .57f, v);
                        int a = hills.Count;
                        hills.Add(new Vector3(x, y, z),
                                  Color.Lerp(Hex("314947"), Hex("687766"), height) * R(.83f, 1.08f), u, v);
                        if (i > 0 && j > 0)
                            hills.Quad(a - steps - 2, a - 1, a, a - steps - 1);
                    }
            }
            return hills;
        }
    }
}
