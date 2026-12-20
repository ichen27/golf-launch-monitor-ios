"""Validate the library and build the portable, offline Dimple gallery."""

import argparse
import base64
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
ASSETS = ROOT.parents[1] / "Unity/Assets"
KIT = Path("CoastalKit")
PREFABS = KIT / "Generated/Prefabs"
DATA = ROOT / "catalog.js"
SCRIPT = '<script src="catalog.js"></script>'
SOURCE_REF = 'const sourceRef = "main";'
GUID = re.compile(r"\bguid: ([0-9a-f]{32})")


def member(base, relative):
    path = (base / relative).resolve()
    if not path.is_relative_to(base) or not path.is_file():
        raise ValueError(f"Missing or invalid library file: {relative}")
    return path


def unity_index(assets):
    paths = {}
    for meta in (assets / KIT).rglob("*.meta"):
        guid = GUID.search(meta.read_text()).group(1)
        if guid in paths:
            raise ValueError(f"Duplicate Unity GUID in {meta.name}")
        paths[guid] = meta.with_suffix("").relative_to(assets).as_posix()
    return paths


def dependencies(source, assets, paths):
    """Follow serialized prefab, mesh, material and shader references in the kit."""
    found = set()
    pending = [source]
    while pending:
        item = pending.pop()
        if item in found:
            continue
        found.add(item)
        file = member(assets, item)
        if file.suffix not in {".prefab", ".mat", ".asset"}:
            continue
        for guid in GUID.findall(file.read_text()):
            if guid in {
                "0" * 32,
                "0000000000000000e000000000000000",
                "0000000000000000f000000000000000",
            }:
                continue  # Unity built-ins
            if guid not in paths:
                raise ValueError(f"{item} references missing kit asset {guid}")
            pending.append(paths[guid])
    return sorted(found - {source})


def build(spec, assets=ASSETS, root=ROOT):
    paths = unity_index(assets)
    library = (assets / KIT / "Generated/Coastal Library.asset").read_text()
    assigned = set(GUID.findall(library))
    actual = {p.stem for p in (assets / PREFABS).glob("*.prefab")}
    listed = {entry["name"] for entry in spec["prefabs"]}
    if actual != listed:
        raise ValueError(f"Prefab catalog mismatch: {sorted(actual ^ listed)}")
    entries = []
    for kind, items in [("Prefab", spec["prefabs"]), ("Component", spec["components"])]:
        for item in items:
            name = item["name"]
            if not all(
                item[key].strip() for key in ("name", "category", "description", "use")
            ):
                raise ValueError(f"Incomplete entry: {name}")
            if any(e["name"].casefold() == name.casefold() for e in entries):
                raise ValueError(f"Duplicate entry: {name}")
            entry = dict(item, kind=kind)
            if kind == "Prefab":
                source = (PREFABS / f"{name}.prefab").as_posix()
                entry["source"] = source
                entry["views"] = [f"kit/views/{name}-{n}.jpg" for n in range(2)]
                if item.get("baseline"):
                    entry["previous"] = [
                        f"kit/views/previous/{name}-{n}.jpg" for n in range(2)
                    ]
                builder = entry.pop("builder")
                entry["related"] = [f"CoastalKit/Editor/{builder}.cs"]
                if builder == "Trees":
                    entry["related"].append("CoastalKit/Editor/Foliage.cs")
                entry["dependencies"] = dependencies(source, assets, paths)
            for key in ("views", "previous") if "previous" in entry else ("views",):
                views = entry[key]
                if len(views) != 2 or len(set(views)) != 2:
                    raise ValueError(f"Two distinct {key} images required for {name}")
                for view in views:
                    member(root.parent, view)
            digest = hashlib.sha256()
            for path in [
                entry["source"],
                *entry["related"],
                *entry.get("dependencies", []),
            ]:
                for filename in (path, path + ".meta"):
                    digest.update(filename.encode())
                    digest.update(member(assets, filename).read_bytes())
            entry["revision"] = digest.hexdigest()[:12]
            entry["guid"] = GUID.search(
                (assets / (entry["source"] + ".meta")).read_text()
            ).group(1)
            if kind == "Prefab" and entry["guid"] not in assigned:
                raise ValueError(f"Unassigned prefab: {name}")
            entries.append(entry)
    # Cross-check the shared renderer contract as well as drag-and-drop assets.
    tracked = {path for item in entries for path in [item["source"], *item["related"]]}
    for source in ("CloseGrass.cs", "TurfSurface.cs"):
        if not any(e["source"] == source for e in entries):
            raise ValueError(f"Unlisted rendering component: {source}")
    for pattern in (
        "Tour/Links*.cs",
        "Tour/Links*.shader",
        "Tour/Links*.asset",
        "Resources/Links*.bytes",
    ):
        for path in assets.glob(pattern):
            relative = path.relative_to(assets).as_posix()
            if relative not in tracked:
                raise ValueError(f"Unlisted rendering component: {relative}")
    return entries


def script(entries):
    payload = json.dumps(entries, ensure_ascii=False, indent=2).replace("<", "\\u003c")
    return f"// Refresh with python3 examples/kit/pack.py --update\nconst pieces = {payload};\n"


def source_ref(value):
    if not re.fullmatch(r"[0-9a-f]{40}", value):
        raise argparse.ArgumentTypeError("Expected a full Git commit SHA")
    return value


def offline(entries, revision=None):
    html = (ROOT / "index.html").read_text()
    for marker in (SCRIPT, "const images = {};", SOURCE_REF):
        if html.count(marker) != 1:
            raise ValueError(f"Missing or duplicate gallery template marker: {marker}")
    if revision is not None:
        html = html.replace(SOURCE_REF, f'const sourceRef = "{source_ref(revision)}";')
    images = {}
    for entry in entries:
        for view in entry["views"] + entry.get("previous", []):
            if view in images:
                continue
            path = member(ROOT.parent, view)
            mime = "png" if path.suffix == ".png" else "jpeg"
            images[view] = (
                f"data:image/{mime};base64,"
                + base64.b64encode(path.read_bytes()).decode()
            )
    return html.replace(
        "const images = {};", f"const images = {json.dumps(images)};"
    ).replace(SCRIPT, "<script>" + script(entries) + "</script>")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--update", action="store_true", help="refresh the browser index")
    mode.add_argument(
        "--check", action="store_true", help="verify the checked-in browser index"
    )
    mode.add_argument(
        "--json", action="store_true", help="write a resolved inventory to stdout"
    )
    mode.add_argument(
        "--source-ref",
        type=source_ref,
        metavar="SHA",
        help="pin the offline gallery's source links and project ZIP to this commit",
    )
    args = parser.parse_args()
    entries = build(json.loads((ROOT / "catalog.json").read_text()))
    if args.update:
        DATA.write_text(script(entries))
    elif args.check:
        if DATA.read_text() != script(entries):
            sys.exit("Stale asset index. Run python3 examples/kit/pack.py --update")
        print(f"Verified {len(entries)} library entries")
    elif args.json:
        print(json.dumps(entries, ensure_ascii=False, indent=2))
    else:
        print(offline(entries, args.source_ref))


if __name__ == "__main__":
    main()
