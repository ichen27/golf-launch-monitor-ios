#if UNITY_WEBGL && !UNITY_EDITOR
using UnityEngine;

namespace SwingScope
{
    // Illustrative right-handed golfer. The host supplies the club pose, including the
    // impact frame. Body landmarks follow Arc Lab's procedural swing, never a recording.
    static class ArcGolfer
    {
        static Player player;

        public static void Apply(float[] pose)
        {
            if (pose == null || pose.Length != 24)
            {
                if (player != null && player.root) player.root.gameObject.SetActive(false);
                return;
            }
            if (player == null || !player.root) player = new Player();
            player.root.gameObject.SetActive(true);
            player.Draw(pose);
        }

        // Local distances are metres. The golfer's root alone converts to yard space.
        static Vector3 V(float x, float y, float z) => new Vector3(x, y, z);
        static Vector3 Read(float[] a, int i) => V(a[i + 1], a[i + 2], a[i]);
        static Vector3 Across(float yaw) => V(-Mathf.Sin(yaw), 0, Mathf.Cos(yaw));
        static Vector3 Front(float yaw) => V(Mathf.Cos(yaw), 0, Mathf.Sin(yaw));
        static float Ease(float t, float a, float b) =>
            Mathf.SmoothStep(0, 1, Mathf.InverseLerp(a, b, t));
        static Quaternion Face(float yaw, float pitch = 0) =>
            Quaternion.LookRotation(Front(yaw)) * Quaternion.Euler(pitch * Mathf.Rad2Deg, 0, 0);
        static Transform Group(Transform parent, string name)
        {
            var tr = new GameObject(name).transform;
            tr.SetParent(parent, false);
            return tr;
        }

        // A unit-length sleeve, trouser leg or shaft with independently shaped ends.
        // Separate end rings keep the cut edges sharp on the wrists and trouser cuffs.
        static Mesh Taper(float lower, float upper, float depth)
        {
            const int n = 16;
            var vertices = new Vector3[4 * n + 2];
            var indices = new int[n * 12];
            const int rim = 2 * n, bottom = 4 * n, top = bottom + 1;
            vertices[bottom] = Vector3.down * .5f;
            vertices[top] = Vector3.up * .5f;
            for (int i = 0; i < n; i++)
            {
                float angle = i * 2 * Mathf.PI / n;
                Vector3 radial = V(Mathf.Cos(angle), 0, Mathf.Sin(angle) * depth);
                int j = 2 * i, k = (j + 2) % (2 * n);
                vertices[j] = radial * lower - Vector3.up * .5f;
                vertices[j + 1] = radial * upper + Vector3.up * .5f;
                vertices[rim + j] = vertices[j];
                vertices[rim + j + 1] = vertices[j + 1];
                int h = 12 * i;
                indices[h] = j; indices[h + 1] = j + 1; indices[h + 2] = k;
                indices[h + 3] = k; indices[h + 4] = j + 1; indices[h + 5] = k + 1;
                indices[h + 6] = bottom; indices[h + 7] = rim + j; indices[h + 8] = rim + k;
                indices[h + 9] = top; indices[h + 10] = rim + k + 1; indices[h + 11] = rim + j + 1;
            }
            var mesh = new Mesh { name = "Taper", vertices = vertices, triangles = indices };
            mesh.RecalculateNormals();
            return mesh;
        }

        static void Join(Transform tr, Vector3 a, Vector3 b, Vector3 front = default)
        {
            Vector3 axis = b - a;
            tr.localPosition = (a + b) * .5f;
            tr.localScale = V(1, axis.magnitude, 1);
            tr.localRotation = front == Vector3.zero
                ? Quaternion.FromToRotation(Vector3.up, axis)
                : Quaternion.LookRotation(Vector3.ProjectOnPlane(front, axis), axis);
        }

        sealed class Player
        {
            public readonly Transform root = Group(null, "Illustrative swing");
            readonly Material lit = Resources.Load<Material>("CoveLit");
            readonly Material polo, piping, trousers, leather, skin, cap, navy, steel;
            readonly Transform seat, belt, buckle, waist, chest, shoulders, collar, neck, head;
            readonly Transform shaft, grip, hosel, club, wood, iron;
            readonly Side trail, lead;

            Material Fabric(string hex, float gloss = .15f, float metal = 0)
            {
                ColorUtility.TryParseHtmlString(hex, out var color);
                var material = new Material(lit) { color = color };
                material.SetFloat("_Smoothness", gloss);
                material.SetFloat("_Metallic", metal);
                return material;
            }

            Transform Part(Material material, PrimitiveType type, Transform parent,
                           Vector3 scale, Vector3 offset)
            {
                var go = GameObject.CreatePrimitive(type);
                // Name the collider types created internally by CreatePrimitive
                // so Unity preserves them when stripping the unused physics engine.
                if (type == PrimitiveType.Sphere) Object.Destroy(go.GetComponent<SphereCollider>());
                else Object.Destroy(go.GetComponent<BoxCollider>());
                go.GetComponent<Renderer>().sharedMaterial = material;
                go.transform.SetParent(parent, false);
                go.transform.localScale = scale;
                go.transform.localPosition = offset;
                return go.transform;
            }

            Transform Oval(Material m, float x, float y, float z, Transform parent = null,
                           Vector3 at = default) =>
                Part(m, PrimitiveType.Sphere, parent ? parent : root, V(x, y, z) * 2, at);

            Transform Block(Material m, Transform parent, Vector3 size, Vector3 at) =>
                Part(m, PrimitiveType.Cube, parent, size, at);

            Transform Tube(Material m, float from, float to, float depth = 1)
            {
                Transform tr = Group(root, "Segment");
                tr.gameObject.AddComponent<MeshFilter>().sharedMesh = Taper(from, to, depth);
                tr.gameObject.AddComponent<MeshRenderer>().sharedMaterial = m;
                return tr;
            }

            public Player()
            {
                root.localScale = Vector3.one / PebbleCourse.Yard;
                polo = Fabric("#155169");
                piping = Fabric("#51c6b3");
                trousers = Fabric("#c8bc9d");
                leather = Fabric("#503c31");
                skin = Fabric("#b97752");
                cap = Fabric("#f3f3eb");
                navy = Fabric("#142838");
                steel = Fabric("#b6c3cd", .54f, .44f);

                seat = Oval(trousers, .181f, .132f, .134f);
                belt = Tube(leather, .186f, .184f, .81f);
                buckle = Oval(steel, .036f, .021f, .011f);
                waist = Tube(polo, .181f, .171f, .79f);
                chest = Tube(polo, .171f, .213f, .73f);
                shoulders = Oval(polo, .231f, .109f, .147f);
                neck = Tube(skin, .062f, .057f);
                collar = Tube(polo, .095f, .082f);

                head = Group(root, "Head");
                Oval(skin, .093f, .117f, .098f, head);
                Oval(skin, .076f, .069f, .074f, head, V(0,-.052f,.024f));
                Oval(leather, .098f, .089f, .081f, head, V(0,.021f,-.037f));
                Oval(skin, .015f, .022f, .018f, head, V(0,-.02f,.095f));
                Oval(leather, .022f, .002f, .004f, head, V(0,-.064f,.093f));
                for (int s = -1; s <= 1; s += 2)
                {
                    Oval(skin, .015f, .027f, .017f, head, V(.091f*s,-.009f,-.005f));
                    Oval(leather, .012f, .004f, .004f, head, V(.034f*s,.012f,.091f));
                }
                Oval(cap, .106f, .084f, .116f, head, V(0,.073f,-.005f));
                Oval(navy, .104f, .012f, .103f, head, V(0,.047f,.098f));
                Oval(cap, .103f, .012f, .104f, head, V(0,.051f,.098f));
                Oval(piping, .015f, .015f, .004f, head, V(0,.091f,.109f));
                Oval(navy, .044f, .01f, .006f, head, V(0,.056f,-.119f));
                Oval(cap, .012f, .005f, .012f, head, V(0,.157f,0));

                trail = new Side(this, false);
                lead = new Side(this, true);
                shaft = Tube(steel, .0065f, .0048f);
                grip = Tube(navy, .012f, .014f);
                hosel = Tube(steel, .009f, .01f);
                club = Group(root, "Clubhead");
                wood = Oval(navy, .057f, .031f, .059f, club, V(0,.002f,-.058f));
                iron = Block(steel, club, V(.093f,.051f,.016f), V(0,0,-.008f));
                Block(Fabric("#d2d9dc", .39f, .32f), club,
                      V(.086f,.045f,.003f), V(0,0,-.0015f));
                for (int i = -3; i <= 3; i++)
                    Block(navy, club, V(.078f,.00075f,.0003f), V(0,.005f*i,0));
            }

            public void Draw(float[] p)
            {
                // arc-lab/src/replay/unity-pose.js supplies positions and unit vectors.
                Vector3 hands = Read(p, 0), axis = Read(p, 9), socket = Read(p, 6);
                float hips = p[18], turn = p[19], shift = p[20], rise = p[21], t = p[23];
                Vector3 pelvis = V(-.97f, .908f + rise * .36f, shift);
                Vector3 top = pelvis + V(.253f - rise * 1.53f, .443f + rise * .43f, -.024f);
                Vector3 mid = Vector3.Lerp(pelvis, top, .44f);
                Vector3 hem = Vector3.Lerp(pelvis, top, .128f);
                seat.localPosition = pelvis;
                seat.localRotation = Face(hips);
                Join(belt, Vector3.Lerp(pelvis, top, .076f), Vector3.Lerp(pelvis, top, .145f), Front(hips));
                buckle.localPosition = hem + Front(hips) * .149f;
                buckle.localRotation = Face(hips);
                Join(waist, hem, mid, Front((hips + turn) * .5f));
                Join(chest, mid, top, Front(turn));
                shoulders.localPosition = top;
                shoulders.localRotation = Face(turn) * Quaternion.Euler(0, 0, -Mathf.Sin(turn) * 20);
                float watch = Ease(t, .035f, .42f);
                head.localPosition = top + V(.102f - .07f * watch, .192f, .08f * watch);
                head.localRotation = Face(watch * 1.36f + turn * .11f, .64f - .78f * watch);
                Join(neck, top, head.localPosition);
                Join(collar, Vector3.Lerp(top, head.localPosition, .25f),
                     Vector3.Lerp(top, head.localPosition, .43f));
                trail.Move(t, hips, turn, rise, pelvis, top, hands, axis);
                lead.Move(t, hips, turn, rise, pelvis, top, hands, axis);

                Vector3 butt = hands + axis * .106f;
                Join(shaft, butt, socket);
                Join(grip, hands - axis * .125f, butt);
                Join(hosel, socket + axis * .048f, socket);
                club.localPosition = Read(p, 3);
                club.localRotation = Quaternion.LookRotation(Read(p, 12), Read(p, 15));
                wood.gameObject.SetActive(p[22] > .5f);
                iron.gameObject.SetActive(p[22] <= .5f);
            }

            sealed class Side
            {
                readonly bool lead;
                readonly int s;
                readonly Transform thigh, knee, shin, foot, sleeve, seam, shoulder, arm;
                readonly Transform elbow, forearm, cuff, hand;

                public Side(Player p, bool isLead)
                {
                    lead = isLead;
                    s = lead ? 1 : -1;
                    thigh = p.Tube(p.trousers, .101f, .071f);
                    knee = p.Oval(p.trousers, .071f, .078f, .073f);
                    shin = p.Tube(p.trousers, .071f, .058f);
                    foot = Group(p.root, "Shoe");
                    p.Oval(p.navy, .064f, .026f, .15f, foot, V(0,-.041f,.04f));
                    p.Oval(p.cap, .063f, .055f, .145f, foot, V(0,-.013f,.04f));
                    p.Oval(p.cap, .059f, .058f, .089f, foot, V(0,.004f,-.01f));
                    p.Oval(p.piping, .065f, .017f, .025f, foot, V(0,-.009f,-.012f));
                    shoulder = p.Oval(p.polo, .085f, .09f, .087f);
                    sleeve = p.Tube(p.polo, .085f, .064f);
                    seam = p.Tube(p.piping, .066f, .065f);
                    arm = p.Tube(p.skin, .054f, .041f);
                    elbow = p.Oval(p.skin, .041f, .045f, .042f);
                    forearm = p.Tube(p.skin, .047f, .029f);
                    cuff = p.Tube(lead ? p.cap : p.skin, .035f, .033f);
                    hand = p.Oval(lead ? p.cap : p.skin, .044f, .062f, .039f);
                }

                public void Move(float t, float hips, float turn, float rise, Vector3 pelvis,
                                 Vector3 top, Vector3 hands, Vector3 axis)
                {
                    float heel = lead ? 0 : Ease(t, -.05f, .38f);
                    Vector3 ankle = V(-.95f + heel * .056f, .067f + heel * .085f,
                                      .255f * s + heel * .094f);
                    Vector3 hip = pelvis + Across(hips) * (s * .094f);
                    knee.localPosition = Vector3.Lerp(hip, ankle, .51f) +
                        V(.121f - .56f * rise, 0, (lead ? .008f : .03f) + pelvis.z * (lead ? .24f : .55f));
                    Join(thigh, hip, knee.localPosition);
                    Join(shin, knee.localPosition, ankle);
                    foot.localPosition = ankle;
                    foot.localRotation = Face(lead ? .29f : -.1f + heel * .98f, .78f * heel);

                    Vector3 pivot = top + Across(turn) * (s * .18f) + Vector3.up * (Mathf.Sin(turn) * s * .061f);
                    Vector3 wrist = hands + axis * (s * .043f);
                    float bend = lead ? Ease(t, .02f, .24f) : 1 - Ease(t, -.18f, .02f) + Ease(t, .21f, .45f);
                    Vector3 pole = Across(turn * .55f) * (s * (.6f + .2f * bend)) -
                                   .65f * Front(turn * .55f) - .82f * Vector3.up;
                    pole = Vector3.Lerp(pole, V(lead ? -.28f : .75f, -.56f, .95f), Ease(t, .13f, .4f));
                    Vector3 span = wrist - pivot;
                    float radius = Mathf.Sqrt(Mathf.Max(0, .335f * .335f - span.sqrMagnitude / 4));
                    Vector3 joint = (pivot + wrist) * .5f + Vector3.ProjectOnPlane(pole, span).normalized *
                                    Mathf.Min(radius, .038f + bend * .21f);
                    Vector3 edge = Vector3.Lerp(pivot, joint, .63f);
                    shoulder.localPosition = pivot;
                    Join(sleeve, pivot, edge);
                    Join(seam, Vector3.Lerp(pivot, joint, .59f), edge);
                    Join(arm, edge, joint);
                    elbow.localPosition = joint;
                    Join(forearm, joint, wrist);
                    Join(cuff, Vector3.Lerp(joint, wrist, .79f), Vector3.Lerp(joint, wrist, .92f));
                    hand.localPosition = wrist;
                    hand.localRotation = Quaternion.FromToRotation(Vector3.up, axis);
                }
            }
        }
    }
}
#endif
