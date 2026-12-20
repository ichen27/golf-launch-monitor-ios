import { dist } from "./physics.js";

const clamp = (x, limit) => Math.max(-limit, Math.min(x, limit));

// The same transformed canvas rectangle drives the native render and hit
// testing. One finger moves the marker. Two move or magnify the map itself.
export function mapGestures(canvas, pick) {
  const pointers = new Map();
  let zoom = 1, dx = 0, dy = 0, group, multi = false;
  function apply() {
    const { width, height } = canvas.parentElement.getBoundingClientRect();
    dx = clamp(dx, width * (zoom - 1) / 2);
    dy = clamp(dy, height * (zoom - 1) / 2);
    canvas.style.transform = 'translate(' + dx + 'px,' + dy + 'px) scale(' + zoom + ')';
  }
  function reset() {
    pointers.clear();
    multi = false;
    zoom = 1;
    dx = dy = 0;
    canvas.style.transform = "";
  }
  function move(event) {
    if (!pointers.has(event.pointerId)) return;
    const x = event.clientX, y = event.clientY;
    pointers.set(event.pointerId, [x, y]);
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      const { left, top, width, height } = canvas.parentElement.getBoundingClientRect();
      const mx = (a[0] + b[0] - width) / 2 - left;
      const my = (a[1] + b[1] - height) / 2 - top;
      const separation = Math.max(1, dist(a, b));
      if (!multi) group = { zoom, dx, dy, mx, my, separation };
      multi = true;
      zoom = Math.min(3, Math.max(1, group.zoom * separation / group.separation));
      dx = mx - (group.mx - group.dx) * zoom / group.zoom;
      dy = my - (group.my - group.dy) * zoom / group.zoom;
      apply();
    } else if (!multi) {
      const r = canvas.getBoundingClientRect();
      pick((x - r.left) * canvas.width / r.width, (y - r.top) * canvas.height / r.height);
    }
  }
  canvas.addEventListener("pointerdown", event => {
    if (!document.body.classList.contains("mapOpen") || pointers.size >= 2) return;
    canvas.setPointerCapture(event.pointerId);
    pointers.set(event.pointerId, [event.clientX, event.clientY]);
    if (pointers.size === 2) move(event);
  });
  canvas.addEventListener("pointermove", move);
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
    canvas.addEventListener(type, event => {
      if (type === "pointerup" && !multi) move(event);
      pointers.delete(event.pointerId);
      if (pointers.size === 0) multi = false;
    });
  }
  addEventListener("resize", reset);
  return reset;
}
