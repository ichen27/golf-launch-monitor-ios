"""Write the portable gallery to stdout with both views embedded for offline use."""

import base64
import json
from pathlib import Path

root = Path(__file__).parent
images = {
    p.name: "data:image/jpeg;base64," + base64.b64encode(p.read_bytes()).decode()
    for p in sorted((root / "views").glob("*.jpg"))
}
if len(images) != 30:
    raise ValueError("Expected two views each of 15 assets")
print(
    (root / "index.html")
    .read_text()
    .replace("const images = {};", f"const images = {json.dumps(images)};")
)
