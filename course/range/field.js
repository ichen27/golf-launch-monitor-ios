import { Resvg } from "@resvg/resvg-js";
import { bunkers, teeLabelOffset, yardageRows } from "./terrain.js";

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

export const sandShape =
  "M-10 0 C-11 -5 -6 -6 -2 -4 S3 -4 6 -4 C12 -4 11 4 6 5 C2 6 0 2 -3 3 Q-10 6 -10 0Z";
export const fairway =
  "M91 351 Q74 346 84 321 C91 300 50 306 62 273 S99 240 62 224 C20 206 37 175 58 156 S78 127 44 107 C22 93 7 61 31 38 Q47 25 46 10 C90 -6 145 14 152 34 S118 76 154 92 C194 112 153 149 135 164 S129 187 151 218 C172 246 132 256 120 272 S104 301 118 317 Q135 349 106 351Z";
export const pond =
  "M116 291 C113 279 126 280 125 267 S137 257 141 265 C148 276 162 265 159 285 S146 306 137 299 C127 292 119 300 116 291Z";

export function stripes(overhead, { woods, spots }) {
  const path =
    "M7 361 C71 312 14 301 28 272 S6 238 19 190 S39 143 18 110 S-1 31 31 -7";
  let svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="2160" viewBox="0 0 200 360">
  <defs>
    <linearGradient id="water" x1="0" x2=".3" y1="0" y2="1"><stop stop-color="#276966"/><stop offset=".55" stop-color="#519b97"/><stop offset="1" stop-color="#87c5ac"/></linearGradient>
    <clipPath id="shore"><path d="${pond}"/></clipPath>
    <linearGradient id="tee" x2=".25" y2="1"><stop stop-color="#9ac165"/><stop offset="1" stop-color="#78a946"/></linearGradient>
    <linearGradient id="rule"><stop stop-color="#fff" stop-opacity="0"/><stop offset=".24" stop-color="#fff" stop-opacity=".72"/><stop offset=".87" stop-color="#fff" stop-opacity=".72"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>
    <pattern id="cut" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="rotate(-24)">
      <rect width="16" height="16" fill="#71a64d"/><rect width="8" height="16" fill="#7aad54"/>
    </pattern>
    <linearGradient id="green" x2=".36" y2="1"><stop stop-color="#b9d673"/><stop offset="1" stop-color="#8abb55"/></linearGradient>
    <linearGradient id="sand" x2="0" y2="1"><stop stop-color="#c9ab76"/><stop offset=".35" stop-color="#f6dfae"/><stop offset="1" stop-color="#fff2c8"/></linearGradient>
    <radialGradient id="crown" cx=".7" cy=".22" r=".75"><stop stop-color="#659144"/><stop offset=".57" stop-color="#34663b"/><stop offset="1" stop-color="#164736"/></radialGradient>
    <linearGradient id="bank"><stop stop-color="#416834"/><stop offset=".55" stop-color="#507f40"/><stop offset="1" stop-color="#91ae51"/></linearGradient>
  </defs>
  <rect width="200" height="360" fill="#365f39"/>
  <path d="${fairway}" fill="#477c42" stroke="#437442" stroke-width="51"/>
  <path d="${path}" fill="none" stroke="#365936" stroke-width="3.6"/>
  <path d="${path}" fill="none" stroke="#bcaf80" stroke-width="2.5"/>
  <path d="${fairway}" fill="url(#cut)" stroke="#5d9146" stroke-width="10"/>
  <path d="${fairway}" fill="url(#cut)"/>`;
  const group = (x, z, a) =>
    `<g transform="translate(${100 + x} ${340 - z}) rotate(${a})">`;
  let details = `<path d="${pond}" fill="#519570" stroke="#598940" stroke-width="3"/>
    <path d="${pond}" fill="url(#water)" stroke="#c7c579" stroke-width=".6"/>
    <g clip-path="url(#shore)">`;
  for (let i = 1; i <= 180; i++) {
    const x = 114 + ((i * 17.31) % 48),
      y = 256 + ((i * 31.3) % 48);
    details += `<path d="M${x} ${y}h${0.5 + (i % 6)}" stroke="#fff7cc" stroke-width=".13" opacity="${0.11 + (i % 7) * 0.07}"/>`;
  }
  // Reflected late sunlight along the far bank.
  for (let i = 0; i < 46; i++) {
    const x = 126 + Math.sin(i * 13.9) * (i % 6) * 1.8;
    details += `<path d="M${x} ${265 + i * 0.57}h${0.3 + (i % 3)}" stroke="#fff1ae" stroke-width=".22" opacity=".68"/>`;
  }
  details += "</g>";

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
      `<g transform="scale(${w / 10} ${d / 5})"><path d="${sandShape}" fill="url(#sand)" stroke="#637944" stroke-width=".73"/></g></g>`;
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
    '<path d="M89 337Q89 333 94 333H106Q111 333 111 337V345Q111 348 106 348H94Q89 348 89 345Z" fill="url(#tee)" stroke="#6fa44b" stroke-width=".21"/>';
  let labels = "";
  for (const { yards, row, major } of yardageRows()) {
    // Map ticks, guide and digit center use the same downrange coordinate.
    if (overhead) {
      const start = 100 - Math.min(47, 8 + yards * 0.14);
      const w = major ? 0.4 : 0.26;
      svg += `<path d="M${start} ${row}H178" fill="none" stroke="#fffbe0" opacity="${major ? 0.8 : 0.52}" stroke-width="${w}"/>`;
      labels +=
        `<rect x="178" y="${row - 4.8}" width="19" height="9.6" rx="4.8" fill="#0a312b" opacity=".82"/>` +
        number(yards, 187.5, row, 0.52, 0.56);
    } else if (major) {
      // Small gaps for the near yardages keep white paint off the numerals.
      const half = Math.min(33, 4 + yards * 0.13);
      const span = (x, to) =>
        `<rect x="${x}" y="${row - 0.075}" width="${to - x}" height=".15" fill="url(#rule)"/>`;
      if (yards <= 200) {
        const x = 100 + teeLabelOffset(yards);
        svg +=
          span(100 - half, x - 2.6) +
          number(yards, x, row, 0.15, Math.min(0.65, (yards + 26) * 0.004));
        if (100 + half > x + 4) svg += span(x + 2.6, 100 + half);
      } else svg += span(100 - half, 100 + half);
    }
  }
  svg += details + labels;
  const center = overhead
    ? 'stroke-width=".5" opacity=".86"'
    : 'stroke-width=".09" opacity=".76" stroke-dasharray="3.5 1.3"';
  svg += `<path d="M100 ${overhead ? 340 : 335}V15" stroke="#ffeb86" ${center}/></svg>`;
  return new Resvg(svg).render().asPng();
}
