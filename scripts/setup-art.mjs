// Use the same textures and canvas dependency as the game and Android launcher.
import { copyFileSync, writeFileSync } from "node:fs";
import { emblem } from "../art/emblem.mjs";
import { createRequire } from "node:module";
import { join } from "node:path";

const { createCanvas, loadImage } = createRequire(
  new URL("../art/package.json", import.meta.url),
)("@napi-rs/canvas");
const stage = process.argv[2];
const texture = (name) => loadImage(new URL("../crates/client/ui/" + name, import.meta.url));
const citadel = await texture("citadel.webp");

// The Windows game and NSIS use one multi-resolution icon. Regenerate with
// node scripts/setup-art.mjs <output-dir> --update-icon after changing the emblem.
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

const gameIcon = new URL("../crates/client/ui/game.ico", import.meta.url);
if (process.argv.includes("--update-icon")) {
  const sizes = [16, 24, 32, 48, 64, 128, 256];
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
  writeFileSync(gameIcon, Buffer.concat([directory, ...icons]));
}
copyFileSync(gameIcon, join(stage, "setup.ico"));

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
