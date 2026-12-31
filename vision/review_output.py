"""Publish a private review only after every layer and receipt has been written."""

from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory


@contextmanager
def review_output(destination: Path):
    """Keep relative USD references valid by staging beside the final path."""
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(destination)
    with TemporaryDirectory(prefix=".review-", dir=destination.parent) as staging:
        folder = Path(staging)
        yield folder
        if destination.exists() or destination.is_symlink():
            raise FileExistsError(destination)
        folder.rename(destination)
