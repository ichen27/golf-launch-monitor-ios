// Inline the bundled serif so the offline pages need no network or extra file access.
import fs from "node:fs";

const face = (file, style) =>
  `@font-face{font-family:"Fraunces Soft";font-style:${style};font-weight:400;` +
  `src:url(data:font/woff2;base64,${fs
    .readFileSync(new URL(`fonts/${file}.woff2`, import.meta.url))
    .toString("base64")}) format("woff2")}\n`;

export const fonts =
  face("FrauncesSoft-Regular", "normal") + face("FrauncesSoft-Italic", "italic");
