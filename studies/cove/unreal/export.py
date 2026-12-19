"""Write a portable Dimple range and drive for the Unreal USD Stage Editor."""

import shutil
from collections import Counter
from pathlib import Path

import numpy as np
from pxr import Gf, Sdf, Tf, Usd, UsdGeom, UsdLux, UsdShade, UsdUtils, Vt

CM = 91.44
FPS = 24
STRIKE = 36
# Swap north and height. Points and translation move from yards to centimetres.
AXES = np.eye(4)[[0, 2, 1, 3]]
T = Sdf.ValueTypeNames
PROJECT = Path(__file__).resolve().parent


def _position(xyz):
    return Gf.Vec3d(*(np.asarray(xyz, dtype=float)[[0, 2, 1]] * CM))


def _matrix(transform):
    m = AXES @ np.asarray(transform, dtype=float) @ AXES
    if not np.isfinite(m).all() or not np.allclose(m[3], [0, 0, 0, 1]):
        raise ValueError("Expected a finite affine transform")
    m[:3, 3] *= CM
    return Gf.Matrix4d(m.T.tolist())  # Gf uses row vectors.


def _linear(rgb):
    a = np.asarray(rgb, dtype=np.float32).clip(0, 1)
    return np.where(a <= 0.04045, a / 12.92, ((a + 0.055) / 1.055) ** 2.4)


def _shader(stage, path, shader_id):
    shader = UsdShade.Shader.Define(stage, path)
    shader.CreateIdAttr(shader_id)
    return shader


def _material(stage, path, slug):
    material = UsdShade.Material.Define(stage, path)
    surface = _shader(stage, path + "/Surface", "UsdPreviewSurface")
    material.CreateSurfaceOutput().ConnectToSource(
        surface.CreateOutput("surface", T.Token)
    )
    liquid = slug in ("water", "ocean")
    surface.CreateInput("roughness", T.Float).Set(0.27 if liquid else 0.82)
    if liquid:
        # Dielectric specular reflectance at normal incidence, using water's IOR.
        surface.CreateInput("ior", T.Float).Set(1.333)
        surface.CreateInput("useSpecularWorkflow", T.Int).Set(1)
        surface.CreateInput("specularColor", T.Color3f).Set((0.0204, 0.0204, 0.0204))
    if slug == "tracer":
        surface.CreateInput("diffuseColor", T.Color3f).Set((0, 0, 0))
        rgb = _linear(np.array([255, 81, 46]) / 255)
        surface.CreateInput("emissiveColor", T.Color3f).Set(Gf.Vec3f(*map(float, rgb)))
        return material
    diffuse = surface.CreateInput("diffuseColor", T.Color3f)
    if slug == "ground":
        reader = _shader(stage, path + "/UV", "UsdPrimvarReader_float2")
        reader.CreateInput("varname", T.String).Set("st")
        tex = _shader(stage, path + "/Turf", "UsdUVTexture")
        tex.CreateInput("file", T.Asset).Set(Sdf.AssetPath("./Ground.jpg"))
        tex.CreateInput("sourceColorSpace", T.Token).Set("sRGB")
        for axis in ("S", "T"):
            tex.CreateInput("wrap" + axis, T.Token).Set("clamp")
        tex.CreateInput("st", T.Float2).ConnectToSource(
            reader.CreateOutput("result", T.Float2)
        )
        diffuse.ConnectToSource(tex.CreateOutput("rgb", T.Float3))
    else:
        reader = _shader(stage, path + "/Color", "UsdPrimvarReader_float3")
        reader.CreateInput("varname", T.String).Set("displayColor")
        diffuse.ConnectToSource(reader.CreateOutput("result", T.Float3))
    return material


def _ground_patches(vertices, triangles):
    """Partition the complete range at triangle granularity, using the design anchors."""
    from course import MODEL, SAND, cuts

    a, b, c = vertices[triangles].transpose(1, 0, 2)
    # Compute area-weighted normals once, before duplicating boundary vertices.
    normals = np.zeros_like(vertices, dtype=np.float32)
    cross = np.cross(b - a, c - a)
    for corner in triangles.T:
        np.add.at(normals, corner, cross)
    lengths = np.linalg.norm(normals, axis=1)
    if np.any(lengths <= 1e-12):
        raise ValueError("Ground has an unreferenced vertex or undefined normal")
    normals /= lengths[:, None]
    x, _, z = ((a + b + c) / 3).T
    green, sand, fairway, _ = cuts(x, z)
    names = ["Rough", "Fairway", "Tee"]
    labels = (fairway < 0).astype(np.int32)
    labels[(np.abs(x) <= 2.4) & (np.abs(z + 0.65) <= 2.93)] = 2

    # Each field is a union of disconnected regions. Only classify samples
    # within that field by their nearest surveyed centre. Sand owns the lip.
    greens = [(p["x"], p["z"]) for p in MODEL["spots"]]
    for kind, mask, centers in [
        ("Green", green < 0.63, greens),
        ("Sand", sand < 0, [(x, z) for x, z, *_ in SAND]),
    ]:
        u, v = x[mask], z[mask]
        distance = [(u - cx) ** 2 + (v - cz) ** 2 for cx, cz in centers]
        labels[mask] = len(names) + np.argmin(distance, axis=0)
        names.extend(f"{kind}_{i + 1:02d}" for i in range(len(centers)))

    for i, name in enumerate(names):
        selected = triangles[labels == i]
        if not len(selected):
            raise ValueError(f"No terrain triangles in {name}")
        source, local = np.unique(selected.ravel(), return_inverse=True)
        yield name, source, local.reshape(-1, 3), normals[source]


def _part(stage, path, slug, arrays):
    vertices, triangles, colors = map(np.asarray, arrays)
    if (
        vertices.ndim != 2
        or vertices.shape[1] != 3
        or colors.shape != vertices.shape
        or triangles.ndim != 2
        or triangles.shape[1] != 3
        or not len(triangles)
        or not np.issubdtype(triangles.dtype, np.integer)
        or triangles.min() < 0
        or triangles.max() >= len(vertices)
        or not np.isfinite(vertices).all()
        or not np.isfinite(colors).all()
    ):
        raise ValueError(f"Invalid mesh arrays for {slug}")
    if (
        slug == "ground"
        and np.allclose(vertices[:, [0, 2]].min(0), [-100, -20])
        and np.allclose(vertices[:, [0, 2]].max(0), [100, 340])
    ):
        UsdGeom.Xform.Define(stage, path)
        names = []
        for name, source, local, normals in _ground_patches(vertices, triangles):
            _geometry(
                stage, path + "/" + name, slug, vertices[source], local, None, normals
            )
            names.append(name)
        return names
    _geometry(stage, path, slug, vertices, triangles, colors)
    return []


def _geometry(stage, path, slug, vertices, triangles, colors, normals=None):
    UsdGeom.Xform.Define(stage, path)
    mesh = UsdGeom.Mesh.Define(stage, path + "/Geometry")
    if normals is not None:
        mesh.CreateNormalsAttr(
            Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(normals[:, [0, 2, 1]]))
        )
        mesh.SetNormalsInterpolation(UsdGeom.Tokens.vertex)
    points = np.ascontiguousarray(vertices[:, [0, 2, 1]] * CM, dtype=np.float32)
    mesh.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(points))
    mesh.CreateExtentAttr(
        Vt.Vec3fArray.FromNumpy(np.array([points.min(0), points.max(0)]))
    )
    # Axis swap reverses handedness. Reverse each face to preserve outward normals.
    indices = np.ascontiguousarray(triangles[:, [0, 2, 1]], dtype=np.int32)
    mesh.CreateFaceVertexIndicesAttr(Vt.IntArray.FromNumpy(indices.ravel()))
    mesh.CreateFaceVertexCountsAttr(
        Vt.IntArray.FromNumpy(np.full(len(indices), 3, np.int32))
    )
    mesh.CreateSubdivisionSchemeAttr(UsdGeom.Tokens.none)
    mesh.CreateDoubleSidedAttr(True)
    if slug == "ground":
        uv = np.column_stack(
            ((vertices[:, 0] + 100) / 200, (vertices[:, 2] + 20) / 360)
        )
        primvar = UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
            "st", T.TexCoord2fArray, "vertex"
        )
        primvar.Set(Vt.Vec2fArray.FromNumpy(uv.astype(np.float32)))
    else:
        mesh.CreateDisplayColorPrimvar("vertex").Set(
            Vt.Vec3fArray.FromNumpy(_linear(colors))
        )
    material = _material(stage, path + "/Finish", slug)
    UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(material)


def _lighting(stage):
    # Dome longitudes run right to left in OpenEXR. Map local (-x,y,z) to (x,z,y).
    dome = UsdLux.DomeLight.Define(stage, "/Cove/Sky")
    dome.CreateTextureFileAttr(Sdf.AssetPath("./Sky.jpg"))
    dome.CreateTextureFormatAttr(UsdLux.Tokens.latlong)
    dome.AddTransformOp().Set(
        Gf.Matrix4d(-1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1)
    )
    sun = UsdLux.DistantLight.Define(stage, "/Cove/Sun")
    sun.CreateIntensityAttr(50000)
    sun.CreateAngleAttr(1.0)
    source = _position([-0.58, 0.74, -0.34]).GetNormalized()
    sun.AddTransformOp().Set(
        Gf.Matrix4d().SetRotate(Gf.Rotation(Gf.Vec3d.ZAxis(), source))
    )


def _tracer(stage, frames):
    # Independent rigid tube sections keep the trace visible without curve or
    # changing-topology support. Each section switches on at its arrival frame.
    root = "/Cove/Drive/Trace"
    UsdGeom.Xform.Define(stage, root)
    finish = _material(stage, root + "/Orange", "tracer")
    a = np.arange(8) * (np.pi / 4)
    ring = 0.019 * CM * np.column_stack((np.cos(a), np.sin(a), np.zeros(8)))
    faces = [(j, (j + 1) % 8, (j + 1) % 8 + 8, j + 8) for j in range(8)]
    for i in range(STRIKE, len(frames)):
        start, end = (_position(frames[j]["ball"]) for j in (i - 1, i))
        if (end - start).GetLength() < 0.001:
            continue
        rotate = Gf.Rotation(Gf.Vec3d.ZAxis(), (end - start).GetNormalized())
        offsets = ring @ np.array(Gf.Matrix3d(rotate))
        points = np.vstack((offsets + np.array(start), offsets + np.array(end))).astype(
            np.float32
        )
        mesh = UsdGeom.Mesh.Define(stage, f"{root}/Segment_{i:04d}")
        mesh.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(points))
        mesh.CreateExtentAttr(
            Vt.Vec3fArray.FromNumpy(np.array([points.min(0), points.max(0)]))
        )
        mesh.CreateFaceVertexCountsAttr([4] * len(faces))
        mesh.CreateFaceVertexIndicesAttr([index for face in faces for index in face])
        mesh.CreateSubdivisionSchemeAttr(UsdGeom.Tokens.none)
        UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(finish)
        visibility = mesh.CreateVisibilityAttr(UsdGeom.Tokens.invisible)
        visibility.Set(UsdGeom.Tokens.invisible, 0)
        visibility.Set(UsdGeom.Tokens.inherited, i)


def _camera(stage, path, poses):
    camera = UsdGeom.Camera.Define(stage, path)
    camera.CreateHorizontalApertureAttr(36)
    camera.CreateVerticalApertureAttr(20.25)
    camera.CreateClippingRangeAttr((1.0, 200000.0))
    position = camera.AddTransformOp()
    focal = camera.CreateFocalLengthAttr()
    for i, frame in poses:
        eye, aim = (_position(frame[k]) for k in ("eye", "aim"))
        fov = float(frame["fov"])
        if (
            not np.isfinite([eye, aim]).all()
            or not 0 < fov < 180
            or Gf.Cross(aim - eye, Gf.Vec3d.ZAxis()).GetLength() < 1e-8
        ):
            raise ValueError(f"Invalid camera at {path}, frame {i}")
        view = Gf.Matrix4d().SetLookAt(eye, aim, Gf.Vec3d.ZAxis())
        position.Set(view.GetInverse(), i)
        focal.Set(float(10.125 / np.tan(np.radians(fov) / 2)), i)


def _animate(stage, frames, views):
    UsdGeom.Xform.Define(stage, "/Cove/Drive")
    _camera(stage, "/Cove/Drive/Follow", enumerate(frames))
    if views:
        UsdGeom.Xform.Define(stage, "/Cove/Inspect")
        for name, pose in views.items():
            _camera(stage, "/Cove/Inspect/" + name, [(Usd.TimeCode.Default(), pose)])
    ball = UsdGeom.Xform.Define(stage, "/Cove/Drive/Ball")
    ball.GetPrim().GetReferences().AddReference("./Components.usdc", "/Parts/ball")
    move = ball.AddTranslateOp()
    for i, frame in enumerate(frames):
        centre = _position(frame["ball"])
        if not np.isfinite(centre).all():
            raise ValueError(f"Invalid ball at frame {i}")
        move.Set(centre, i)
    _tracer(stage, frames)


def _stage(path, root):
    stage = Usd.Stage.CreateNew(str(path))
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.SetStageMetersPerUnit(stage, 0.01)
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, root).GetPrim())
    return stage


def _verify(path, frames, placed, views):
    stage = Usd.Stage.Open(str(path))
    _, _, missing = UsdUtils.ComputeAllDependencies(str(path))
    if (
        missing
        or UsdGeom.GetStageUpAxis(stage) != "Z"
        or UsdGeom.GetStageMetersPerUnit(stage) != 0.01
        or stage.GetTimeCodesPerSecond() != FPS
        or stage.GetEndTimeCode() != len(frames) - 1
    ):
        raise ValueError(f"Invalid stage scale, timing or dependencies: {missing}")
    for name in placed + ["/Cove/Drive/Ball"]:
        mesh = UsdGeom.Mesh.Get(stage, name + "/Geometry")
        if not mesh or not mesh.GetPointsAttr().HasAuthoredValue():
            raise ValueError(f"Missing component at {name}")
    for name, pose in views.items():
        camera = UsdGeom.Camera.Get(stage, "/Cove/Inspect/" + name)
        _check_camera(camera.GetCamera(Usd.TimeCode.Default()), pose, name)
    camera = UsdGeom.Camera.Get(stage, "/Cove/Drive/Follow")
    ball = UsdGeom.Xform.Get(stage, "/Cove/Drive/Ball")
    for i, frame in enumerate(frames):
        _check_camera(camera.GetCamera(i), frame, i)
        centre = ball.GetLocalTransformation(i).ExtractTranslation()
        if not Gf.IsClose(centre, _position(frame["ball"]), 1e-5):
            raise ValueError(f"Ball mismatch at frame {i}")


def _check_camera(view, frame, name):
    eye = _position(frame["eye"])
    axis = view.transform.TransformDir(-Gf.Vec3d.ZAxis())
    if (
        not Gf.IsClose(eye, view.transform.ExtractTranslation(), 1e-5)
        or not Gf.IsClose(axis, (_position(frame["aim"]) - eye).GetNormalized(), 1e-6)
        or abs(view.verticalFieldOfView - frame["fov"]) > 1e-4
    ):
        raise ValueError(f"Camera mismatch at {name}")


def export(directory, meshes, instances, frames, sky_path, ground_path, *, views=None):
    """Write a portable folder and return the checked root USD path."""
    out = Path(directory).resolve()
    if not len(frames) or not {"ball", "ground"} <= meshes.keys():
        raise ValueError("A drive, ball mesh and ground mesh are required")
    names = {slug: Tf.MakeValidIdentifier(slug) for slug in meshes}
    if len(set(names.values())) != len(names):
        raise ValueError("Mesh names collide after USD identifier conversion")
    cameras = {Tf.MakeValidIdentifier(k): v for k, v in (views or {}).items()}
    if views and len(cameras) != len(views):
        raise ValueError("Camera names collide after USD identifier conversion")
    (out / "Content").mkdir(parents=True, exist_ok=True)
    (out / "Config").mkdir(exist_ok=True)
    for item in ("Cove.uproject", "README.md", "Config/DefaultEngine.ini"):
        if (PROJECT / item) != (out / item):
            shutil.copyfile(PROJECT / item, out / item)
    for src, dest in ((sky_path, "Sky.jpg"), (ground_path, "Ground.jpg")):
        if Path(src).resolve() != out / dest:
            shutil.copyfile(src, out / dest)

    parts = _stage(out / "Components.usdc", "/Parts")
    patches = {}
    for slug, data in meshes.items():
        patches[slug] = _part(parts, "/Parts/" + names[slug], slug, data)
    parts.GetRootLayer().Save()
    del parts

    path = out / "Cove.usda"
    scene = _stage(path, "/Cove")
    scene.SetTimeCodesPerSecond(FPS)
    scene.SetFramesPerSecond(FPS)
    scene.SetStartTimeCode(0)
    scene.SetEndTimeCode(len(frames) - 1)
    UsdGeom.Xform.Define(scene, "/Cove/Course")
    placed, counts = [], Counter()
    for slug, transform in instances:
        if slug == "ball":
            continue
        counts[slug] += 1
        name = f"/Cove/Course/{names[slug]}_{counts[slug]:04d}"
        obj = UsdGeom.Xform.Define(scene, name)
        obj.GetPrim().GetReferences().AddReference(
            "./Components.usdc", "/Parts/" + names[slug]
        )
        obj.GetPrim().SetInstanceable(not patches[slug])
        obj.AddTransformOp().Set(_matrix(transform))
        if patches[slug]:
            placed.extend(name + "/" + piece for piece in patches[slug])
        else:
            placed.append(name)
    _lighting(scene)
    _animate(scene, frames, cameras)
    scene.GetRootLayer().Save()
    del scene
    _verify(path, frames, placed, cameras)
    return path
