// Compose print text separately from illustration assets. A sheet contains
// four equal columns, beginning with the collector number in its filename.
import { createCanvas, loadImage } from "@napi-rs/canvas";
import {
  readdirSync,
  readFileSync,
  writeFileSync,
  mkdirSync,
  existsSync,
} from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const { cards } = JSON.parse(readFileSync(join(here, "../data/cards.json")));
const out = process.env.OUT_DIR ?? join(here, "cards");
const sources = process.env.ART_SOURCE ?? join(here, "illustrations");
const sheets = process.env.SHEETS ?? join(here, "sheets");
const ink = "#271912",
  cream = "#fff5da",
  brass = "#e5c68d";
const palettes = {
  Verdant: ["#173d29", "#2f6b3e", "#6d9b55", "V"],
  Frost: ["#17364f", "#376f96", "#8fbfd8", "F"],
  Ember: ["#57231a", "#a34728", "#d98545", "E"],
  Shadow: ["#21182f", "#503765", "#8a689e", "S"],
  Dawn: ["#6b4d1d", "#c7a45d", "#f0dda5", "D"],
  Colorless: ["#34383c", "#6b7073", "#a9adae", "C"],
};
const factionFor = Object.fromEntries(
  Object.values(palettes).map((p) => [p[3], p]),
);
function frame(c, image, source) {
  const canvas = createCanvas(750, 1050);
  const g = canvas.getContext("2d");
  const factions = c.faction.split(" ").map((f) => palettes[f]);
  function tint(n) {
    if (factions.length === 1) return factions[0][n];
    const grad = g.createLinearGradient(0, 0, 750, 1050);
    grad.addColorStop(0.47, factions[0][n]);
    grad.addColorStop(0.53, factions[1][n]);
    return grad;
  }
  function plate(x, y, w, h, k, fill, edge = brass, line = 2) {
    g.beginPath();
    g.moveTo(x + k, y);
    g.lineTo(x + w - k, y);
    g.lineTo(x + w, y + k);
    g.lineTo(x + w, y + h - k);
    g.lineTo(x + w - k, y + h);
    g.lineTo(x + k, y + h);
    g.lineTo(x, y + h - k);
    g.lineTo(x, y + k);
    g.closePath();
    g.fillStyle = fill;
    g.fill();
    g.strokeStyle = edge;
    g.lineWidth = line;
    g.stroke();
  }
  function text(
    t,
    x,
    y,
    max,
    size,
    color = cream,
    weight = "bold",
    align = "left",
  ) {
    g.font =
      weight + " " + size + 'px "Liberation Serif", "Times New Roman", serif';
    g.fillStyle = color;
    g.textBaseline = "middle";
    g.textAlign = align;
    g.fillText(t, x, y, max);
  }
  function icon(code, x, y, r) {
    if (code.includes("/")) {
      const [first, second] = code.split("/");
      const mix = g.createLinearGradient(x - r, y - r, x + r, y + r);
      mix.addColorStop(0.49, factionFor[first][1]);
      mix.addColorStop(0.51, factionFor[second][1]);
      plate(x - r, y - r, r * 2, r * 2, 10, mix);
      text(code, x, y, r * 1.8, r, cream, "bold", "center");
      return;
    }
    const pal = factionFor[code];
    const n = code === "E" ? 5 : code === "F" ? 6 : 8;
    g.beginPath();
    for (let i = 0; i < n; i++) {
      const a = ((i + (n === 8 ? 0.5 : 0)) * Math.PI * 2) / n;
      g.lineTo(x + r * Math.sin(a), y - r * Math.cos(a));
    }
    g.closePath();
    g.fillStyle = pal ? pal[1] : "#41362b";
    g.fill();
    g.lineWidth = 2;
    g.strokeStyle = brass;
    g.stroke();
    if (!pal) {
      text(code, x, y + 1, r * 1.6, r * 1.45, cream, "bold", "center");
      return;
    }
    g.save();
    g.translate(x, y);
    g.scale(r / 20, r / 20);
    g.lineWidth = 2;
    g.strokeStyle = cream;
    g.fillStyle = cream;
    if (code === "S") {
      g.beginPath();
      g.moveTo(-12, 0);
      g.quadraticCurveTo(0, -15, 12, 0);
      g.quadraticCurveTo(0, 15, -12, 0);
      g.fill();
      g.fillStyle = pal[0];
      g.beginPath();
      g.arc(0, 0, 5, 0, 7);
      g.fill();
    } else if (code === "F") {
      for (let i = 0; i < 6; i++) {
        g.rotate(Math.PI / 3);
        g.beginPath();
        g.moveTo(0, 0);
        g.lineTo(0, -13);
        g.moveTo(-4, -10);
        g.lineTo(0, -6);
        g.lineTo(4, -10);
        g.stroke();
      }
    } else if (code === "V") {
      for (const a of [-0.9, 0, 0.9]) {
        g.beginPath();
        g.ellipse(Math.sin(a) * 9, 4 - Math.cos(a) * 9, 3.6, 7, a, 0, 7);
        g.fill();
      }
    } else if (code === "E") {
      g.beginPath();
      g.moveTo(0, -13);
      g.bezierCurveTo(-1, -2, -13, -1, -5, 8);
      g.bezierCurveTo(4, 17, 13, 2, 7, -5);
      g.lineTo(5, 0);
      g.fill();
    } else if (code === "D") {
      g.beginPath();
      g.arc(0, 6, 8, Math.PI, 2 * Math.PI);
      g.fill();
      for (let i = -2; i <= 2; i++) {
        const a = i * 0.58;
        g.beginPath();
        g.moveTo(10 * Math.sin(a), 6 - 10 * Math.cos(a));
        g.lineTo(16 * Math.sin(a), 6 - 16 * Math.cos(a));
        g.stroke();
      }
    } else {
      plate(-7, -7, 14, 14, 6, cream, cream);
    }
    g.restore();
  }
  plate(3, 3, 744, 1044, 20, "#1e161d", "#0c0c12", 5);
  plate(12, 12, 726, 1026, 17, tint(1), brass, 3);
  plate(21, 21, 708, 1008, 15, tint(0), tint(2), 4);
  plate(26, 26, 698, 998, 12, tint(1), ink);
  for (const x of [0, 750])
    for (const y of [0, 1050]) {
      g.save();
      g.translate(x, y);
      g.scale(x ? -1 : 1, y ? -1 : 1);
      g.fillStyle = brass;
      g.beginPath();
      for (const [a, b] of [
        [11, 47],
        [11, 24],
        [24, 11],
        [52, 11],
        [42, 21],
        [29, 21],
        [21, 29],
        [21, 38],
      ])
        g.lineTo(a, b);
      g.fill();
      g.restore();
    }
  plate(34, 34, 682, 86, 15, tint(0), ink, 5);
  plate(37, 37, 676, 80, 13, tint(0));
  const costs = c.cost_label.split(/ *\+ */).filter(Boolean);
  if (c.type === "Land") costs.length = 0;
  costs.reverse().forEach((p, i) => icon(p, 673 - i * 50, 76, 21));
  text(c.name.toUpperCase(), 53, 78, 636 - costs.length * 50, 36);
  plate(31, 128, 688, 520, 0, ink, brass, 3);
  g.drawImage(image, ...source, 34, 132, 682, 512);
  for (const x of [34, 716])
    for (const y of [132, 644]) {
      g.beginPath();
      g.moveTo(x + (x === 34 ? 22 : -22), y);
      g.lineTo(x, y);
      g.lineTo(x, y + (y === 132 ? 22 : -22));
      g.lineWidth = 4;
      g.strokeStyle = brass;
      g.stroke();
    }
  plate(35, 658, 680, 46, 9, tint(0));
  text(
    (c.legendary ? "Legendary " : "") +
      c.type +
      (c.subtypes.length ? " — " + c.subtypes.join(", ") : ""),
    53,
    682,
    464,
    26,
  );
  const gold = c.rarity === "Crown" || c.rarity === "Renowned" ? brass : cream;
  text(c.rarity, 695, 682, 132, 24, gold, "bold", "right");
  const mark = 680 - g.measureText(c.rarity).width;
  g.fillStyle = gold;
  g.beginPath();
  if (c.rarity === "Folk") g.arc(mark, 681, 8, 0, 7);
  else if (c.rarity === "Renowned") {
    for (const [x, y] of [
      [-10, -10],
      [10, -10],
      [9, 3],
      [0, 12],
      [-9, 3],
    ])
      g.lineTo(mark + x, 681 + y);
  } else {
    const n = { Crown: 10, Choice: 4, Basic: 3 }[c.rarity];
    for (let i = 0; i < n; i++) {
      const r = n === 10 && i % 2 ? 5 : 12;
      const a = (i * 2 * Math.PI) / n;
      g.lineTo(mark + r * Math.sin(a), 681 - r * Math.cos(a));
    }
  }
  g.fill();
  plate(34, 716, 682, 206, 13, "#efe2c9", ink, 3);
  const rules = [
    c.rules_text.replace(
      /(\d+) card\(s\)/g,
      (_, n) => n + " card" + (n === "1" ? "" : "s"),
    ),
    c.equip_cost != null ? "Equip " + c.equip_cost + "." : "",
  ]
    .filter(Boolean)
    .join(" ");
  const keywords = c.keywords.length ? c.keywords.join(". ") + "." : "";
  let lines = [],
    height;
  for (let size = 31; size >= 17; size--) {
    lines = [];
    height = 0;
    const wrap = (str, style, px) => {
      g.font =
        style + " " + px + 'px "Liberation Serif", "Times New Roman", serif';
      let line = "";
      for (const word of str.split(/\s+/)) {
        if (line && g.measureText(line + " " + word).width > 625) {
          lines.push([line, style, px]);
          height += px + 4;
          line = "";
        }
        line += (line ? " " : "") + word;
      }
      if (line) {
        lines.push([line, style, px]);
        height += px + 4;
      }
    };
    wrap(keywords, "bold", size);
    wrap(rules, "normal", size);
    if (height > 181) continue;
    const count = lines.length,
      original = height;
    wrap(c.flavor || c.description, "italic", 26);
    if (height > 181) {
      lines.length = count;
      height = original;
    }
    break;
  }
  if (height > 181) throw Error("Rules overflow " + c.id);
  let y = 819 - height / 2;
  for (const [label, style, px] of lines) {
    text(
      label,
      59,
      y + px / 2,
      630,
      px,
      style === "italic" ? "#58432c" : ink,
      style,
    );
    y += px + 4;
  }
  if (height < 118)
    for (const y of [741, 897]) {
      g.fillStyle = tint(1);
      g.fillRect(229, y, 128, 1);
      g.fillRect(393, y, 128, 1);
      plate(369, y - 6, 12, 12, 6, tint(1), tint(1), 1);
    }
  const soldier = c.type === "Soldier";
  const width = soldier ? 395 : 680;
  plate(35, 940, width, 68, 10, tint(0));
  factions.forEach((p, i) => icon(p[3], 63 + i * 35, 974, 17));
  const left = 54 + 35 * factions.length;
  text("#" + c.id + " / 1000", left, 963, width - left - 122, 21);
  text(c.faction, left, 986, width - left - 122, 21, cream, "normal");
  text(
    "Supply: " + (c.supply_cap ?? "Unlimited ∞"),
    width + 20,
    976,
    142,
    22,
    cream,
    "bold",
    "right",
  );
  if (soldier) {
    plate(444, 934, 272, 82, 12, "#f7ead2", ink, 3);
    g.fillStyle = "#876c4e";
    g.fillRect(579, 942, 2, 66);
    for (const [x, k] of [
      [512, "attack"],
      [648, "health"],
    ]) {
      text(k.toUpperCase(), x, 952, 122, 17, ink, "bold", "center");
      text(String(c[k]), x, 986, 122, 42, ink, "bold", "center");
    }
  }
  const face = createCanvas(375, 525);
  const ctx = face.getContext("2d");
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(canvas, 0, 0, 375, 525);
  return face.toBuffer("image/webp", 90);
}

// Locate the narrow seams nearest each expected grid boundary. Sum the
// color change across each whole row/column so details inside a tile have
// little influence on the cut. Crop only inside the selected tile.
function cuts(image, axis, divisions) {
  const { width: w, height: h } = image;
  const g = createCanvas(w, h).getContext("2d");
  g.drawImage(image, 0, 0);
  const { data } = g.getImageData(0, 0, w, h);
  const [span, length, a, b] =
    axis === "x" ? [w, h, 4, w * 4] : [h, w, w * 4, 4];
  const result = [0];
  for (let i = 1; i < divisions; i++) {
    const mid = Math.round((span * i) / divisions);
    const extent = Math.floor((span / divisions) * 0.13);
    let best = -1,
      cut = mid;
    for (let p = mid - extent; p <= mid + extent; p++) {
      let score = 0;
      for (let j = 0; j < length; j++) {
        const at = p * a + j * b;
        for (let channel = 0; channel < 3; channel++)
          score += Math.abs(data[at + channel] - data[at + channel - a]);
      }
      if (score > best) {
        best = score;
        cut = p;
      }
    }
    result.push(cut);
  }
  result.push(span);
  return result;
}

function windowFor(left, top, right, bottom) {
  const w = right - left,
    h = bottom - top;
  const scale = Math.min((w - 10) / 682, (h - 10) / 512);
  return [
    left + (w - scale * 682) / 2,
    top + (h - scale * 512) / 2,
    scale * 682,
    scale * 512,
  ];
}
mkdirSync(out, { recursive: true });
const requested = process.argv.slice(2);
let count = 0;
// Each retake sheet names its sixteen replacement tiles in reading order.
const retakes = new Map();
if (existsSync(sheets))
  for (const file of readdirSync(sheets).sort()) {
    if (!/^(?:[0-9]{4}-){15}[0-9]{4}\.png$/.test(file)) continue;
    const image = await loadImage(join(sheets, file));
    const xs = cuts(image, "x", 4),
      ys = cuts(image, "y", 4);
    for (const [idx, id] of file.slice(0, -4).split("-").entries()) {
      if (retakes.has(id)) throw Error("Conflicting retakes for " + id);
      const x = idx % 4,
        y = Math.floor(idx / 4);
      retakes.set(id, {
        image,
        rect: windowFor(xs[x], ys[y], xs[x + 1], ys[y + 1]),
      });
    }
  }
console.log(retakes.size + " retakes");

for (let i = 0; i < cards.length; i += 16) {
  const group = cards.slice(i, i + 16);
  if (requested.length && !group.some((c) => requested.includes(c.id)))
    continue;
  const file = join(sheets, group[0].id + ".png");
  const sheet = existsSync(file) ? await loadImage(file) : null;
  const xs = sheet && cuts(sheet, "x", 4);
  const ys = sheet && cuts(sheet, "y", Math.ceil(group.length / 4));
  if (sheet) console.log(group[0].id, xs.join("/"), ys.join("/"));
  for (const [index, c] of group.entries()) {
    if (requested.length && !requested.includes(c.id)) continue;
    const source = ["webp", "png", "jpg"]
      .map((ext) => join(sources, c.id + "." + ext))
      .find((path) => existsSync(path));
    const retake = retakes.get(c.id);
    if (!source && !sheet && !retake) {
      if (requested.length) throw Error("Missing illustration " + c.id);
      continue;
    }
    const image = source ? await loadImage(source) : (retake?.image ?? sheet);
    const x = index % 4,
      y = Math.floor(index / 4);
    const rect = source
      ? windowFor(0, 0, image.width, image.height)
      : (retake?.rect ?? windowFor(xs[x], ys[y], xs[x + 1], ys[y + 1]));
    writeFileSync(join(out, c.id + ".webp"), frame(c, image, rect));
    count++;
  }
}
if (!count) throw Error("No matching illustrations");
console.log("Composed " + count + " cards in " + out);
