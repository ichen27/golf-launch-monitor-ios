"""Run with -ExecutePythonScript on the dedicated, writable Cove project.

COVE_PASS=proof (default) writes six test views. COVE_PASS=drive captures
the full track and four detail cameras. Output goes to Saved/CoveFrames.
"""

import importlib
import os
import sys
import traceback
from pathlib import Path

import unreal as u

folder = Path(__file__).resolve().parent
sys.path[:0] = [str(folder), str(folder.parent)]
scene = importlib.import_module("capture")
finish = importlib.import_module("finishes")
native = importlib.import_module("native_geometry")
project = scene.ROOT
dest = project / "Saved" / "CoveFrames"


def assemble():
    """Use an existing native map, or build the verified geometry once."""
    fresh = not u.EditorAssetLibrary.does_asset_exist("/Game/Cove/Range")
    if fresh:
        if not (project / "CoveMeshes.zip").is_file():
            raise FileNotFoundError(
                "Prepare CoveMeshes.zip from Cove.usda before first launch"
            )
        scene.empty()
        yield
        materials = finish.build(project)
        scene.lights(materials)
        parts = []
        for actor in native.iter_build(
            project, materials, asset_root="/Game/CoveMeshes"
        ):
            parts.append(actor)
            yield
        if len(parts) != 33 or not u.EditorAssetLibrary.save_directory(
            "/Game/CoveMeshes", False, True
        ):
            raise RuntimeError("Native range assembly incomplete")
    else:
        world = u.get_editor_subsystem(u.UnrealEditorSubsystem).get_editor_world()
        if (
            world.get_path_name() != "/Game/Cove/Range.Range"
            and not scene.LEVEL.load_level("/Game/Cove/Range")
        ):
            raise RuntimeError("Could not open Range")
        parts = scene.ACTORS.get_all_level_actors()

    actors = {actor.get_actor_label(): actor for actor in parts}
    water = [
        actors["Cove_" + name].get_component_by_class(u.ProceduralMeshComponent)
        for name in ("water", "ocean")
    ]
    if not all(water):
        raise RuntimeError("Expected pond and ocean components")
    if fresh:
        # Keep transient render targets and time-varying materials out of the map.
        check = scene.Rig([])
        scene.save_views(check)
        scene.ACTORS.destroy_actor(check.camera)
        if not u.EditorAssetLibrary.save_directory("/Game/Cove", True, True):
            raise RuntimeError("Could not save materials")
        if not scene.LEVEL.save_current_level():
            raise RuntimeError("Could not save Range")
    rig = scene.Rig(water)
    for _ in range(60):
        yield
    keys = [0, 94] if mode == "proof" else list(range(264))
    yield from rig.render(dest, [*rig.stills, *keys])
    (dest / (mode + ".complete")).write_text(u.SystemLibrary.get_engine_version())


def render_tick(delta):
    try:
        next(iterator)
        return
    except StopIteration:
        u.log(f"Cove {mode} complete")
    except Exception:
        u.log_error(traceback.format_exc())
    u.unregister_slate_post_tick_callback(callback)
    u.EditorPythonScripting.set_keep_python_script_alive(False)


mode = os.getenv("COVE_PASS", "proof")
if mode not in ("proof", "drive"):
    raise ValueError("Choose proof or drive")
if not (project / "Cove.uproject").is_file():
    raise RuntimeError("Run only in the separate Cove project")
dest.mkdir(parents=True, exist_ok=True)
if any(dest.glob("*.png")) or any(dest.glob("*.complete")):
    raise FileExistsError("Move the previous output first")
iterator = assemble()
u.EditorPythonScripting.set_keep_python_script_alive(True)
callback = u.register_slate_post_tick_callback(render_tick)
