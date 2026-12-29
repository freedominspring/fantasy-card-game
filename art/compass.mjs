// Small UI textures embedded in both clients. No artist source files required.
import { createCanvas } from "@napi-rs/canvas";
import { writeFileSync } from "node:fs";
function save(canvas, name) {
  writeFileSync(
    new URL(`../crates/client/ui/${name}.png`, import.meta.url),
    canvas.toBuffer("image/png"),
  );
}
const halo = createCanvas(128, 128);
const glow = halo.getContext("2d");
const gradient = glow.createRadialGradient(64, 64, 0, 64, 64, 64);
for (let i = 0; i <= 16; i++)
  gradient.addColorStop(
    i / 16,
    `rgba(255,255,255,${Math.pow(1 - i / 16, 2.6)})`,
  );
glow.fillStyle = gradient;
glow.fillRect(0, 0, 128, 128);
save(halo, "glow");

const back = createCanvas(360, 504);
const c = back.getContext("2d");
const bg = c.createRadialGradient(180, 240, 3, 180, 252, 285);
bg.addColorStop(0, "#237577");
bg.addColorStop(0.5, "#0b3c48");
bg.addColorStop(1, "#051323");
c.fillStyle = bg;
c.fillRect(0, 0, 360, 504);
let gold = c.createLinearGradient(0, 0, 272, 504);
["#7e4d21", "#e6c77a", "#fff6c3", "#c28b42", "#fee5a0", "#84562a"].forEach(
  (s, i) => gold.addColorStop(i / 5, s),
);
c.strokeStyle = gold;
for (const [n, w] of [
  [6, 5],
  [14, 1],
  [24, 3],
  [28, 1],
]) {
  c.lineWidth = w;
  c.strokeRect(n, n, 360 - 2 * n, 504 - 2 * n);
}
c.translate(180, 252);
const tau = 2 * Math.PI;
function ring(r, w) {
  c.lineWidth = w;
  c.beginPath();
  c.arc(0, 0, r, 0, tau);
  c.stroke();
}
for (const sy of [-1, 1])
  for (const sx of [-1, 1]) {
    c.save();
    c.scale(sx, sy);
    for (const n of [0, 6, 17]) {
      c.beginPath();
      c.moveTo(0, 217 - n);
      c.bezierCurveTo(135, 217 - n, 45, 145 - n, 150, 130 - n);
      c.lineTo(150, 218 - n);
      c.lineTo(88, 218 - n);
      c.bezierCurveTo(175, 157 - n, 90, 139 - n, 0, 210 - n);
      c.stroke();
    }
    c.restore();
  }
for (const [r, w] of [
  [131, 2],
  [124, 1],
  [96, 5],
  [89, 1],
])
  ring(r, w);
c.fillStyle = gold;
for (let i = 0; i < 96; i++) {
  c.rotate(tau / 96);
  c.fillRect(-1.3, -120, 2.6, i % 4 ? 6 : 15);
}
for (let i = 0; i < 16; i++) {
  const reach = i % 2 ? 75 : i % 4 ? 116 : 148;
  c.beginPath();
  c.moveTo(0, -reach);
  c.lineTo(14, -31);
  c.lineTo(-14, -31);
  c.closePath();
  c.fillStyle = gold;
  c.fill();
  c.beginPath();
  c.moveTo(0, -reach);
  c.lineTo(0, -31);
  c.lineTo(-14, -31);
  c.closePath();
  c.fillStyle = "#986331";
  c.fill();
  c.rotate(tau / 16);
}
ring(39, 4);
ring(30, 2);
c.fillStyle = "#8be3c9";
c.rotate(Math.PI / 4);
c.fillRect(-12, -12, 24, 24);
save(back, "back");
