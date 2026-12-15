#if UNITY_WEBGL && !UNITY_EDITOR
using UnityEngine;

namespace SwingScope
{
    // Web-only performance rig. The host sends a rigid club and the torso
    // landmarks for one instant. No pose depends on the preceding frame.
    static class ArcGolfer
    {
        static Player player;
        public static void Bind(Transform rig) => player = new Player(rig);
        public static void Apply(float[] pose, bool chip = false)
        {
            bool visible = pose != null && pose.Length == 24;
            if (player.root.gameObject.activeSelf != visible)
                player.root.gameObject.SetActive(visible);
            if (visible) player.Draw(pose, chip);
        }

        // Local distances are metres. The golfer's root alone converts to yard space.
        static Vector3 V(float x, float y, float z) => new Vector3(x, y, z);
        static Vector3 Read(float[] a, int i) => V(a[i + 1], a[i + 2], a[i]);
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
            public readonly Transform root;
            readonly Material lit = Resources.Load<Material>("CoveLit");
            readonly Transform seat, belt, collar, neck, head;
            readonly Transform shaft, grip, hosel, club, wood, iron;
            readonly Side trail, lead;
            readonly Shirt shirt;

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

            public Player(Transform rig)
            {
                root = rig;
                var polo = Fabric("#b30923");
                var trousers = Fabric("#1c1e28");
                var skin = Fabric("#81422e");
                var navy = Fabric("#141621");
                var steel = Fabric("#b6c3cd", .54f, .44f);
                seat = Oval(trousers, .18f, .135f, .133f);
                belt = root.Find("Belt");
                shirt = new Shirt(root.Find("Shirt"));
                neck = Tube(skin, .065f, .061f);
                collar = Tube(polo, .089f, .074f);
                head = root.Find("Head");
                trail = new Side(this, false);
                lead = new Side(this, true);
                shaft = Tube(steel, .0065f, .0048f);
                grip = Tube(navy, .012f, .014f);
                hosel = Tube(steel, .009f, .01f);
                club = Group(root, "Clubhead");
                wood = Oval(navy, .057f, .031f, .059f, club, V(0,.002f,-.058f));
                iron = Block(steel, club, V(.093f,.051f,.016f), V(0,0,-.008f));
                Block(Fabric("#d2d9dc", .39f, .32f), iron,
                      V(.925f,.88f,.1875f), V(0,0,.414f));
                for (int i = -3; i <= 3; i++)
                    Block(navy, iron, V(.84f,.015f,.019f), V(0,.098f*i,.5f));
            }

            // Keep each transverse section rigid. Blend its orientation along
            // the spine to distribute the twist without gaps between primitives.
            sealed class Shirt
            {
                readonly Mesh mesh;
                readonly Vector3[] rest, vertices;
                public Shirt(Transform tr)
                {
                    mesh = tr.GetChild(0).GetComponent<MeshFilter>().mesh;
                    mesh.MarkDynamic();
                    rest = mesh.vertices;
                    vertices = new Vector3[rest.Length];
                }

                public void Fit(Vector3 hem, Vector3 top, Quaternion hips, Quaternion chest)
                {
                    const int ring = 56; // Arc Lab shirt cross-section width
                    for (int i = 0; i < rest.Length; i += ring)
                    {
                        float t = (rest[i].y - .02f) / .465f;
                        var turn = Quaternion.Slerp(hips, chest, Ease(t, .04f, .95f));
                        Vector3 centre = Vector3.LerpUnclamped(hem, top, t);
                        for (int j = i; j < i + ring; j++)
                            vertices[j] = centre + turn * V(rest[j].x, 0, rest[j].z);
                    }
                    mesh.vertices = vertices;
                    mesh.RecalculateNormals();
                    mesh.RecalculateBounds();
                }
            }

            public void Draw(float[] p, bool chip)
            {
                Vector3 hands = Read(p, 0), axis = Read(p, 9), socket = Read(p, 6);
                float hips = p[18], turn = p[19], shift = p[20], rise = p[21], t = p[23];
                bool longClub = p[22] > .5f;
                float depth = longClub ? 1.104f : chip ? .90f : .98f;
                float watch = Ease(t, .042f, chip ? .35f : .405f);
                float release = Ease(t, .12f, .47f);
                var pelvis = V(-depth, .916f + rise * .38f, shift - (longClub ? .074f : 0));
                var axisBody = V(.255f - rise * 1.51f, .436f + rise * .52f,
                                 -.024f - .047f * Mathf.Sin(turn) * (1 - release));
                var top = pelvis + axisBody;
                var lower = Quaternion.LookRotation(Vector3.ProjectOnPlane(Front(hips), axisBody), axisBody);
                var upper = Quaternion.LookRotation(Vector3.ProjectOnPlane(Front(turn), axisBody), axisBody);
                var hem = pelvis + axisBody * .139f;
                seat.localPosition = pelvis;
                seat.localRotation = Face(hips);
                belt.localPosition = hem;
                belt.localRotation = lower;
                shirt.Fit(hem, top, lower, upper);
                head.localPosition = top + V(.108f - .078f * watch, .197f + release * .02f, .083f * watch);
                head.localRotation = Face(watch * (chip ? 1.12f : 1.39f) + turn * .09f,
                                          .655f - (chip ? .53f : .744f) * watch);
                Join(neck, top, head.localPosition);
                Join(collar, Vector3.Lerp(top, head.localPosition, .28f),
                     Vector3.Lerp(top, head.localPosition, .54f));
                float stance = longClub ? .283f : chip ? .155f : .235f;
                float heel = Ease(t, -.056f, chip ? .31f : .322f) * (chip ? .24f : 1);
                trail.Move(t, stance, depth, heel, pelvis, top, lower, upper, hands, axis, chip);
                lead.Move(t, stance, depth, 0, pelvis, top, lower, upper, hands, axis, chip);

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
                readonly Transform thigh, shin, foot, arm, forearm, hand;

                public Side(Player p, bool isLead)
                {
                    lead = isLead;
                    s = lead ? 1 : -1;
                    string prefix = lead ? "Lead" : "Trail";
                    thigh = p.root.Find(prefix + "Thigh");
                    shin = p.root.Find(prefix + "Shin");
                    foot = p.root.Find(prefix + "Shoe");
                    arm = p.root.Find(prefix + "Arm");
                    forearm = p.root.Find(prefix + "Forearm");
                    hand = p.root.Find(prefix + "Hand");
                }

                static void Span(Transform part, Vector3 a, Vector3 b, Vector3 front = default)
                {
                    Join(part, a, b, front);
                    part.localPosition = a;
                }

                public void Move(float t, float stance, float depth, float heel, Vector3 pelvis,
                                 Vector3 top, Quaternion lower, Quaternion upper, Vector3 hands, Vector3 axis, bool chip)
                {
                    // Rotate the trail shoe about the toe, keeping the sole on the turf.
                    var flat = Face(lead ? .295f : -.1f);
                    var shoe = Face(lead ? .295f : -.1f + heel * 1.16f, heel * 1.01f);
                    var toe = V(-depth + .018f, 0, stance * s - (stance > .27f ? .074f : 0))
                              + flat * V(0, 0, .195f);
                    foot.localPosition = toe - shoe * V(0, 0, .195f);
                    foot.localRotation = shoe;
                    var ankle = foot.localPosition + shoe * V(0, .077f, -.004f);
                    var hip = pelvis + lower * V(-s * .091f, 0, 0);
                    // Drive the trail knee toward the lead knee as weight transfers.
                    float extend = Ease(t, -.01f, .34f) * (chip ? .45f : 1);
                    float drive = lead ? 0 : Ease(t, -.13f, .225f) * (chip ? .34f : 1);
                    var knee = Vector3.Lerp(hip, ankle, .51f) + V(.118f - .099f * extend + .032f * drive, 0,
                        (lead ? .008f : .02f) + pelvis.z * .23f + .14f * drive);
                    Span(thigh, hip, knee, Vector3.right);
                    Span(shin, knee, ankle, Vector3.right);
                    var pivot = top + upper * V(-s * .18f, 0, .026f);
                    var wrist = hands + axis * (s * .041f);
                    var span = wrist - pivot;
                    float fold = lead ? Ease(t, .028f, .23f) :
                        (.20f + .80f * Ease(t, -.73f, -.34f)) * (1 - Ease(t, -.195f, .024f))
                        + Ease(t, .17f, .38f);
                    var pole = V(-.44f, -.8f, s * .6f);
                    if (!lead) pole = Vector3.Lerp(pole, V(.22f, -.9f, -.48f), Ease(t, -.22f, -.043f));
                    pole = Vector3.Lerp(pole, V(lead ? -.42f : .64f, -.94f, .82f), Ease(t, .096f, .34f));
                    float radius = Mathf.Sqrt(Mathf.Max(0, .342f * .342f - span.sqrMagnitude / 4));
                    var joint = (pivot + wrist) * .5f + Vector3.ProjectOnPlane(pole, span).normalized *
                                Mathf.Min(radius, .045f + fold * .217f);
                    Span(arm, pivot, joint);
                    Span(forearm, joint, wrist);
                    hand.localPosition = wrist;
                    hand.localRotation = Quaternion.FromToRotation(Vector3.right, axis);
                }
            }
        }
    }
}
#endif
