using System;
using System.IO;
using UnityEditor;
using UnityEditor.Build.Reporting;
using UnityEditor.SceneManagement;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.Rendering.Universal;

namespace SwingScope
{
    public static class CoveBuild
    {
        const string ScenePath = "Assets/CypressCove.unity";

        [MenuItem("SwingScope/Prepare driving range")]
        public static void Prepare()
        {
            if (!Application.isBatchMode && !EditorSceneManager.SaveCurrentModifiedScenesIfUserWantsTo())
                return;
            const string pipeline = "Assets/CoveURP.asset";
            var urp = AssetDatabase.LoadAssetAtPath<UniversalRenderPipelineAsset>(pipeline);
            if (!urp)
            {
                var renderer = ScriptableObject.CreateInstance<UniversalRendererData>();
                AssetDatabase.CreateAsset(renderer, "Assets/CoveRenderer.asset");
                urp = UniversalRenderPipelineAsset.Create(renderer);
                urp.msaaSampleCount = 4;
                AssetDatabase.CreateAsset(urp, pipeline);
            }
            GraphicsSettings.defaultRenderPipeline = urp;
            QualitySettings.renderPipeline = urp;
            PlayerSettings.defaultInterfaceOrientation = UIOrientation.LandscapeLeft;
            PlayerSettings.productName = "SwingScope Range";
            PlayerSettings.SetApplicationIdentifier(UnityEditor.Build.NamedBuildTarget.iOS,
                "com.ichen27.swingscope.range");
            foreach (string key in new[] { "Chart", "Field", "Lanes", "Range" })
            {
                var asset = (TextureImporter)AssetImporter.GetAtPath("Assets/Resources/" + key + ".png");
                asset.npotScale = TextureImporterNPOTScale.None;
                asset.maxTextureSize = 4096;
                asset.wrapMode = TextureWrapMode.Clamp;
                asset.anisoLevel = 8;
                asset.SaveAndReimport();
            }
            // Keep a referenced material in Resources so IL2CPP retains the shader.
            const string materialPath = "Assets/Resources/CoveLit.mat";
            if (!AssetDatabase.LoadAssetAtPath<Material>(materialPath))
                AssetDatabase.CreateAsset(new Material(Shader.Find("Universal Render Pipeline/Lit")), materialPath);
            if (!File.Exists(ScenePath))
            {
                var scene = EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
                new GameObject("Cypress Cove").AddComponent<CoveRange>();
                EditorSceneManager.SaveScene(scene, ScenePath);
            }
            else EditorSceneManager.OpenScene(ScenePath);
            EditorBuildSettings.scenes = new[] { new EditorBuildSettingsScene(ScenePath, true) };
            AssetDatabase.SaveAssets();
        }

        [MenuItem("SwingScope/Export range to Xcode")]
        public static void Export()
        {
            if (EditorUserBuildSettings.activeBuildTarget != BuildTarget.iOS)
                throw new InvalidOperationException("Switch the active Build Profile to iOS first.");
            Prepare();
            if (EditorSceneManager.GetActiveScene().path != ScenePath)
                throw new InvalidOperationException("Range preparation cancelled.");
            var report = BuildPipeline.BuildPlayer(new[] { ScenePath }, "Builds/iOS",
                BuildTarget.iOS, BuildOptions.None);
            if (report.summary.result != BuildResult.Succeeded)
                throw new InvalidOperationException("iOS export failed. Check the Unity build log.");
        }
    }
}
