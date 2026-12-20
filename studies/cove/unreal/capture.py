"""Build the Cove lighting rig and capture matched, clean plates inside UE."""

import json
import math
from pathlib import Path

import unreal as u
from finishes import prop

V = u.Vector
R = u.Rotator
ROOT = Path(u.Paths.convert_relative_path_to_full(u.Paths.project_dir()))
CM = 91.44
ACTORS = u.get_editor_subsystem(u.EditorActorSubsystem)
LEVEL = u.get_editor_subsystem(u.LevelEditorSubsystem)


def position(enu):
    east, up, north = enu
    return V(north * CM, east * CM, up * CM)


def spawn(cls, label, loc=None, rot=None):
    obj = ACTORS.spawn_actor_from_class(cls, loc or V(), rot or R())
    if not obj:
        raise RuntimeError(f"Failed to create {label}")
    obj.set_actor_label(label)
    return obj


def empty():
    # A project-specific, unsaved sandbox. Never overwrite a designer's level.
    if not LEVEL.new_level("/Game/Cove/Range"):
        raise RuntimeError("Start with an empty project or use the saved range")


def lights(mats):
    sky = spawn(u.StaticMeshActor, "Cloud panorama")
    shell = sky.static_mesh_component
    shell.set_mobility(u.ComponentMobility.MOVABLE)
    shell.set_static_mesh(u.load_asset("/Engine/BasicShapes/Sphere.Sphere"))
    sky.set_actor_scale3d(V(2000, 2000, 2000))
    shell.set_material(0, mats["sky"])
    shell.set_cast_shadow(False)
    sky.set_actor_enable_collision(False)
    sun = spawn(
        u.DirectionalLight,
        "Coastal sun",
        V(0, 0, 16000),
        u.MathLibrary.find_look_at_rotation(V(), V(0.34, 0.58, -0.74)),
    )
    lamp = sun.get_component_by_class(u.DirectionalLightComponent)
    lamp.set_mobility(u.ComponentMobility.MOVABLE)
    lamp.set_intensity(3.75)
    lamp.set_light_color(u.LinearColor(1, 0.935, 0.822, 1))
    prop(
        lamp,
        dynamic_shadow_distance_movable_light=20000.0,
        dynamic_shadow_cascades=4,
        light_source_angle=1.25,
    )
    fog = spawn(u.ExponentialHeightFog, "Coastal air", V(0, 0, -800))
    haze = fog.get_component_by_class(u.ExponentialHeightFogComponent)
    haze.set_fog_density(0.017)
    haze.set_fog_cutoff_distance(0)
    haze.set_fog_height_falloff(0.045)
    haze.set_fog_inscattering_color(u.LinearColor(0.46, 0.58, 0.69, 1))
    return sky, lamp, haze


def view(pose, width=1280, height=720):
    location = position(pose["eye"])
    rotation = u.MathLibrary.find_look_at_rotation(location, position(pose["aim"]))
    angle = math.degrees(
        2 * math.atan(width / height * math.tan(math.radians(pose["fov"]) / 2))
    )
    return location, rotation, angle


class Rig:
    def __init__(self, liquids, width=1920, height=1080):
        self.width, self.height = width, height
        self.frames = json.loads((ROOT / "frames.json").read_text())
        self.stills = json.loads((ROOT / "Details.json").read_text())
        self.world = u.get_editor_subsystem(u.UnrealEditorSubsystem).get_editor_world()
        self.camera = spawn(u.SceneCapture2D, "Drive • Follow")
        self.rt = u.RenderingLibrary.create_render_target2d(
            self.world, width, height, u.TextureRenderTargetFormat.RTF_RGBA8
        )
        self.sensor = self.camera.get_component_by_class(u.SceneCaptureComponent2D)
        prop(
            self.sensor,
            capture_every_frame=False,
            capture_on_movement=False,
            always_persist_rendering_state=True,
            texture_target=self.rt,
            capture_source=u.SceneCaptureSource.SCS_FINAL_COLOR_LDR,
        )
        self.settings(0.62)
        self.water = [mesh.create_dynamic_material_instance(0) for mesh in liquids]
        self.aim(self.frames[0])

    def settings(self, bias):
        pp = u.PostProcessSettings()
        for key, value in dict(
            auto_exposure_method=u.AutoExposureMethod.AEM_MANUAL,
            auto_exposure_apply_physical_camera_exposure=False,
            auto_exposure_bias=bias,
            color_saturation=u.Vector4(1, 1, 1, 0.89),
            color_contrast=u.Vector4(1, 1, 1, 0.93),
            motion_blur_amount=0.0,
            bloom_intensity=0.0,
            vignette_intensity=0.11,
            ambient_occlusion_intensity=0.7,
        ).items():
            prop(pp, **{"override_" + key: True, key: value})
        prop(self.sensor, post_process_settings=pp)

    def aim(self, pose):
        loc, angle, fov = view(pose, self.width, self.height)
        self.camera.set_actor_location_and_rotation(loc, angle, False, True)
        prop(self.sensor, fov_angle=fov)

    def render(self, out, keys, warmup=1):
        out = Path(out)
        out.mkdir(exist_ok=True, parents=True)
        for k in keys:
            still = isinstance(k, str)
            self.aim(self.stills[k] if still else self.frames[k])
            for mid in self.water:
                mid.set_scalar_parameter_value("ShotTime", 0 if still else k / 24)
            yield
            for _ in range(warmup + 1):
                self.sensor.capture_scene()
                yield
            name = k if still else f"frame{k:04d}"
            u.RenderingLibrary.export_render_target(
                self.world, self.rt, str(out), name + ".png"
            )
            dest = out / (name + ".png")
            if not dest.is_file() or dest.stat().st_size < 1500:
                raise RuntimeError("Bad capture " + str(dest))
            u.log("Cove capture " + name)
            yield


def save_views(rig):
    """Place permanent cameras for piloting the range in the editor."""
    views = {
        "Address": rig.frames[0],
        "Flight": rig.frames[94],
        "Landing": rig.frames[180],
    }
    views.update({k.capitalize(): pose for k, pose in rig.stills.items()})
    for name, pose in views.items():
        loc, rot, fov = view(pose)
        actor = spawn(u.CameraActor, "View • " + name, loc, rot)
        prop(
            actor.get_component_by_class(u.CameraComponent),
            field_of_view=fov,
            aspect_ratio=16 / 9,
            constrain_aspect_ratio=True,
            post_process_settings=rig.sensor.get_editor_property(
                "post_process_settings"
            ),
            post_process_blend_weight=1.0,
        )
    loc, rot, _ = view(views["Address"])
    u.get_editor_subsystem(u.UnrealEditorSubsystem).set_level_viewport_camera_info(
        loc, rot
    )
