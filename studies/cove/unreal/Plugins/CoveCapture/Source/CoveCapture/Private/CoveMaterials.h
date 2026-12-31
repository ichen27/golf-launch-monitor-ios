#pragma once

#include "AssetImportTask.h"
#include "AssetToolsModule.h"
#include "Engine/Texture2D.h"
#include "Factories/MaterialFactoryNew.h"
#include "MaterialEditingLibrary.h"
#include "Materials/Material.h"
#include "Materials/MaterialExpressionCameraVectorWS.h"
#include "Materials/MaterialExpressionConstant.h"
#include "Materials/MaterialExpressionCustom.h"
#include "Materials/MaterialExpressionMultiply.h"
#include "Materials/MaterialExpressionPixelDepth.h"
#include "Materials/MaterialExpressionScalarParameter.h"
#include "Materials/MaterialExpressionTextureCoordinate.h"
#include "Materials/MaterialExpressionTextureObject.h"
#include "Materials/MaterialExpressionVertexColor.h"
#include "Materials/MaterialExpressionWorldPosition.h"
#include "Misc/FileHelper.h"
#include "Subsystems/EditorAssetSubsystem.h"

// Only editor UObjects are created here. The three fragment programs are the
// original authored shader sources, kept alongside the plugin for editing.
namespace Cove
{
using Materials = TMap<FString, UMaterialInterface*>;
using Editing = UMaterialEditingLibrary;

static UTexture* Texture(const FString& File)
{
    auto* Task = NewObject<UAssetImportTask>();
    Task->Filename = FPaths::ConvertRelativePathToFull(FPaths::ProjectDir() / File);
    Task->DestinationPath = TEXT("/Game/Cove");
    Task->bAutomated = true;
    Task->bSave = true;
    Task->bReplaceExisting = false;
    FAssetToolsModule::GetModule().Get().ImportAssetTasks({Task});
    const FString Name = FPaths::GetBaseFilename(File);
    UTexture* Result = LoadObject<UTexture>(nullptr, *FString::Printf(TEXT("/Game/Cove/%s.%s"), *Name, *Name));
    if (Result)
    {
        Result->NeverStream = true;
        Result->MarkPackageDirty();
    }
    return Result;
}

template<class T> static T* Node(UMaterial* Mat, int32 X, int32 Y)
{
    return CastChecked<T>(Editing::CreateMaterialExpression(Mat, T::StaticClass(), X, Y));
}

static UMaterial* Graph(const TCHAR* Name, const TCHAR* Program, UTexture* Clouds, UTexture* Course, UTexture* Grass, bool bSea = false)
{
    auto* Mat = Cast<UMaterial>(FAssetToolsModule::GetModule().Get().CreateAsset(
        Name, TEXT("/Game/Cove"), UMaterial::StaticClass(), NewObject<UMaterialFactoryNew>()));
    if (!Mat) return nullptr;
    Mat->TwoSided = true;
    const bool bUnlit = Clouds != nullptr;
    if (bUnlit) Mat->SetShadingModel(MSM_Unlit);
    UMaterialExpression* Base = nullptr;
    if (Program)
    {
        auto* Custom = Node<UMaterialExpressionCustom>(Mat, -635, 0);
        const FString Path = FPaths::ProjectPluginsDir() / TEXT("CoveCapture/Shaders") / (FString(Program) + TEXT(".ush"));
        if (!FFileHelper::LoadFileToString(Custom->Code, *Path)) return nullptr;
        Custom->OutputType = CMOT_Float3;
        Custom->Inputs.Reset();
        auto Link = [Custom](const TCHAR* Label, UMaterialExpression* Source)
        {
            auto& Input = Custom->Inputs.AddDefaulted_GetRef();
            Input.InputName = FName(Label);
            Input.Input.Connect(0, Source);
        };
        auto Image = [Mat](UTexture* Source, int32 Row)
        {
            auto* Object = Node<UMaterialExpressionTextureObject>(Mat, -1030, Row * 230);
            Object->Texture = Source;
            return Object;
        };
        if (Course)
        {
            Link(TEXT("UV"), Node<UMaterialExpressionTextureCoordinate>(Mat, -1030, 0));
            Link(TEXT("CourseMap"), Image(Course, 1));
            Link(TEXT("GrassMap"), Image(Grass, 2));
            Link(TEXT("Depth"), Node<UMaterialExpressionPixelDepth>(Mat, -1030, 690));
        }
        else if (FCString::Strcmp(Program, TEXT("SKY")) == 0)
        {
            Link(TEXT("Eye"), Node<UMaterialExpressionCameraVectorWS>(Mat, -1030, 0));
            Link(TEXT("Clouds"), Image(Clouds, 1));
        }
        else
        {
            Link(TEXT("Pos"), Node<UMaterialExpressionWorldPosition>(Mat, -1030, 0));
            Link(TEXT("Eye"), Node<UMaterialExpressionCameraVectorWS>(Mat, -1030, 230));
            Link(TEXT("Depth"), Node<UMaterialExpressionPixelDepth>(Mat, -1030, 460));
            Link(TEXT("Clouds"), Image(Clouds, 3));
            auto* Time = Node<UMaterialExpressionScalarParameter>(Mat, -1030, 920);
            Time->ParameterName = TEXT("ShotTime");
            Time->DefaultValue = 0.f;
            Link(TEXT("Seconds"), Time);
            auto* Sea = Node<UMaterialExpressionConstant>(Mat, -1030, 1150);
            Sea->R = bSea ? 1.f : 0.f;
            Link(TEXT("Sea"), Sea);
        }
        Base = Custom;
    }
    else Base = Node<UMaterialExpressionVertexColor>(Mat, -635, 0);

    if (!Editing::ConnectMaterialProperty(Base, TEXT(""), bUnlit ? MP_EmissiveColor : MP_BaseColor)) return nullptr;
    if (!bUnlit)
    {
        auto* Bounce = Node<UMaterialExpressionMultiply>(Mat, -330, 280);
        Bounce->ConstB = Program ? .36f : .74f;
        Bounce->A.Connect(0, Base);
        auto* Rough = Node<UMaterialExpressionConstant>(Mat, -330, 110);
        Rough->R = .87f;
        auto* Spec = Node<UMaterialExpressionConstant>(Mat, -330, -80);
        Spec->R = .16f;
        if (!Editing::ConnectMaterialProperty(Bounce, TEXT(""), MP_EmissiveColor)
            || !Editing::ConnectMaterialProperty(Rough, TEXT(""), MP_Roughness)
            || !Editing::ConnectMaterialProperty(Spec, TEXT(""), MP_Specular)) return nullptr;
    }
    Editing::RecompileMaterial(Mat);
    return GEditor->GetEditorSubsystem<UEditorAssetSubsystem>()->SaveLoadedAsset(Mat) ? Mat : nullptr;
}

static bool BuildMaterials(Materials& Mats)
{
    auto* Clouds = Texture(TEXT("Sky.jpg"));
    auto* Course = Texture(TEXT("Ground.jpg"));
    auto* Grass = Texture(TEXT("Ryegrass.png"));
    if (!Clouds || !Course || !Grass) return false;
    Mats.Add(TEXT("sky"), Graph(TEXT("Clouds"), TEXT("SKY"), Clouds, nullptr, nullptr));
    Mats.Add(TEXT("ground"), Graph(TEXT("Links"), TEXT("TURF"), nullptr, Course, Grass));
    Mats.Add(TEXT("color"), Graph(TEXT("Orchard"), nullptr, nullptr, nullptr, nullptr));
    Mats.Add(TEXT("water"), Graph(TEXT("Pond"), TEXT("WATER"), Clouds, nullptr, nullptr));
    Mats.Add(TEXT("ocean"), Graph(TEXT("Atlantic"), TEXT("WATER"), Clouds, nullptr, nullptr, true));
    for (const auto& Pair : Mats) if (!Pair.Value) return false;
    return true;
}
}
