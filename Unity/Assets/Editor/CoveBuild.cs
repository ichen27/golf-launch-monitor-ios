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

        [MenuItem("SwingScope/Prepare golf scene")]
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
            urp.shadowDistance = 115f;
            EditorUtility.SetDirty(urp);
            GraphicsSettings.defaultRenderPipeline = urp;
            QualitySettings.renderPipeline = urp;
            PlayerSettings.iOS.targetOSVersionString = "17.0";
            PlayerSettings.defaultInterfaceOrientation = UIOrientation.LandscapeLeft;
            PlayerSettings.productName = "SwingScope Golf";
            PlayerSettings.companyName = "SwingScope";
            PlayerSettings.defaultScreenWidth = 1280;
            PlayerSettings.defaultScreenHeight = 780;
            PlayerSettings.fullScreenMode = FullScreenMode.Windowed;
            PlayerSettings.resizableWindow = true;
            PlayerSettings.SetApplicationIdentifier(UnityEditor.Build.NamedBuildTarget.Standalone,
                "com.ichen27.swingscope.range.mac");
            PlayerSettings.SetApplicationIdentifier(UnityEditor.Build.NamedBuildTarget.iOS,
                "com.ichen27.swingscope.range");
            foreach (string key in new[] { "Chart", "Field", "Lanes", "Range", "PebbleTurf", "PebbleMaps" })
            {
                var asset = (TextureImporter)AssetImporter.GetAtPath("Assets/Resources/" + key + ".png");
                asset.npotScale = TextureImporterNPOTScale.None;
                asset.maxTextureSize = 4096;
                asset.wrapMode = TextureWrapMode.Clamp;
                asset.anisoLevel = 8;
                if (AssetDatabase.WriteImportSettingsIfDirty(asset.assetPath))
                    AssetDatabase.ImportAsset(asset.assetPath, ImportAssetOptions.ForceUpdate);
            }
            // Keep a referenced material in Resources so IL2CPP retains the shader.
            const string materialPath = "Assets/Resources/CoveLit.mat";
            if (!AssetDatabase.LoadAssetAtPath<Material>(materialPath))
                AssetDatabase.CreateAsset(new Material(Shader.Find("Universal Render Pipeline/Lit")), materialPath);
            const string accentPath = "Assets/Resources/CoveAccent.mat";
            if (!AssetDatabase.LoadAssetAtPath<Material>(accentPath))
                AssetDatabase.CreateAsset(new Material(Shader.Find("Universal Render Pipeline/Unlit")), accentPath);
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

        [MenuItem("SwingScope/Build golf for Mac")]
        public static void Mac() => Build(BuildTarget.StandaloneOSX, "Builds/Mac/SwingScope Golf.app");

        [MenuItem("SwingScope/Export golf to Xcode")]
        public static void Export() => Build(BuildTarget.iOS, "Builds/iOS");

        static void Build(BuildTarget target, string path)
        {
            if (EditorUserBuildSettings.activeBuildTarget != target)
                throw new InvalidOperationException($"Switch the active Build Profile to {target} first.");
            Prepare();
            if (EditorSceneManager.GetActiveScene().path != ScenePath)
                throw new InvalidOperationException("Range preparation cancelled.");
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            var report = BuildPipeline.BuildPlayer(new[] { ScenePath }, path, target, BuildOptions.None);
            if (report.summary.result != BuildResult.Succeeded)
                throw new InvalidOperationException($"{target} build failed with {report.summary.totalErrors} errors.");
            Debug.Log($"Range built for {target} at {path}");
        }
    }
}
