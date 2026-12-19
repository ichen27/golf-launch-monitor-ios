"""Capture the rolling Dimple v6 WebGL practice scene from an installed release."""

import argparse
import functools
import hashlib
import math
import sys
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from cove_camera import STILLS, YARD, height, write_tracks

HTML = b"""<!doctype html><style>html,body {margin:0;overflow:hidden} canvas {display:block}</style>
<canvas id="game" width="1280" height="720"></canvas><script src="/range.loader.js"></script>
<script>
const canvas=document.getElementById('game');
window.ready=createUnityInstance(canvas,{
 dataUrl:'/range.data',frameworkUrl:'/range.framework.js',codeUrl:'/range.wasm',
 companyName:'Arc Lab',productName:'Dimple range',productVersion:'1',
 devicePixelRatio:1,showBanner:(msg,kind)=>{ if(kind==='error') throw Error(msg) }
}, ()=>{});
window.go = async camera => {
 const instance = await window.ready;
 let pin;
 canvas.addEventListener('arc-pin-view',event=>pin=event.detail,{once:true});
 instance.SendMessage('ArcReplay','ShowCourse',JSON.stringify(camera));
 for(let i=0;i<3;i++) await new Promise(requestAnimationFrame);
 if(!pin || Math.abs(pin.pitch-camera.pitch)>0.002) throw Error('Unexpected camera');
 if(canvas.width!==1280||canvas.height!==720) throw Error('Unexpected canvas dimensions');
 return pin;
}
</script>"""


class Player(SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/":
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(HTML)
        elif self.path in {
            "/range.loader.js",
            "/range.data",
            "/range.framework.js",
            "/range.wasm",
        }:
            super().do_GET()
        else:
            self.send_error(404)

    def log_message(self, *args):
        return


def camera_ground(x, z):
    # Match the native half-yard mesh diagonal used by LinksTerrain.CameraGround.
    left, top = math.floor(x * 2) / 2, math.ceil(z * 2) / 2
    u, v = 2 * (x - left), 2 * (top - z)
    a = height(left + 0.5, top)
    b = height(left, top - 0.5)
    if u + v <= 1:
        return (1 - u - v) * height(left, top) + u * a + v * b
    return (u + v - 1) * height(left + 0.5, top - 0.5) + (1 - v) * a + (1 - u) * b


def course(pose):
    x, y, z = pose["eye"]
    dx, dy, dz = [a - b for a, b in zip(pose["aim"], pose["eye"])]
    h = (y - max(-9, camera_ground(x, z))) * YARD
    if h < 1.7:
        raise ValueError("ShowCourse requires 1.7 metres camera clearance")
    return dict(
        map="range",
        hole=1,
        east=(100 + x) * YARD,
        south=(340 - z) * YARD,
        height=h,
        yaw=math.degrees(math.atan2(dx, dz)),
        pitch=math.degrees(math.atan2(dy, math.hypot(dx, dz))),
        fov=pose["fov"],
    )


def verify_release(root):
    manifest = (root / "SHA256SUMS.txt").read_bytes()
    expected = "9926f6d1dca92d2328f2d2024132f975b344c82bf94900c26b1e6026e7f68b36"
    if hashlib.sha256(manifest).hexdigest() != expected:
        raise ValueError("Expected Dimple arc-replay-v6 release checksums")
    for line in manifest.decode().splitlines():
        digest, relative = line.split(maxsplit=1)
        with (root / relative).open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise ValueError(f"Bad checksum for {relative}")


def capture(root, folder, still_only):
    from playwright.sync_api import sync_playwright

    verify_release(root)
    frames, views = write_tracks(folder)
    work = list(zip(STILLS, views))
    if not still_only:
        work.extend((f"{i:04d}", p) for i, p in enumerate(frames))
    handler = functools.partial(Player, directory=str(root / "Build"))
    with (
        ThreadingHTTPServer(("127.0.0.1", 0), handler) as server,
        sync_playwright() as pw,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        chrome = pw.chromium.launch(
            channel="chrome",
            headless=False,
            args=[
                "--disable-renderer-backgrounding",
                "--disable-background-timer-throttling",
                "--disable-backgrounding-occluded-windows",
                "--no-first-run",
            ],
        )
        try:
            tab = chrome.new_page(
                viewport={"width": 1280, "height": 720}, device_scale_factor=1
            )
            tab.on("pageerror", lambda err: print(err, file=sys.stderr))
            tab.goto(f"http://127.0.0.1:{server.server_port}/")
            tab.wait_for_function("window.go !== undefined", timeout=90000)
            tab.evaluate("window.go", course(frames[0]))
            tab.wait_for_timeout(1000)
            for i, (name, pose) in enumerate(work):
                pin = tab.evaluate("window.go", course(pose))
                if i < 4 or i % 24 == 4:
                    print(name, pin, flush=True)
                tab.screenshot(path=folder / (name + ".jpg"), type="jpeg", quality=98)
        finally:
            chrome.close()
            server.shutdown()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--stills", action="store_true")
    args = parser.parse_args()
    capture(args.release, args.out, args.stills)
