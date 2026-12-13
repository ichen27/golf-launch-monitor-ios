// Only retain the five launch inputs. Skip incomplete, malformed or flagged readings.
const columns = [
  "ball_speed_mph",
  "launch_angle_deg",
  "launch_direction_deg",
  "spin_rate_rpm",
  "spin_axis_deg",
];
function rows(text) {
  let csv = [],
    row = [],
    field = "",
    quoted = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (ch === '"') {
      if (quoted && text[i + 1] === '"') {
        field += '"';
        i++;
      } else quoted = !quoted;
    } else if (!quoted && (ch === "," || ch === "\n" || ch === "\r")) {
      row.push(field.trim());
      field = "";
      if (ch !== ",") {
        if (row.length > 1) csv.push(row);
        row = [];
      }
    } else field += ch;
  }
  if (quoted) throw Error("Unclosed quote in CSV");
  if (row.length) csv.push([...row, field.trim()]);
  return csv;
}
export function readShots(text) {
  const csv = rows(text),
    header = csv.shift() ?? [];
  const prefix = ["", "normalized_"].find((p) =>
    columns.every((k) => header.includes(p + k)),
  );
  if (prefix === undefined)
    throw Error("No complete launch columns. See the SwingScope CSV format.");
  let shots = [];
  for (const [index, row] of csv.entries()) {
    if (row.length !== header.length) continue;
    let flag = row[header.indexOf("reduced_accuracy")];
    if (flag && flag !== "[]") continue;
    let [speed, loft, direction, spin, axis] = columns
      .map((key) => row[header.indexOf(prefix + key)])
      .map((v) => (v === "" ? NaN : Number(v)));
    if (
      ![speed, loft, direction, spin, axis].every(Number.isFinite) ||
      speed < 1 ||
      speed > 230 ||
      loft < 0.1 ||
      loft > 89.9 ||
      Math.abs(direction) > 89 ||
      spin < 0 ||
      spin > 16000 ||
      Math.abs(axis) > 180
    )
      continue;
    shots.push({ index: index + 1, speed, loft, direction, spin, axis });
  }
  if (!shots.length) throw Error("No complete unflagged readings in range.");
  return {
    shots,
    kind: prefix ? "Normalized" : "Recorded",
    skipped: csv.length - shots.length,
  };
}
