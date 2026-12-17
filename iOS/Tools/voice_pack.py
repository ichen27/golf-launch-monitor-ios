"""Build an offline Dimple prompt list or inspect a private set of MP3s.

Running this script never sends speech requests. With no flags it prints the
JSON vocabulary keyed by the exact filename stem used by the phone. Pass a
directory to report missing phrases and check available clips using ffprobe.
"""

import argparse
import hashlib
import json
import subprocess
from pathlib import Path

SMALL = "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split()
TENS = "zero ten twenty thirty forty fifty sixty seventy eighty ninety".split()


def words(n):
    """Golf yardages use 'one oh five', 'one fifty-four' and 'two hundred'."""
    if n < 20:
        return SMALL[n]
    if n < 100:
        return TENS[n // 10] + ("-" + SMALL[n % 10] if n % 10 else "")
    hundred, remainder = divmod(n, 100)
    if not remainder:
        return SMALL[hundred] + " hundred"
    return SMALL[hundred] + (" oh " if remainder < 10 else " ") + words(remainder)


def prompts():
    clubs = {
        "driver": "Driver",
        "pw": "Pitching wedge",
        "gw": "Gap wedge",
        "sw": "Sand wedge",
        "lw": "Lob wedge",
    }
    for key, name in (("i", "iron"), ("h", "hybrid"), ("w", "wood")):
        for n in range(3 if key == "w" else 2, 10):
            clubs[f"{n}{key}"] = f"{words(n).capitalize()} {name}"
    for n in range(44, 65, 2):
        clubs[f"{n}deg"] = f"{words(n).capitalize()} degree wedge"
    phrases = {f"club.{key}": text + "." for key, text in clubs.items()}
    phrases.update(
        {
            "state.ready": "Ready.",
            "state.no_read": "No read. Try again.",
            "state.launch_only": "Launch saved. Carry unavailable.",
            "state.no_ball": "Place a ball in the zone.",
            "state.aim": "Check your aim line.",
            "state.moved": "Camera moved. Check your setup.",
            "state.paused": "Paused.",
            "state.error": "Recording stopped. Check setup.",
            "state.foam": "Foam ball. Distances are simulated.",
            "state.clarify": "Which club?",
            "state.unsupported": "That club is unavailable.",
            "state.short": "Under one yard of carry.",
        }
    )
    for n in range(1, 401):
        phrases[f"carry.{n:03d}"] = f"{words(n).capitalize()} carry."
    for n in range(1, 101):
        unit = "yard" if n == 1 else "yards"
        for side in ("left", "right"):
            phrases[f"{side}.{n:03d}"] = f"{words(n).capitalize()} {unit} {side}."
    return phrases


def inspect(folder):
    if not folder.is_dir():
        raise ValueError("Expected a directory of private prompt recordings")
    available = {}
    missing = {}
    vocabulary = prompts()
    for key, text in vocabulary.items():
        clip = folder / f"{key}.mp3"
        if not clip.is_file():
            missing[key] = text
            continue
        data = json.loads(
            subprocess.check_output(
                [
                    "ffprobe",
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "file",
                    "-show_entries",
                    "stream=codec_name,sample_rate,duration",
                    "-of",
                    "json",
                    str(clip.resolve()),
                ]
            )
        )
        (track,) = data["streams"]
        if (
            track["codec_name"] != "mp3"
            or int(track["sample_rate"]) != 44100
            or not 0.2 < float(track["duration"]) < 5
        ):
            raise ValueError(f"Unexpected audio in {clip.name}")
        available[key] = {
            "text": text,
            "seconds": round(float(track["duration"]), 3),
            "sha256": hashlib.sha256(clip.read_bytes()).hexdigest(),
        }
    return {
        "ready": len(available),
        "missing_characters": sum(map(len, missing.values())),
        "missing": missing,
        "unexpected": sorted(
            p.name for p in folder.glob("*.mp3") if p.stem not in vocabulary
        ),
        "clips": available,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, nargs="?")
    args = parser.parse_args()
    print(json.dumps(inspect(args.folder) if args.folder else prompts(), indent=2))
