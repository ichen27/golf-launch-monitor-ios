#pragma once

#include "CoveMaterials.h"
#include "AssetRegistry/AssetRegistryModule.h"
#include "Components/InstancedStaticMeshComponent.h"
#include "Dom/JsonObject.h"
#include "Engine/StaticMesh.h"
#include "Engine/World.h"
#include "MeshDescription.h"
#include "Misc/PackageName.h"
#include "ProceduralMeshComponent.h"
#include "StaticMeshAttributes.h"

namespace Cove
{
using Object = TSharedPtr<FJsonObject>;
using Item = TSharedPtr<FJsonValue>;

static FVector Triple(const TArray<Item>& A)
{
    if (A.Num() != 3) return FVector::ZeroVector;
    return FVector(A[0]->AsNumber(), A[1]->AsNumber(), A[2]->AsNumber());
}

struct Vertex
{
    float X, Y, Z, NX, NY, NZ, U, V, R, G, B;
    FVector3f Position() const { return {X, Y, Z}; }
    FVector3f Normal() const { return {NX, NY, NZ}; }
    FLinearColor Color() const { return {R, G, B, 1.f}; }
};
static_assert(sizeof(Vertex) == 44);

struct Mesh
{
    TArray<Vertex> Points;
    TArray<int32> Indices;

    bool Load(const FString& Name)
    {
        if (Name.IsEmpty()) return false;
        for (TCHAR C : Name) if (!FChar::IsAlnum(C) && C != '_') return false;
        const FString File = FPaths::ProjectDir() / TEXT("CoveNative") / Name;
        TArray<uint8> V, I;
        if (!FFileHelper::LoadFileToArray(V, *(File + TEXT(".vertices"))) ||
            !FFileHelper::LoadFileToArray(I, *(File + TEXT(".indices"))) ||
            V.IsEmpty() || V.Num() % 44 || I.IsEmpty() || I.Num() % 12) return false;
        Points.SetNumUninitialized(V.Num() / 44);
        Indices.SetNumUninitialized(I.Num() / 4);
        FMemory::Memcpy(Points.GetData(), V.GetData(), V.Num());
        FMemory::Memcpy(Indices.GetData(), I.GetData(), I.Num());
        for (int32 Index : Indices) if (!Points.IsValidIndex(Index)) return false;
        return true;
    }

    UStaticMesh* Static(const FString& Folder, const FString& Name, UMaterialInterface* Mat) const
    {
        const FString Asset = TEXT("SM_") + Name;
        const FString Path = Folder / Asset;
        if (FPackageName::DoesPackageExist(Path)) return nullptr;
        auto* Package = CreatePackage(*Path);
        auto* Model = NewObject<UStaticMesh>(Package, *Asset, RF_Public | RF_Standalone | RF_Transactional);
        Model->GetStaticMaterials().Emplace(Mat, TEXT("Finish"), TEXT("Finish"));
        FMeshDescription Description;
        FStaticMeshAttributes Attributes(Description);
        Attributes.Register();
        auto Position = Attributes.GetVertexPositions();
        auto Normal = Attributes.GetVertexInstanceNormals();
        auto UV = Attributes.GetVertexInstanceUVs();
        auto Color = Attributes.GetVertexInstanceColors();
        UV.SetNumChannels(1);
        auto Group = Description.CreatePolygonGroup();
        Attributes.GetPolygonGroupMaterialSlotNames()[Group] = TEXT("Finish");
        TArray<FVertexID> Ids;
        Ids.Reserve(Points.Num());
        for (const auto& P : Points)
        {
            auto Id = Description.CreateVertex();
            Position[Id] = P.Position();
            Ids.Add(Id);
        }
        for (int32 I = 0; I < Indices.Num(); I += 3)
        {
            FVertexInstanceID Corners[3];
            for (int32 C = 0; C < 3; ++C)
            {
                const int32 J = Indices[I + C];
                const auto& P = Points[J];
                auto Id = Description.CreateVertexInstance(Ids[J]);
                Corners[C] = Id;
                Normal[Id] = P.Normal();
                UV.Set(Id, 0, FVector2f(P.U, P.V));
                Color[Id] = FVector4f(P.R, P.G, P.B, 1.f);
            }
            Description.CreateTriangle(Group, MakeArrayView(Corners));
        }
        UStaticMesh::FBuildMeshDescriptionsParams Options;
        Options.bCommitMeshDescription = true;
        Options.bBuildSimpleCollision = false;
        Options.bFastBuild = false;
        if (!Model->BuildFromMeshDescriptions({&Description}, Options)) return nullptr;
        FAssetRegistryModule::AssetCreated(Model);
        Model->MarkPackageDirty();
        return Model;
    }

    void Procedural(UProceduralMeshComponent* Component) const
    {
        TArray<FVector> Vertices, Normals;
        TArray<FVector2D> UV;
        TArray<FLinearColor> Colors;
        for (const auto& P : Points)
        {
            Vertices.Emplace(P.Position());
            Normals.Emplace(P.Normal());
            UV.Emplace(P.U, P.V);
            Colors.Add(P.Color());
        }
        Component->CreateMeshSection_LinearColor(0, Vertices, Indices, Normals, UV, Colors, {}, false, false);
    }
};

template<class Component> static Component* Attach(AActor* Actor)
{
    auto* Part = NewObject<Component>(Actor, NAME_None, RF_Transactional);
    Actor->SetRootComponent(Part);
    Actor->AddInstanceComponent(Part);
    Part->SetCollisionEnabled(ECollisionEnabled::NoCollision);
    Part->RegisterComponent();
    return Part;
}

static bool AddGroup(UWorld* World, const Object& Row, const Materials& Mats, const FString& MeshRoot)
{
    const FString Name = Row->GetStringField(TEXT("name"));
    const FString Surface = Row->GetStringField(TEXT("surface"));
    UMaterialInterface* Mat = Mats.FindRef(Mats.Contains(Name) ? Name : Surface);
    Mesh Geometry;
    if (!Mat || !Geometry.Load(Name)) return false;
    TArray<FTransform> Transforms;
    for (const auto& Pose : Row->GetArrayField(TEXT("poses")))
    {
        const auto& Data = Pose->AsArray();
        if (Data.Num() != 3) return false;
        const FVector Scale = Triple(Data[2]->AsArray());
        if (Scale.GetMin() <= 0) return false;
        Transforms.Emplace(FRotator(0, Data[1]->AsNumber(), 0), Triple(Data[0]->AsArray()), Scale);
    }
    if (Transforms.IsEmpty()) return false;
    const FString Label = TEXT("Cove_") + Name;
    if (Transforms.Num() == 1 || MeshRoot.IsEmpty())
    {
        for (int32 I = 0; I < Transforms.Num(); ++I)
        {
            auto* Actor = World->SpawnActor<AActor>();
            if (!Actor) return false;
            Actor->SetActorLabel(I == 0 ? Label : Label + FString::Printf(TEXT("_%04d"), I + 1));
            auto* Component = Attach<UProceduralMeshComponent>(Actor);
            Geometry.Procedural(Component);
            Component->SetMaterial(0, Mat);
            Actor->SetActorTransform(Transforms[I]);
        }
    }
    else
    {
        auto* Model = Geometry.Static(MeshRoot, Name, Mat);
        if (!Model) return false;
        auto* Actor = World->SpawnActor<AActor>();
        if (!Actor) return false;
        Actor->SetActorLabel(Label);
        auto* Component = Attach<UInstancedStaticMeshComponent>(Actor);
        Component->SetStaticMesh(Model);
        Component->SetMaterial(0, Mat);
        Component->AddInstances(Transforms, false, false, false);
        if (Component->GetInstanceCount() != Transforms.Num()) return false;
    }
    return true;
}
}
