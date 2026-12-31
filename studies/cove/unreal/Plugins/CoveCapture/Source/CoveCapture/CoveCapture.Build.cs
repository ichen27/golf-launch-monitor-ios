using UnrealBuildTool;

public class CoveCapture : ModuleRules
{
    public CoveCapture(ReadOnlyTargetRules target) : base(target)
    {
        PCHUsage = PCHUsageMode.UseExplicitOrSharedPCHs;
        PrivateDependencyModuleNames.AddRange(new[] {
            "Core", "CoreUObject", "Engine", "Json", "UnrealEd", "AssetTools",
            "AssetRegistry", "LevelEditor", "MaterialEditor", "ProceduralMeshComponent",
            "StaticMeshDescription", "MeshDescription", "RenderCore"
        });
    }
}
