import { Resvg } from "@resvg/resvg-js";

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
export function stripes(overhead) {
  let svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="2160" viewBox="0 0 200 360">';
  const rect = (x, y, w, h, c) => {
    svg +=
      '<rect x="' +
      x +
      '" y="' +
      y +
      '" width="' +
      w +
      '" height="' +
      h +
      '" fill="' +
      c +
      '"/>';
  };
  const white = "#f9ffe7";
  rect(0, 0, 200, 360, "#315e3d");
  rect(9, 6, 182, 354, "#4c8247");
  for (let d = -12.5; d < 325; d += 12.5)
    rect(18, 340 - d - 12.5, 164, 12.5, d % 25 ? "#649f50" : "#76b35c");
  // Continuous sidelines, 5-yard hash marks, 25-yard transverse lines.
  for (const x of [18, 182]) rect(x - 0.5, 15, 1, 326, white);
  for (let d = 0; d <= 325; d += 5) {
    const y = 340 - d,
      major = d % 50 === 0;
    if (d % 25 === 0) {
      const width = overhead
        ? major
          ? 1.4
          : 0.7
        : d === 0
          ? 0.23
          : major
            ? 1.1
            : 0.65;
      rect(18, y - width / 2, 164, width, major ? white : "#d4ebbc");
      if (d)
        for (const x of [15, 185]) {
          rect(x - 14, y - 8, 28, 16, "#184239");
          const label = String(d);
          for (let i = 0; i < label.length; i++) {
            const left = x - ((label.length - 1) * 8.5 + 6) / 2 + 8.5 * i;
            svg +=
              '<path transform="translate(' +
              left +
              " " +
              (y - 5) +
              ')" stroke="' +
              (major ? white : "#c4daba") +
              '" stroke-width="1.5" stroke-linejoin="round" fill="none" d="' +
              digits[label[i]] +
              '"/>';
          }
        }
    }
    for (const x of [31, 169, 90, 110])
      rect(x - 1.6, y - 0.28, 3.2, 0.56, white);
  }
  if (overhead) rect(99.2, 14, 1.6, 327, "#ffeb72");
  else {
    rect(99.81, 14, 0.38, 325.7, "#ffeb72");
    // Foreshorten the painted digits for the tee camera.
    for (let d = 25; d <= 300; d += 25)
      for (const side of [-1, 1]) {
        const text = String(d);
        const x = 100 + side * (d === 25 ? 15 : Math.min(46, 0.245 * (d + 27)));
        const scale = Math.min(0.45, (d + 29) * 0.0028);
        for (let i = 0; i < text.length; i++) {
          const left =
            x + scale * (8.7 * i - ((text.length - 1) * 8.7 + 6) / 2);
          svg +=
            '<path transform="translate(' +
            left +
            " " +
            (342 - d) +
            ") scale(" +
            scale +
            " " +
            Math.min(1.36, (d + 26) * 0.011) +
            ')" stroke="' +
            white +
            '" stroke-width="1.5" stroke-linejoin="round" fill="none" d="' +
            digits[text[i]] +
            '"/>';
        }
      }
  }
  svg += "</svg>";
  return new Resvg(svg).render().asPng();
}
