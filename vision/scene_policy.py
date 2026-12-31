"""Shared retirement notice for archived synthetic environments and their models."""

from typing import NoReturn


def deprecated(name: str) -> NoReturn:
    raise ValueError(
        f"Deprecated environment or model: {name}. "
        "Use the verified coupled-7i-1 release. See docs/ENVIRONMENTS.md."
    )
