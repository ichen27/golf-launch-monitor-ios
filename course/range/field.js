import { Resvg } from "@resvg/resvg-js";
import { bunkers, yardageRows } from "./terrain.js";

// Coordinates match the flight map. Yard 0 is row 340, yard 325 is row 15.
// Outlined numerals keep the same yard markings on machines without fonts.
const digits = {
  0: "M1 0H5L6 1V9L5 10H1L0 9V1Z",
  1: "M1 2L3 0V10M1 10H5",
  2: "M0 1L1 0H5L6 1V4L0 9V10H6",
  3: "M0 0H5L6 1V4L5 5H2M5 5L6 6V9L5 10H0",
  5: "M6 0H0V5H5L6 6V9L5 10H0",
  7: "M0 0H6L2 10",
};

function number(yards, x, row, sx, sy) {
  const label = String(yards);
  const left = x - (((label.length - 1) * 8.5 + 6) * sx) / 2;
  return `<g transform="translate(${left} ${row - 5 * sy}) scale(${sx} ${sy})" stroke="#fffde9" fill="none" stroke-linejoin="round" stroke-width="1.45">${[...label].map((digit, i) => `<path transform="translate(${i * 8.5} 0)" d="${digits[digit]}"/>`).join("")}</g>`;
}

export function stripes(overhead, { woods, spots }) {
  const fairway =
    "M91 351 Q73 348 81 321 C89 302 58 305 65 281 S104 258 77 231 C50 204 31 199 46 166 S74 139 54 113 S13 70 32 37 Q42 8 89 10 C139 13 176 4 172 43 S140 87 161 112 C183 149 132 164 140 202 S172 243 137 263 C118 274 114 288 121 305 S128 351 108 351Z";
  let svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="2160" viewBox="0 0 200 360">
  <defs>
    <pattern id="cut" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="rotate(-32)">
      <rect width="16" height="16" fill="#77aa52"/><rect width="8" height="16" fill="#81b25a"/>
    </pattern>
    <linearGradient id="green" x2=".36" y2="1"><stop stop-color="#b9d673"/><stop offset="1" stop-color="#8abb55"/></linearGradient>
    <linearGradient id="sand" x2="0" y2="1"><stop stop-color="#c9ab76"/><stop offset=".35" stop-color="#f6dfae"/><stop offset="1" stop-color="#fff2c8"/></linearGradient>
    <radialGradient id="crown" cx=".7" cy=".22" r=".75"><stop stop-color="#659144"/><stop offset=".57" stop-color="#34663b"/><stop offset="1" stop-color="#164736"/></radialGradient>
    <linearGradient id="bank"><stop stop-color="#416834"/><stop offset=".55" stop-color="#507f40"/><stop offset="1" stop-color="#91ae51"/></linearGradient>
  </defs>
  <rect width="200" height="360" fill="#365f39"/>
  <path d="${fairway}" fill="#477c42" stroke="#437442" stroke-width="51"/>
  <path d="M8 361C63 327 20 300 36 267 S9 195 22 162 S42 131 15 95 S6 21 36 -4" fill="none" stroke="#b8ad7b" stroke-width="2.2"/>
  <path d="${fairway}" fill="url(#cut)" stroke="#5d9146" stroke-width="10"/>
  <path d="${fairway}" fill="url(#cut)"/>`;
  const group = (x, z, a) =>
    `<g transform="translate(${100 + x} ${340 - z}) rotate(${a})">`;
  let details = "";
  for (const { x, z, w, d, angle } of spots) {
    details +=
      group(x, z, angle) +
      `<ellipse rx="${w + 3}" ry="${d + 3}" fill="url(#bank)"/>
    <ellipse rx="${w}" ry="${d}" fill="url(#green)" stroke="#649d46" stroke-width="1.5"/></g>`;
    if (overhead)
      details +=
        group(x, z, 0) +
        '<circle r="1.35" fill="#184532"/><path d="M0 0V-7" stroke="white" stroke-width=".8"/><path d="M0 -7L5 -5L0 -3Z" fill="#f8623d"/></g>';
  }
  for (const [x, z, w, d, a] of bunkers)
    details +=
      group(x, z, a) +
      `<g transform="scale(${w / 10} ${d / 5})"><path d="M-10 0 C-11 -5 -6 -6 -2 -4 S3 -4 6 -4 C12 -4 11 4 6 5 C2 6 0 2 -3 3 Q-10 6 -10 0Z" fill="url(#sand)" stroke="#637944" stroke-width=".73"/></g></g>`;
  let cover = "";
  for (const { x, z, w, h } of woods) {
    details +=
      group(x, z, 34) +
      `<ellipse cx="0" cy="${h * 0.48}" rx="${w * 1.23}" ry="${h * 0.68}" opacity=".35" fill="#0a3227"/></g>`;
    cover += group(x, z, 0) + `<circle r="${w * 1.35}" fill="url(#crown)"/>`;
    for (let j = 0; j < 7; j++)
      cover += `<circle cx="${w * Math.sin((j * 6.283) / 7)}" cy="${w * Math.cos((j * 6.283) / 7)}" r="${w * 0.65}" fill="url(#crown)" opacity=".65"/>`;
    cover += "</g>";
  }
  if (overhead) details += cover;
  svg +=
    '<path d="M89 337Q89 333 94 333H106Q111 333 111 337V345Q111 348 106 348H94Q89 348 89 345Z" fill="#8bbb5c" stroke="#6fa44b" stroke-width=".38"/>';
  let labels = "";
  for (const { yards, row, major } of yardageRows()) {
    const width = overhead ? (major ? 0.55 : 0.32) : major ? 0.22 : 0.155;
    const span = overhead
      ? Math.min(53, 12 + yards * 0.14)
      : Math.min(48, 9 + yards * 0.14);
    const line = (from, to) =>
      `<path d="M${from} ${row} H${to}" fill="none" stroke="#ffffed" stroke-width="${width}" opacity="${major ? 0.89 : 0.64}"/>`;
    if (overhead) {
      svg += line(100 - span, 177);
      labels +=
        `<rect x="177" y="${row - 5.4}" width="20" height="10.8" rx="3" fill="#0d3029" opacity="${major ? 0.94 : 0.75}"/>` +
        number(yards, 187, row, 0.61, 0.64);
    } else if (major && yards <= 200) {
      svg +=
        line(100 - span, 107) +
        (yards === 50 ? "" : line(113, 100 + span)) +
        number(yards, 110, row, 0.19, Math.min(0.8, (yards + 26) * 0.005));
    } else svg += line(100 - span, 100 + span);
  }
  svg += details + labels;
  svg += `<path d="M100 340V15" stroke="#ffe576" stroke-width="${overhead ? 0.75 : 0.145}" opacity=".92"/></svg>`;
  return new Resvg(svg).render().asPng();
}
