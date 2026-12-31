// Generate phone, tablet and Leanback TV artwork at package time.
import { createCanvas } from "@napi-rs/canvas";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { emblem } from "./emblem.mjs";

const res = dirname(process.argv[2]); // Called with .../res/drawable-xhdpi.
function save(name, image) {
  const path = join(res, name);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, typeof image === "string" ? image : image.toBuffer("image/png"));
}

const cards = emblem(512);
// Measure the actual artwork so the tips of the fan stay inside Android's
// 66dp safe circle, even on circular launchers. Ignore faint shadow pixels.
const pixels = cards.getContext("2d").getImageData(0, 0, cards.width, cards.height);
let radius = 0;
for (let y = 0; y < cards.height; y++) {
  for (let x = 0; x < cards.width; x++) {
    if (pixels.data[(y * cards.width + x) * 4 + 3] >= 32) {
      radius = Math.max(radius, Math.hypot(x + 0.5 - cards.width / 2, y + 0.5 - cards.height / 2));
    }
  }
}

function drawCards(g, x, y, diameter) {
  const side = 2 * Math.round((cards.width * diameter) / (4 * radius));
  g.drawImage(emblem(side), x - side / 2, y - side / 2);
}

function midnight(g, x, y, span) {
  const glow = g.createRadialGradient(x, y, 0, x, y, span * 0.62);
  glow.addColorStop(0, "#588398");
  glow.addColorStop(0.38, "#42376a");
  glow.addColorStop(0.8, "#141738");
  glow.addColorStop(1, "#090e24");
  g.fillStyle = glow;
  g.fillRect(0, 0, g.canvas.width, g.canvas.height);
  g.save();
  g.translate(x, y);
  const light = g.createRadialGradient(0, 0, span * 0.08, 0, 0, span * 0.51);
  light.addColorStop(0, "#ffdc973d");
  light.addColorStop(1, "#ffdc9700");
  g.fillStyle = light;
  for (let i = 0; i < 36; i++) {
    g.rotate(Math.PI / 18);
    g.beginPath();
    g.moveTo(0, 0);
    g.lineTo(span * 0.52, 0);
    g.lineTo(span * 0.52, span * (i % 2 ? 0.018 : 0.045));
    g.fill();
  }
  g.restore();
}

// 108dp adaptive layers at xxxhdpi. Android applies the mask and parallax.
const background = createCanvas(432, 432);
midnight(background.getContext("2d"), 216, 216, 288);
save("drawable-xxxhdpi/launcher_background.png", background);
const foreground = createCanvas(432, 432);
drawCards(foreground.getContext("2d"), 216, 216, 256);
save("drawable-xxxhdpi/launcher_foreground.png", foreground);

// A themed icon is an alpha mask. Carve the star out of the card so the
// launcher's single tint keeps both the jewel and the fan recognizable.
save("drawable/launcher_monochrome.xml", `<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="108dp" android:height="108dp"
    android:viewportWidth="108" android:viewportHeight="108">
    <path android:fillColor="#FFFFFFFF" android:fillType="evenOdd"
        android:pathData="M36,37 L26,41 Q23,42 24,45 L36,73 Z
            M72,37 L82,41 Q85,42 84,45 L72,73 Z
            M43,30 H65 Q69,30 69,34 V74 Q69,78 65,78 H43 Q39,78 39,74 V34 Q39,30 43,30 Z
            M54,34 L56,47 L62,41 L59,51 L67,54 L59,57 L62,67 L56,61
            L54,74 L52,61 L46,67 L49,57 L41,54 L49,51 L46,41 L52,47 Z
            M54,49 L57,54 L54,59 L51,54 Z" />
</vector>
`);

for (const name of ["ic_launcher", "ic_launcher_round"]) {
  for (const api of [26, 33]) {
    const themed = api >= 33 ? '    <monochrome android:drawable="@drawable/launcher_monochrome" />\n' : "";
    save(`mipmap-anydpi-v${api}/${name}.xml`, `<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@drawable/launcher_background" />
    <foreground android:drawable="@drawable/launcher_foreground" />
${themed}</adaptive-icon>
`);
  }
  // Bitmap fallbacks for launchers and package viewers without adaptive support.
  for (const [density, size] of [["mdpi", 48], ["hdpi", 72], ["xhdpi", 96], ["xxhdpi", 144], ["xxxhdpi", 192]]) {
    const icon = createCanvas(size, size);
    const g = icon.getContext("2d");
    g.beginPath();
    g.roundRect(0, 0, size, size, name.endsWith("_round") ? size / 2 : size * 0.22);
    g.clip();
    midnight(g, size / 2, size / 2, size);
    drawCards(g, size / 2, size / 2, size * 0.9);
    save(`mipmap-${density}/${name}.png`, icon);
  }
}

const banner = createCanvas(320, 180);
const g = banner.getContext("2d");
midnight(g, 70, 90, 208);
g.strokeStyle = "#dfb271";
g.strokeRect(6.5, 6.5, 307, 167);
drawCards(g, 70, 90, 126);
g.fillStyle = "#fbeaca";
g.textAlign = "center";
g.font = 'bold 31px "Liberation Serif",serif';
g.fillText("FANTASY", 218, 84, 168);
g.font = 'bold 25px "Liberation Serif",serif';
g.fillText("CARD GAME", 218, 113, 168);
save("drawable-xhdpi/banner.png", banner);
