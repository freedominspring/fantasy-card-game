// Use the same textures and canvas dependency as the game and Android launcher.
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const { createCanvas, loadImage } = createRequire(
  new URL("../art/package.json", import.meta.url),
)("@napi-rs/canvas");
const stage = process.argv[2];
const texture = (name) => loadImage(new URL("../crates/client/ui/" + name, import.meta.url));
const [citadel, back] = await Promise.all([texture("citadel.webp"), texture("back.png")]);

// Three fanned cards echo the launcher. Keep the star legible at taskbar sizes.
function emblem(size) {
  const canvas = createCanvas(size, size);
  const g = canvas.getContext("2d");
  g.scale(size / 128, size / 128);
  g.translate(64, 66);
  for (const angle of [-0.4, 0.4, 0]) {
    g.save();
    g.translate(0, 42);
    g.rotate(angle);
    if (!angle) g.translate(0, -6);
    g.translate(0, -42);
    g.beginPath();
    g.roundRect(-29, -47, 58, 86, 5);
    g.fillStyle = "#102c3f";
    g.fill();
    if (angle && size >= 48) g.drawImage(back, -27, -45, 54, 82);
    g.strokeStyle = "#ffda89";
    g.lineWidth = size <= 32 ? 5 : 2.5;
    g.stroke();
    g.restore();
  }
  g.translate(0, -10);
  const halo = g.createRadialGradient(0, 0, 1, 0, 0, 43);
  halo.addColorStop(0, "#1ea89e");
  halo.addColorStop(1, "#062337");
  g.fillStyle = halo;
  g.fillRect(-26, -39, 52, 78);
  for (const [outer, inner, color] of [[34, 10, "#ffc36a"], [21, 6, "#fffbe7"]]) {
    g.beginPath();
    for (let i = 0; i < 16; i++) {
      const r = i % 2 ? inner : i % 4 ? outer * 0.62 : outer;
      g.lineTo(0.68 * r * Math.sin(i * Math.PI / 8), r * Math.cos(i * Math.PI / 8));
    }
    g.closePath();
    g.fillStyle = color;
    g.fill();
  }
  return canvas;
}

// NSIS uses bottom-up, DWORD-aligned BMPs. Icon DIBs add alpha and an AND mask.
function dib(canvas, icon) {
  const { width, height } = canvas;
  const src = canvas.getContext("2d").getImageData(0, 0, width, height).data;
  const bytes = icon ? 4 : 3;
  const stride = Math.ceil(width * bytes / 4) * 4;
  const maskStride = icon ? Math.ceil(width / 32) * 4 : 0;
  const mask = 40 + height * stride;
  const data = Buffer.alloc(mask + height * maskStride);
  data.writeUInt32LE(40, 0);
  data.writeUInt32LE(width, 4);
  data.writeUInt32LE(icon ? height * 2 : height, 8);
  data.writeUInt16LE(1, 12);
  data.writeUInt16LE(bytes * 8, 14);
  data.writeUInt32LE(height * stride, 20);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = ((height - y - 1) * width + x) * 4;
      const j = 40 + y * stride + x * bytes;
      data[j] = src[i + 2];
      data[j + 1] = src[i + 1];
      data[j + 2] = src[i];
      if (icon) {
        data[j + 3] = src[i + 3];
        if (!data[j + 3]) data[mask + y * maskStride + (x >> 3)] |= 128 >> (x % 8);
      }
    }
  }
  return data;
}

function bitmap(name, canvas) {
  const data = dib(canvas, false);
  const header = Buffer.alloc(14);
  header.write("BM");
  header.writeUInt32LE(header.length + data.length, 2);
  header.writeUInt32LE(54, 10);
  writeFileSync(join(stage, name), Buffer.concat([header, data]));
}

const sizes = [16, 32, 48, 64, 128, 256];
const directory = Buffer.alloc(6 + sizes.length * 16);
directory.writeUInt16LE(1, 2);
directory.writeUInt16LE(sizes.length, 4);
let offset = directory.length;
const icons = sizes.map((size, i) => {
  const data = dib(emblem(size), true);
  const entry = 6 + i * 16;
  directory[entry] = directory[entry + 1] = size % 256;
  directory.writeUInt16LE(1, entry + 4);
  directory.writeUInt16LE(32, entry + 6);
  directory.writeUInt32LE(data.length, entry + 8);
  directory.writeUInt32LE(offset, entry + 12);
  offset += data.length;
  return data;
});
writeFileSync(join(stage, "setup.ico"), Buffer.concat([directory, ...icons]));

const wizard = createCanvas(164, 314);
const g = wizard.getContext("2d");
g.drawImage(citadel, 1012, 0, 639, 941, 0, 0, 164, 242);
const shade = g.createLinearGradient(0, 175, 0, 242);
shade.addColorStop(0, "#06172600");
shade.addColorStop(1, "#061726");
g.fillStyle = shade;
g.fillRect(0, 175, 164, 139);
g.drawImage(emblem(96), 34, 207);
g.strokeStyle = "#f7cf82ab";
g.strokeRect(4.5, 4.5, 155, 305);
bitmap("wizard.bmp", wizard);

const header = createCanvas(150, 57);
const h = header.getContext("2d");
h.drawImage(citadel, 0, 0, 1672, 635, 0, 0, 150, 57);
const fade = h.createLinearGradient(0, 0, 85, 0);
fade.addColorStop(0, "#ffffff");
fade.addColorStop(1, "#ffffff00");
h.fillStyle = fade;
h.fillRect(0, 0, 150, 57);
bitmap("header.bmp", header);
