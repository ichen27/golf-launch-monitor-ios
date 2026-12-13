import { yard } from "./physics.js";

// Stable across sessions, including when clubs are used in a different order.
const colors = {
  Driver: "#ff665d", "3 wood": "#d0a0ff", "4 wood": "#bf74bf",
  "5 wood": "#ff9ee0", "7 wood": "#fea589", "9 wood": "#de9395",
  "2 hybrid": "#bea178", "3 hybrid": "#ffc666", "4 hybrid": "#91e1b7",
  "5 hybrid": "#8aacff", "6 hybrid": "#ffd7aa", "7 hybrid": "#bdb8ff",
  "2 iron": "#cce2ff", "3 iron": "#ffb4ca", "4 iron": "#5e8bff",
  "5 iron": "#f285ff", "6 iron": "#cbff55", "7 iron": "#42eaff",
  "8 iron": "#ff7399", "9 iron": "#95ff9f",
  PW: "#c894ff", GW: "#65ffcb", SW: "#ff9344", LW: "#ffe758",
  "PW 44°": "#fba5ff", "PW 46°": "#9183ff", "PW 48°": "#ffc1e6",
  "GW 50°": "#20e59f", "GW 52°": "#a9ffdf", "SW 54°": "#ff805d",
  "SW 56°": "#ffbd32", "LW 58°": "#75baff", "LW 60°": "#ff69c0",
  "LW 62°": "#eaef96", "LW 64°": "#b3d68a",
};
export function clubKey(club) {
  if (!Object.hasOwn(colors, club)) return {color: "#f5f7f6", label: "Other"};
  const label = club.replace("Driver", "DR").replace(" iron", "i")
    .replace(" wood", "W").replace(" hybrid", "H").replace(/^[A-Z]+ /, "");
  return {color: colors[club], label};
}

export function practicePoint([forward, right]) {
  return [100 + right / yard, 340 - forward / yard];
}

export function legend(element, marks, current) {
  const counts = new Map();
  for (const {club} of marks) counts.set(club, (counts.get(club) ?? 0) + 1);
  if (current) counts.set(current, counts.get(current) ?? 0);
  element.replaceChildren();
  for (const [club, count] of counts) {
    const {label, color} = clubKey(club);
    const row = document.createElement("span");
    row.style.setProperty("--club", color);
    row.textContent = label + (count > 1 ? " ×" + count : "");
    row.title = club || "Other";
    element.append(row);
  }
  element.hidden = !counts.size;
}

function disc(g, [x, y], radius, fill, border, width) {
  g.beginPath();
  g.arc(x, y, radius, 0, Math.PI * 2);
  g.fillStyle = fill;
  g.fill();
  g.strokeStyle = border;
  g.lineWidth = width;
  g.stroke();
}

// Mark outliers at the edge with an outward arrow instead of dropping them
// or showing a false landing inside the plotted area.
function marker(g, [x,y], size, color, latest) {
  const pad = size * 1.7;
  const u = Math.max(pad, Math.min(g.canvas.width - pad, x));
  const v = Math.max(pad, Math.min(g.canvas.height - pad, y));
  if (x !== u || y !== v) {
    g.save();
    g.translate(u, v);
    g.rotate(Math.atan2(y - v, x - u));
    g.beginPath();
    g.moveTo(size * 1.45, 0);
    g.lineTo(-size, -size);
    g.lineTo(-size, size);
    g.closePath();
    g.fillStyle = color;
    g.fill();
    g.strokeStyle = "#10242b";
    g.lineWidth = size * .3;
    g.stroke();
    g.restore();
    return;
  }
  if (latest) disc(g, [x,y], size * 1.28, "#10242b", "white", size * .25);
  disc(g, [x,y], size, color, "#10242b", size * .32);
}

export function plotMarks(g, marks, point, size) {
  marks.forEach(({end, club}, i) =>
    marker(g, point(end), size, clubKey(club).color, i === marks.length - 1));
}

// The map only reveals samples which the 3D camera has already played.
export function plotFlight(g, shot, sample, point, size, showBall = true) {
  g.save();
  g.lineJoin = g.lineCap = "round";
  g.beginPath();
  const {frame, index} = sample;
  for (let i = 0; i <= index; i++) g.lineTo(...point(shot.trace[i].slice(1, 3)));
  const tip = point(frame.slice(1, 3));
  g.lineTo(...tip);
  g.strokeStyle = "#10242bcd";
  g.lineWidth = size * 1.08;
  g.stroke();
  g.strokeStyle = "#ff9f48";
  g.lineWidth = size * .62;
  g.stroke();
  if (frame[0] >= shot.hang) disc(g, point(shot.first), size * .64, "#173637", "white", size * .29);
  if (showBall) marker(g, tip, size, sample.done ? clubKey(shot.club).color : "white", true);
  g.restore();
}
