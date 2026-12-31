// Editor adapter for a project prepared and checked by cove-unreal.
// No capture or level changes occur during an ordinary interactive launch.
#include "CoreMinimal.h"
#include "Modules/ModuleManager.h"
#include "Editor.h"
#include "EngineUtils.h"
#include "Camera/CameraActor.h"
#include "Camera/CameraComponent.h"
#include "Components/DirectionalLightComponent.h"
#include "Components/ExponentialHeightFogComponent.h"
#include "Components/SceneCaptureComponent2D.h"
#include "Components/StaticMeshComponent.h"
#include "Containers/Ticker.h"
#include "Engine/DirectionalLight.h"
#include "Engine/ExponentialHeightFog.h"
#include "Engine/SceneCapture2D.h"
#include "Engine/StaticMeshActor.h"
#include "Engine/TextureRenderTarget2D.h"
#include "Kismet/KismetRenderingLibrary.h"
#include "LevelEditorSubsystem.h"
#include "Materials/MaterialInstanceDynamic.h"
#include "Misc/App.h"
#include "Misc/CommandLine.h"
#include "Misc/EngineVersion.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "Subsystems/UnrealEditorSubsystem.h"
#include "CoveGeometry.h"

namespace Cove
{
static FPostProcessSettings Exposure()
{
    FPostProcessSettings P;
    P.bOverride_AutoExposureMethod = true;
    P.AutoExposureMethod = AEM_Manual;
    P.bOverride_AutoExposureApplyPhysicalCameraExposure = true;
    P.AutoExposureApplyPhysicalCameraExposure = false;
    P.bOverride_AutoExposureBias = true;
    P.AutoExposureBias = .62f;
    P.bOverride_ColorSaturation = true;
    P.ColorSaturation = FVector4(1, 1, 1, .89);
    P.bOverride_ColorContrast = true;
    P.ColorContrast = FVector4(1, 1, 1, .93);
    P.bOverride_MotionBlurAmount = true;
    P.MotionBlurAmount = 0;
    P.bOverride_BloomIntensity = true;
    P.BloomIntensity = 0;
    P.bOverride_VignetteIntensity = true;
    P.VignetteIntensity = .11f;
    P.bOverride_AmbientOcclusionIntensity = true;
    P.AmbientOcclusionIntensity = .7f;
    return P;
}

static void Lights(UWorld* World, UMaterialInterface* Sky)
{
    auto* Globe = World->SpawnActor<AStaticMeshActor>();
    Globe->SetActorLabel(TEXT("Cloud panorama"));
    auto* Shell = Globe->GetStaticMeshComponent();
    Shell->SetMobility(EComponentMobility::Movable);
    Shell->SetStaticMesh(LoadObject<UStaticMesh>(nullptr, TEXT("/Engine/BasicShapes/Sphere.Sphere")));
    Globe->SetActorScale3D(FVector(2000));
    Shell->SetMaterial(0, Sky);
    Shell->SetCastShadow(false);
    Globe->SetActorEnableCollision(false);

    auto* Sun = World->SpawnActor<ADirectionalLight>(FVector(0, 0, 16000), FVector(.34, .58, -.74).Rotation());
    Sun->SetActorLabel(TEXT("Coastal sun"));
    auto* Lamp = Sun->FindComponentByClass<UDirectionalLightComponent>();
    Lamp->SetMobility(EComponentMobility::Movable);
    Lamp->SetIntensity(3.75f);
    Lamp->SetLightColor(FLinearColor(1, .935f, .822f, 1));
    Lamp->SetDynamicShadowDistanceMovableLight(20000);
    Lamp->SetDynamicShadowCascades(4);
    Lamp->SetLightSourceAngle(1.25f);

    auto* Mist = World->SpawnActor<AExponentialHeightFog>(FVector(0, 0, -800), FRotator::ZeroRotator);
    Mist->SetActorLabel(TEXT("Coastal air"));
    auto* Fog = Mist->FindComponentByClass<UExponentialHeightFogComponent>();
    Fog->SetFogDensity(.017f);
    Fog->SetFogCutoffDistance(0);
    Fog->SetFogHeightFalloff(.045f);
    Fog->SetFogInscatteringColor(FLinearColor(.46f, .58f, .69f, 1));
}

struct Pose
{
    FVector Eye;
    FRotator Rotation;
    float Degrees;
    explicit Pose(const Object& Source)
    {
        Eye = Triple(Source->GetArrayField(TEXT("eye")));
        Rotation = (Triple(Source->GetArrayField(TEXT("aim"))) - Eye).Rotation();
        Degrees = Source->GetNumberField(TEXT("fov"));
    }
};

struct Frame
{
    FString Name;
    Pose View;
    float Time;
};

class FModule final : public IModuleInterface
{
    FTSTicker::FDelegateHandle Callback;
    FString Pass, Destination;
    Object Data;
    TArray<Frame> Frames;
    TArray<UMaterialInstanceDynamic*> Water;
    ASceneCapture2D* Camera = nullptr;
    USceneCaptureComponent2D* Sensor = nullptr;
    UWorld* World = nullptr;
    int32 Warmup = 60, Step = 0, Index = 0;
    int32 StartupDelay = 15;

    static void Place(UWorld* Target, const FString& Label, const Pose& View)
    {
        auto* Actor = Target->SpawnActor<ACameraActor>(View.Eye, View.Rotation);
        Actor->SetActorLabel(TEXT("View • ") + Label);
        auto* C = Actor->GetCameraComponent();
        C->SetFieldOfView(View.Degrees);
        C->SetAspectRatio(16.f / 9.f);
        C->SetConstraintAspectRatio(true);
        C->PostProcessSettings = Exposure();
        C->PostProcessBlendWeight = 1;
    }

    bool Initialize()
    {
        auto& Files = IFileManager::Get();
        Destination = FPaths::ConvertRelativePathToFull(FPaths::ProjectSavedDir() / TEXT("CoveFrames"));
        if (Files.DirectoryExists(*Destination)) return false;
        FString JSON;
        if (!FFileHelper::LoadFileToString(JSON, *(FPaths::ProjectDir() / TEXT("CoveNative/scene.json"))) ||
            !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(JSON), Data) || !Data.IsValid()) return false;
        const auto& Parts = Data->GetArrayField(TEXT("parts"));
        auto* Editor = GEditor->GetEditorSubsystem<UUnrealEditorSubsystem>();
        auto* Level = GEditor->GetEditorSubsystem<ULevelEditorSubsystem>();
        auto* Assets = GEditor->GetEditorSubsystem<UEditorAssetSubsystem>();
        const bool bImport = Pass == TEXT("import");
        if (bImport != Data->HasField(TEXT("meshRoot"))) return false;
        if (bImport)
        {
            const FString Folder = Data->GetStringField(TEXT("meshRoot"));
            if (!Folder.IsEmpty() && (!Folder.StartsWith(TEXT("/Game/")) ||
                !FPackageName::IsValidLongPackageName(Folder) || Assets->DoesDirectoryContainAssets(Folder, true))) return false;
            if (Parts.IsEmpty() || Assets->DoesDirectoryContainAssets(TEXT("/Game/Cove"), true) ||
                !Level->NewLevel(TEXT("/Game/Cove/Pieces"))) return false;
            World = Editor->GetEditorWorld();
            Materials Mats;
            if (!World || !BuildMaterials(Mats)) return false;
            for (const auto& Row : Parts) if (!AddGroup(World, Row->AsObject(), Mats, Folder)) return false;
            if (!Folder.IsEmpty() && Assets->DoesDirectoryContainAssets(Folder, true) &&
                !Assets->SaveDirectory(Folder, false, true)) return false;
            return Assets->SaveDirectory(TEXT("/Game/Cove"), true, true) && Level->SaveCurrentLevel();
        }
        const auto& Drive = Data->GetArrayField(TEXT("frames"));
        const auto& Details = Data->GetObjectField(TEXT("details"));
        if (Parts.Num() != 33 || Drive.Num() != 264 || !Details.IsValid() || Details->Values.Num() != 4) return false;
        const FString Map = TEXT("/Game/Cove/Range");
        const bool bNew = !Assets->DoesAssetExist(Map);
        if (bNew)
        {
            if (Assets->DoesDirectoryContainAssets(TEXT("/Game/CoveMeshes"), true) ||
                Assets->DoesDirectoryContainAssets(TEXT("/Game/Cove"), true) || !Level->NewLevel(Map)) return false;
        }
        else if (Editor->GetEditorWorld()->GetPathName() != Map + TEXT(".Range") && !Level->LoadLevel(Map)) return false;
        World = Editor->GetEditorWorld();
        if (!World) return false;
        if (bNew)
        {
            Materials Mats;
            if (!BuildMaterials(Mats)) return false;
            Lights(World, Mats.FindRef(TEXT("sky")));
            for (const auto& Row : Parts) if (!AddGroup(World, Row->AsObject(), Mats, TEXT("/Game/CoveMeshes"))) return false;
            const Pose Address(Drive[0]->AsObject());
            Place(World, TEXT("Address"), Address);
            Place(World, TEXT("Flight"), Pose(Drive[94]->AsObject()));
            Place(World, TEXT("Landing"), Pose(Drive[180]->AsObject()));
            Editor->SetLevelViewportCameraInfo(Address.Eye, Address.Rotation);
        }
        for (const FString Name : {TEXT("tee"), TEXT("bunker"), TEXT("green"), TEXT("water")})
        {
            if (!Details->HasField(Name)) return false;
            const Pose View(Details->GetObjectField(Name));
            if (bNew) Place(World, Name.Left(1).ToUpper() + Name.Mid(1), View);
            Frames.Add(Frame{Name, View, 0});
        }
        if (bNew && (!Assets->SaveDirectory(TEXT("/Game/CoveMeshes"), false, true) ||
            !Assets->SaveDirectory(TEXT("/Game/Cove"), true, true) || !Level->SaveCurrentLevel())) return false;

        // Only transient objects below this point. Never resave the level.
        for (TActorIterator<AActor> It(World); It; ++It)
        {
            const auto& Label = It->GetActorLabel();
            if (Label != TEXT("Cove_water") && Label != TEXT("Cove_ocean")) continue;
            auto* Component = It->FindComponentByClass<UProceduralMeshComponent>();
            if (!Component) return false;
            auto* Material = Component->CreateDynamicMaterialInstance(0);
            if (!Material) return false;
            Water.Add(Material);
        }
        if (Water.Num() != 2) return false;
        Camera = World->SpawnActor<ASceneCapture2D>();
        Sensor = Camera->GetCaptureComponent2D();
        Sensor->bCaptureEveryFrame = false;
        Sensor->bCaptureOnMovement = false;
        Sensor->bAlwaysPersistRenderingState = true;
        Sensor->TextureTarget = UKismetRenderingLibrary::CreateRenderTarget2D(World,1920,1080,RTF_RGBA8);
        Sensor->CaptureSource = SCS_FinalColorLDR;
        Sensor->PostProcessSettings = Exposure();
        Camera->SetActorLabel(TEXT("Drive • Follow"));
        Aim(Pose(Drive[0]->AsObject()));
        for (int32 I = 0; I < Drive.Num(); ++I)
        {
            if (Pass == TEXT("proof") && I != 0 && I != 94) continue;
            Frames.Add(Frame{FString::Printf(TEXT("frame%04d"), I), Pose(Drive[I]->AsObject()), I / 24.f});
        }
        return Sensor->TextureTarget && Files.MakeDirectory(*Destination, true);
    }

    void Aim(const Pose& View)
    {
        Camera->SetActorLocationAndRotation(View.Eye, View.Rotation);
        Sensor->FOVAngle = View.Degrees;
    }

    bool Finish(bool bSuccess)
    {
        if (!bSuccess)
        {
            UE_LOG(LogTemp, Error, TEXT("Cove capture failed. Check project preparation and use a new output directory."));
        }
        else
        {
            UE_LOG(LogTemp, Display, TEXT("Cove %s complete."), *Pass);
        }
        FPlatformMisc::RequestExitWithStatus(false, bSuccess ? 0 : 1);
        return false;
    }

    bool Tick(float)
    {
        if (!GEditor || StartupDelay-- > 0) return true;
        if (!Camera && !Initialize()) return Finish(false);
        if (Pass == TEXT("import")) return Finish(true);
        if (Warmup-- > 0) return true;
        if (Index == Frames.Num())
        {
            const FString Marker = Destination / (Pass + TEXT(".complete"));
            return Finish(FFileHelper::SaveStringToFile(FEngineVersion::Current().ToString(), *Marker));
        }
        const auto& FrameData = Frames[Index];
        if (Step == 0)
        {
            Aim(FrameData.View);
            for (auto* Material : Water) Material->SetScalarParameterValue(TEXT("ShotTime"), FrameData.Time);
        }
        else if (Step < 3) Sensor->CaptureScene();
        else
        {
            const FString File = FrameData.Name + TEXT(".png");
            UKismetRenderingLibrary::ExportRenderTarget(World, Sensor->TextureTarget, Destination, File);
            if (IFileManager::Get().FileSize(*(Destination / File)) < 1500) return Finish(false);
            ++Index;
        }
        Step = (Step + 1) % 4;
        return true;
    }

public:
    virtual void StartupModule() override
    {
        if (!FApp::IsUnattended() || !FParse::Value(FCommandLine::Get(), TEXT("CovePass="), Pass)) return;
        if (Pass != TEXT("proof") && Pass != TEXT("drive") && Pass != TEXT("import")) { Finish(false); return; }
        Callback = FTSTicker::GetCoreTicker().AddTicker(FTickerDelegate::CreateRaw(this, &FModule::Tick));
    }

    virtual void ShutdownModule() override
    {
        if (Callback.IsValid()) FTSTicker::GetCoreTicker().RemoveTicker(Callback);
    }
};
}
IMPLEMENT_MODULE(Cove::FModule, CoveCapture)
