using System.IO;
using UnityEditor;
using UnityEditor.Build;
using UnityEditor.Build.Reporting;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace SwingScope
{
    // Static portrait for the Web range. Bake only in the temporary build scene,
    // leaving the shared source scene and mobile players untouched.
    sealed class FinishBuild : IProcessSceneWithReport
    {
        public int callbackOrder => 0;

        public void OnProcessScene(Scene scene, BuildReport report)
        {
            if (report == null || report.summary.platform != BuildTarget.WebGL ||
                scene.path != "Assets/CypressCove.unity") return;

            var parent = GameObject.FindFirstObjectByType<CoveRange>();
            if (!parent) throw new BuildFailedException("Missing range for the portrait.");
            var root = new GameObject("Held finish");
            root.transform.SetParent(parent.transform, false);
            root.transform.localScale = Vector3.one / PebbleCourse.Yard;
            root.SetActive(false);
            var paint = AssetDatabase.LoadAssetAtPath<Material>("Assets/Resources/CoveLit.mat");
            using var stream = File.OpenRead("Assets/Editor/Finish.bytes");
            using var reader = new BinaryReader(stream);
            if (new string(reader.ReadChars(4)) != "ARC1")
                throw new BuildFailedException("Unrecognized portrait mesh.");
            int batches = 0;
            var bounds = new Bounds();
            while (stream.Position < stream.Length)
            {
                var rgb = reader.ReadUInt32();
                int count = reader.ReadUInt16();
                int size = reader.ReadInt32();
                if (++batches > 64 || count < 3 || size < 3 || size > 500000 || size % 3 != 0)
                    throw new BuildFailedException("Invalid portrait batch.");
                var points = new Vector3[count];
                var normals = new Vector3[count];
                var triangles = new int[size];
                // Reflect X and reverse the winding for Unity. Input units are tenths of a millimetre.
                for (int i = 0; i < count; i++)
                {
                    points[i] = new Vector3(-reader.ReadInt16(), reader.ReadInt16(), reader.ReadInt16()) * .0001f;
                    normals[i] = new Vector3(-reader.ReadSByte(), reader.ReadSByte(), reader.ReadSByte()).normalized;
                    if (batches == 1 && i == 0) bounds = new Bounds(points[i], Vector3.zero);
                    else bounds.Encapsulate(points[i]);
                }
                for (int i = 0; i < size; i += 3)
                {
                    triangles[i] = reader.ReadUInt16();
                    triangles[i + 2] = reader.ReadUInt16();
                    triangles[i + 1] = reader.ReadUInt16();
                }
                foreach (int index in triangles)
                    if (index >= count) throw new BuildFailedException("Invalid portrait index.");
                var label = rgb.ToString("X6");
                var part = new GameObject(label);
                part.transform.SetParent(root.transform, false);
                var mesh = new Mesh { name = label, vertices = points, normals = normals, triangles = triangles };
                mesh.RecalculateBounds();
                part.AddComponent<MeshFilter>().sharedMesh = mesh;
                var material = new Material(paint) {
                    color = new Color32((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb, 255)
                };
                bool metal = rgb == 0xb9c5ce || rgb == 0x828e99;
                material.SetFloat("_Smoothness", metal ? .6f : .16f);
                material.SetFloat("_Metallic", metal ? .42f : 0);
                part.AddComponent<MeshRenderer>().sharedMaterial = material;
            }
            if (Mathf.Abs(bounds.min.y) > .002f || Mathf.Abs(bounds.max.y - 2.0905f) > .01f)
                throw new BuildFailedException($"Check portrait scale and shoe height. Bounds {bounds}");
            Debug.Log($"Arc portrait built with {batches} materials, bounds in metres {bounds}.");
        }
    }
}
