using System.IO;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEditor;
using Object = UnityEngine.Object;

namespace SwingScope.Coastal
{
    internal static partial class KitBuilder
    {
        const string Root = "Assets/CoastalKit";
        const string Output = Root + "/Generated";
        static T Save<T>(T value, string file)
            where T : Object
        {
            string path = Output + "/" + file;
            value.name = Path.GetFileNameWithoutExtension(file);
            T current = AssetDatabase.LoadAssetAtPath<T>(path);
            if (current == null)
            {
                AssetDatabase.CreateAsset(value, path);
                return value;
            }
            EditorUtility.CopySerialized(value, current);
            Object.DestroyImmediate(value);
            EditorUtility.SetDirty(current);
            return current;
        }

        static Texture2D Map(Texture2D texture, string name, bool mask = false, bool preserveCoverage = false)
        {
            string path = Output + "/Textures/" + name + ".png";
            File.WriteAllBytes(path, texture.EncodeToPNG());
            Object.DestroyImmediate(texture);
            AssetDatabase.ImportAsset(path, ImportAssetOptions.ForceSynchronousImport);
            var importer = (TextureImporter)AssetImporter.GetAtPath(path);
            importer.wrapMode = mask ? TextureWrapMode.Clamp : TextureWrapMode.Repeat;
            importer.sRGBTexture = !mask;
            importer.alphaIsTransparency = mask;
            if (preserveCoverage)
            {
                importer.mipMapsPreserveCoverage = true;
                importer.alphaTestReferenceValue = .36f;
            }
            importer.anisoLevel = 8;
            importer.mipmapEnabled = true;
            importer.textureCompression = TextureImporterCompression.Uncompressed;
            importer.SaveAndReimport();
            return AssetDatabase.LoadAssetAtPath<Texture2D>(path);
        }
        static Material Paint(string label, string shader, int kind, Texture2D texture = null, int queue = -1)
        {
            var m = new Material(AssetDatabase.LoadAssetAtPath<Shader>(Root + "/" + shader + ".shader"));
            if (texture)
                m.mainTexture = texture;
            m.SetFloat("_Kind", kind);
            if (shader == "Finish")
                m.SetFloat("_Depth", kind == 0 ? 0 : 1);
            m.renderQueue = queue;
            return Save(m, "Materials/" + label + ".mat");
        }
        static GameObject Finish(GameObject go)
        {
            var prefab = PrefabUtility.SaveAsPrefabAsset(go, Output + "/Prefabs/" + go.name + ".prefab");
            Object.DestroyImmediate(go);
            if (!prefab)
                throw new IOException("Could not save prefab");
            return prefab;
        }
        static void Part(GameObject parent, string name, Mesh mesh, Material material)
        {
            var go = new GameObject(name, typeof(MeshFilter), typeof(MeshRenderer));
            go.transform.SetParent(parent.transform, false);
            go.GetComponent<MeshFilter>().sharedMesh =
                Save(mesh, "Meshes/" + parent.name + " " + name + ".asset");
            go.GetComponent<MeshRenderer>().sharedMaterial = material;
        }
        static GameObject PlaneOrDome(string name, Material paint, float size, bool dome = false)
        {
            var go = GameObject.CreatePrimitive(dome ? PrimitiveType.Sphere : PrimitiveType.Quad);
            go.name = name;
            Object.DestroyImmediate(go.GetComponent<Collider>());
            go.transform.localScale = Vector3.one * size;
            if (!dome)
                go.transform.rotation = Quaternion.Euler(90, 0, 0);
            var r = go.GetComponent<MeshRenderer>();
            r.sharedMaterial = paint;
            r.shadowCastingMode = ShadowCastingMode.Off;
            return Finish(go);
        }
        [MenuItem("Tools/Coastal Kit/Rebuild assets")]
        public static void Build()
        {
            foreach (var folder in new[] { "Textures", "Materials", "Meshes", "Prefabs" })
                Directory.CreateDirectory(Output + "/" + folder);
            AssetDatabase.Refresh();
            var kit = ScriptableObject.CreateInstance<CoastalLibrary>();
            kit.needles = Map(Needles(), "Needle sprays", true);
            kit.green = Surface(0, "Bentgrass");
            kit.fairway = Surface(1, "Ryegrass");
            kit.rough = Surface(2, "Tall fescue");
            kit.sand = Surface(3, "Shell sand");
            var green = Paint("Putting green", "Cut", 0, kit.green);
            var fair = Paint("Fairway", "Cut", 1, kit.fairway);
            var rough = Paint("Rough", "Cut", 2, kit.rough);
            var sand = Paint("Bunker floor", "Cut", 3, kit.sand);
            kit.greenTile = PlaneOrDome("Putting Green", green, 1);
            kit.fairwayTile = PlaneOrDome("Fairway", fair, 1);
            kit.roughTile = PlaneOrDome("Rough", rough, 1);
            kit.sandTile = PlaneOrDome("Raked Sand", sand, 1);
            kit.pot = Bunker("Pot Bunker", false, sand, rough);
            kit.crescent = Bunker("Crescent Bunker", true, sand, rough);
            var bark =
                Paint("Pine bark", "Grove", 0, AssetDatabase.LoadAssetAtPath<Texture2D>(Root + "/Bark.jpg"));
            Material Leaves(string label, Species species)
            {
                var map = Map(Sprig(species), species + " sprig", true, true);
                return Paint(label, "Grove", 5, map);
            }
            var herb = Paint("Meadow", "Grove", 3);
            kit.pine = Tree("Shore Pine", Species.Pine, bark, Leaves("Evergreen", Species.Pine));
            kit.cypress = Tree("Wind Cypress", Species.Cypress, bark, Leaves("Cypress fans", Species.Cypress));
            kit.willow = Tree("Weeping Willow", Species.Willow, bark, Leaves("Willow leaves", Species.Willow));
            kit.fescue = Meadow("Golden Fescue", 0, herb);
            kit.lupine = Meadow("Blue Lupine", 1, herb);
            kit.broom = Meadow("Dune Broom", 2, herb);
            kit.sky =
                PlaneOrDome("Pacific Sky",
                            Paint("Daylight", "Finish", 0,
                                  AssetDatabase.LoadAssetAtPath<Texture2D>(Root + "/SkyDome.jpg"), 1000),
                            3000, true);
            kit.ocean = PlaneOrDome("Open Water", Paint("Swell", "Finish", 6, null, 2450), 3500);
            kit.ball = Ball(Paint("Pearl", "Finish", 1, null, 3060));
            Save(kit, "Coastal Library.asset");
            AssetDatabase.SaveAssets();
            Validate();
            Export();
        }
        [MenuItem("Tools/Coastal Kit/Validate assets")]
        public static void Validate()
        {
            var library = AssetDatabase.LoadAssetAtPath<CoastalLibrary>(Output + "/Coastal Library.asset");
            foreach (var prefab in library.Items)
            {
                if (!prefab || prefab.GetComponentsInChildren<MeshRenderer>().Length == 0)
                    throw new InvalidDataException("Missing model in Coastal Library");
                foreach (var r in prefab.GetComponentsInChildren<MeshRenderer>())
                {
                    var m = r.sharedMaterial;
                    var mesh = r.GetComponent<MeshFilter>().sharedMesh;
                    if (!mesh || mesh.vertexCount == 0 || !m || !m.shader ||
                        ShaderUtil.ShaderHasError(m.shader))
                        throw new InvalidDataException("Invalid geometry or shader in " + prefab.name);
                }
            }
            var sprigs = new System.Collections.Generic.HashSet<Texture>();
            foreach (var tree in new[] { library.pine, library.cypress, library.willow })
            {
                var crown = tree.transform.Find("Crown");
                var texture = crown.GetComponent<MeshRenderer>().sharedMaterial.mainTexture as Texture2D;
                var mesh = crown.GetComponent<MeshFilter>().sharedMesh;
                if (!texture || !sprigs.Add(texture) || texture.mipmapCount < 2 ||
                    texture.wrapMode != TextureWrapMode.Clamp || mesh.normals.Length != mesh.vertexCount ||
                    mesh.bounds.size.y < 2 || mesh.vertexCount > 48000)
                    throw new InvalidDataException("Invalid foliage for " + tree.name);
                Debug.Log($"Coastal Kit {tree.name} crown {mesh.vertexCount} vertices");
            }
            foreach (var t in new[] { library.green, library.fairway, library.rough, library.sand })
                if (!t || t.wrapMode != TextureWrapMode.Repeat || t.mipmapCount < 2)
                    throw new InvalidDataException("Missing repeating surface");
            foreach (var path in AssetDatabase.GetDependencies(AssetDatabase.GetAssetPath(library), true))
                if (path.StartsWith("Assets/") && !path.StartsWith(Root + "/"))
                    throw new InvalidDataException("External asset " + path);
            Debug.Log("Coastal Kit validated " + library.Items.Length + " prefabs");
        }
        [MenuItem("Tools/Coastal Kit/Export package")]
        public static void Export() => AssetDatabase.ExportPackage(Root, "CoastalKit.unitypackage",
                                                                   ExportPackageOptions.Recurse);
    }
}
