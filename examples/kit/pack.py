"""Write the portable gallery to stdout with both views embedded for offline use."""

import base64
import json
from pathlib import Path

root = Path(__file__).parent
views = root / "views"
originals = {
    f"previous/{name}-{angle}.jpg"
    for name in ("Shore Pine", "Wind Cypress", "Weeping Willow")
    for angle in range(2)
}
images = {
    p.relative_to(views).as_posix(): "data:image/jpeg;base64,"
    + base64.b64encode(p.read_bytes()).decode()
    for p in sorted(views.rglob("*.jpg"))
}
if len(images) != 30 + len(originals) or not originals.issubset(images):
    raise ValueError(
        "Expected two views each of 15 assets and both original views of each tree"
    )
print(
    (root / "index.html")
    .read_text()
    .replace("const images = {};", f"const images = {json.dumps(images)};")
)
