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

        const string TourPath = "Assets/Tour/TourRange.unity";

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
            PlayerSettings.SplashScreen.show = false;
            PlayerSettings.SplashScreen.showUnityLogo = false;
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
                if (EditorUserBuildSettings.activeBuildTarget == BuildTarget.WebGL)
                {
                    // The range uses the Links surface shader. Legacy overhead map
                    // textures in Resources would otherwise ship even without a map.
                    var web = asset.GetPlatformTextureSettings("WebGL");
                    web.overridden = true;
                    web.maxTextureSize = 32;
                    asset.SetPlatformTextureSettings(web);
                }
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
                var range = new GameObject("Cypress Cove").AddComponent<CoveRange>();
                range.style = AssetDatabase.LoadAssetAtPath<LinksStyle>("Assets/Tour/LinksStyle.asset");
                EditorSceneManager.SaveScene(scene, ScenePath);
            }
            else EditorSceneManager.OpenScene(ScenePath);
            EditorBuildSettings.scenes = new[] { new EditorBuildSettingsScene(ScenePath, true), new EditorBuildSettingsScene(TourPath,true) };
            AssetDatabase.SaveAssets();
        }

        [MenuItem("SwingScope/Build golf for Mac")]
        public static void Mac() => Build(BuildTarget.StandaloneOSX, "Builds/Mac/SwingScope Golf.app");

        [MenuItem("SwingScope/Export golf to Xcode")]
        public static void Export()
        {
            PlayerSettings.iOS.sdkVersion = iOSSdkVersion.DeviceSDK;
            Build(BuildTarget.iOS, "Builds/iOS");
        }

        public static void Simulator()
        {
            PlayerSettings.iOS.sdkVersion = iOSSdkVersion.SimulatorSDK;
            PlayerSettings.iOS.simulatorSdkArchitecture = AppleMobileArchitectureSimulator.ARM64;
            Build(BuildTarget.iOS, "Builds/Simulator");
        }

        [MenuItem("SwingScope/Build Tour Range sample for Mac")]
        public static void Tour() => Build(BuildTarget.StandaloneOSX, "Builds/Mac/Tour Range.app", true);

        // Export navigation only. The player owns terrain, scenery and physics.
        [Serializable]
        sealed class Navigation
        {
            public int width, height;
            public Route[] holes;

            [Serializable]
            public sealed class Route
            {
                public int par, yards;
                public Vector2[] route;
            }
        }

        [MenuItem("SwingScope/Build Arc Lab web replay")]
        public static void Web()
        {
            var compression = PlayerSettings.WebGL.compressionFormat;
            var caching = PlayerSettings.WebGL.dataCaching;
            var hash = PlayerSettings.WebGL.nameFilesAsHashes;
            try
            {
                // Arc Lab negotiates HTTP compression and gives the complete set
                // of player files one content-addressed URL.
                PlayerSettings.WebGL.compressionFormat = WebGLCompressionFormat.Disabled;
                PlayerSettings.WebGL.dataCaching = false;
                PlayerSettings.WebGL.nameFilesAsHashes = false;
                Build(BuildTarget.WebGL, "Builds/range");
                File.WriteAllText("Builds/range/Build/portrait-v1", "Static finish\n");
                File.WriteAllText("Builds/range/Build/woods-v1", "Articulated player\n");
                var nav = JsonUtility.FromJson<Navigation>(File.ReadAllText("Assets/Resources/Pebble.json"));
                if (nav.holes.Length != 18)
                    throw new InvalidDataException("Expected 18 Pebble Beach routes.");
                ArcChart.Write("Builds/range/Build/pebble.png");
                File.WriteAllText("Builds/range/Build/pebble-v1", JsonUtility.ToJson(nav));
                ArcPracticeChart.Write("Builds/range/Build");
            }
            finally
            {
                PlayerSettings.WebGL.compressionFormat = compression;
                PlayerSettings.WebGL.dataCaching = caching;
                PlayerSettings.WebGL.nameFilesAsHashes = hash;
            }
        }

        static void Build(BuildTarget target, string path, bool tour = false)
        {
            if (EditorUserBuildSettings.activeBuildTarget != target)
                throw new InvalidOperationException($"Switch the active Build Profile to {target} first.");
            if (tour && !Application.isBatchMode && !EditorSceneManager.SaveCurrentModifiedScenesIfUserWantsTo()) return;
            Prepare();
            if (EditorSceneManager.GetActiveScene().path != ScenePath)
                throw new InvalidOperationException("Range preparation cancelled.");
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            var scenes = target == BuildTarget.WebGL ? new[]{ScenePath} :
                tour ? new[]{TourPath} : new[]{ScenePath,TourPath};
            string id = PlayerSettings.GetApplicationIdentifier(UnityEditor.Build.NamedBuildTarget.Standalone);
            string product = PlayerSettings.productName;
            int height = PlayerSettings.defaultScreenHeight;
            var pipeline = (UniversalRenderPipelineAsset)GraphicsSettings.defaultRenderPipeline;
            int samples = pipeline.msaaSampleCount;
            try
            {
                // UIKit supplies a single-sample drawable. The embedded viewport can
                // be smaller than the screen, so a four-sample load pass is invalid.
                if (target == BuildTarget.iOS)
                {
                    pipeline.msaaSampleCount = 1;
                    EditorUtility.SetDirty(pipeline);
                    AssetDatabase.SaveAssets();
                }
                if (tour)
                {
                    PlayerSettings.productName = "Tour Range";
                    PlayerSettings.defaultScreenHeight = 720;
                    PlayerSettings.SetApplicationIdentifier(UnityEditor.Build.NamedBuildTarget.Standalone,
                        "com.ichen27.swingscope.tour");
                }
                foreach (string name in new[] {"Plan", "Tee", "Grass"})
                    {
                        var tex = (TextureImporter)AssetImporter.GetAtPath($"Assets/Tour/{name}.png");
                        tex.textureCompression = TextureImporterCompression.Uncompressed;
                        tex.npotScale = TextureImporterNPOTScale.None;
                        tex.wrapMode = TextureWrapMode.Clamp;
                        tex.anisoLevel = 8;
                        tex.SaveAndReimport();
                    }
                var report = BuildPipeline.BuildPlayer(scenes, path, target, BuildOptions.None);
                if (report.summary.result != BuildResult.Succeeded)
                    throw new InvalidOperationException($"{target} build failed with {report.summary.totalErrors} errors.");
                Debug.Log($"Range built for {target} at {path}");
            }
            finally
            {
                if (pipeline.msaaSampleCount != samples)
                {
                    pipeline.msaaSampleCount = samples;
                    EditorUtility.SetDirty(pipeline);
                    AssetDatabase.SaveAssets();
                }
                if (tour)
                {
                    PlayerSettings.productName = product;
                    PlayerSettings.defaultScreenHeight = height;
                    PlayerSettings.SetApplicationIdentifier(UnityEditor.Build.NamedBuildTarget.Standalone, id);
                }
            }
        }
    }
}
