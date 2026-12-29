// Generate the Android launcher and Leanback TV artwork at package time.
import { createCanvas } from "@napi-rs/canvas";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const dir = process.argv[2];
mkdirSync(dir, { recursive: true });
function emblem(g) {
  for (const angle of [-0.39, 0.39, 0]) {
    g.save();
    g.translate(0, 46);
    g.rotate(angle);
    g.translate(0, -46);
    g.fillStyle = angle === 0 ? "#32234a" : "#20364b";
    g.strokeStyle = "#f3cd80";
    g.lineWidth = 3;
    g.beginPath();
    g.roundRect(-33, -54, 66, 100, 6);
    g.fill();
    g.stroke();
    g.restore();
  }
  for (const [inner, outer, color] of [
    [12, 31, "#f3cd80"],
    [6, 19, "#fff6d3"],
  ]) {
    g.beginPath();
    g.fillStyle = color;
    for (let i = 0; i < 16; i++) {
      const r = i % 2 ? inner : i % 4 ? outer * 0.67 : outer;
      g.lineTo(
        Math.sin((i * Math.PI) / 8) * r,
        Math.cos((i * Math.PI) / 8) * r - 5,
      );
    }
    g.closePath();
    g.fill();
  }
}
for (const banner of [false, true]) {
  const canvas = createCanvas(banner ? 320 : 192, banner ? 180 : 192);
  const g = canvas.getContext("2d");
  const shade = g.createLinearGradient(0, 0, canvas.width, canvas.height);
  shade.addColorStop(0, "#443257");
  shade.addColorStop(1, "#0c1425");
  g.fillStyle = shade;
  g.fillRect(0, 0, canvas.width, canvas.height);
  if (banner) {
    g.lineWidth = 1;
    g.strokeStyle = "#dfb271";
    g.strokeRect(6, 6, 308, 168);
    g.fillStyle = "#fbeaca";
    g.textAlign = "center";
    g.font = 'bold 31px "Liberation Serif",serif';
    g.fillText("FANTASY", 210, 84, 168);
    g.font = 'bold 25px "Liberation Serif",serif';
    g.fillText("CARD GAME", 210, 113, 168);
    g.translate(69, 92);
    g.scale(0.78, 0.78);
  } else {
    g.translate(96, 100);
    g.scale(1.17, 1.17);
  }
  emblem(g);
  writeFileSync(
    join(dir, banner ? "banner.png" : "icon.png"),
    canvas.toBuffer("image/png"),
  );
}
