#if UNITY_IOS
using UnityEditor;
using UnityEditor.Callbacks;
using UnityEditor.iOS.Xcode;

namespace SwingScope
{
    static class DimplePhysicsBuild
    {
        [PostProcessBuild]
        static void LinkFramework(BuildTarget target, string path)
        {
            if (target != BuildTarget.iOS) return;
            var file = PBXProject.GetPBXProjectPath(path);
            var project = new PBXProject();
            project.ReadFromFile(file);
            project.AddFrameworkToProject(project.GetUnityFrameworkTargetGuid(), "JavaScriptCore.framework", false);
            project.WriteToFile(file);
        }
    }
}
#endif
