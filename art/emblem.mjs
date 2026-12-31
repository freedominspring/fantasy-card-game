// One transparent emblem for Windows, Setup, Android and the Leanback banner.
// Coordinates are in a 256px square. At taskbar sizes, remove the filigree
// and widen the outlines so the card fan and star remain distinguishable.
import { createCanvas } from "@napi-rs/canvas";

export function emblem(size) {
  const canvas = createCanvas(size, size);
  const g = canvas.getContext("2d");
  g.translate(size / 2, size * 124 / 256);
  g.scale(size / 266, size / 266);
  const small = size <= 32;
  const detail = size >= 64;
  const metal = ["#fffacc", "#ffcb5e", "#aa5016", "#fff1a1", "#ffae31", "#994517"];
  const ramp = (colors, x1, y1, x2, y2) => {
    const paint = g.createLinearGradient(x1, y1, x2, y2);
    colors.forEach((color, i) => paint.addColorStop(i / (colors.length - 1), color));
    return paint;
  };
  const path = (points, fill, edge, line = 1) => {
    g.beginPath();
    for (const [x, y] of points) g.lineTo(x, y);
    g.closePath();
    if (fill) {
      g.fillStyle = fill;
      g.fill();
    }
    if (edge) {
      g.strokeStyle = edge;
      g.lineWidth = line;
      g.stroke();
    }
  };
  const box = (w, h, r, fill, stroke, width) => {
    g.beginPath();
    g.roundRect(-w / 2, -h / 2, w, h, r);
    g.fillStyle = fill;
    g.fill();
    if (stroke) {
      g.strokeStyle = stroke;
      g.lineWidth = width;
      g.stroke();
    }
  };
  const diamond = (x, y, w, h, color) =>
    path([[x, y - h], [x + w, y], [x, y + h], [x - w, y]], color);
  const flare = (x, y, len) => {
    g.save();
    g.translate(x, y);
    for (let i = 0; i < 4; i++) {
      path([[-len * 0.12, 0], [0, -len], [len * 0.12, 0]], "#ffffeb");
      g.rotate(Math.PI / 2);
    }
    g.restore();
  };

  g.lineJoin = "round";
  for (const direction of [-1, 1, 0]) {
    g.save();
    g.translate(0, direction ? 90 : 80);
    g.rotate(direction * 0.39);
    g.translate(0, -90);
    const gold = ramp(small ? ["#ffdf82", "#ffaf33"] : metal, -73, -92, 76, 97);
    box(134, 196, 14, "#652607", "#0a0a29", small ? 9 : 6);
    g.translate(0, -3);
    box(132, 194, 13, gold);
    const bg = g.createRadialGradient(-8, -14, 5, 0, 0, 116);
    bg.addColorStop(0, direction ? "#8249cb" : "#00e4e6");
    bg.addColorStop(0.5, direction ? "#30174e" : "#045d7a");
    bg.addColorStop(1, "#050f29");
    box(small ? 110 : 120, small ? 172 : 182, 8, bg, "#361737", 2);
    if (detail) {
      box(109, 171, 6, "transparent", gold, 2);
      for (const x of [-1, 1]) for (const y of [-1, 1]) {
        g.save();
        g.scale(x, y);
        path([[17, 85], [39, 79], [54, 52], [54, 85]], gold);
        diamond(47, 76, 3, 6, "#35164e");
        g.restore();
      }
    }
    if (!direction) {
      // Radial spokes and concentric rings give the central star depth.
      if (detail) {
        for (let i = 0; i < 24; i++) {
          const a = i * Math.PI / 12;
          const d = Math.min(51 / Math.abs(Math.cos(a)), 82 / Math.abs(Math.sin(a)));
          g.save();
          g.rotate(a);
          path([[0, 0], [d, -1], [d, 1]], "#5ae8fa70");
          g.restore();
        }
        for (const r of [37, 42]) {
          g.beginPath();
          g.arc(0, 0, r, 0, 2 * Math.PI);
          g.strokeStyle = "#ffdf81bb";
          g.lineWidth = 1.8;
          g.stroke();
        }
      }
      for (const angle of small ? [0, 2, 4, 6] : [1, 3, 5, 7, 0, 2, 4, 6]) {
        g.save();
        g.rotate(angle * Math.PI / 4);
        const length = angle % 2 ? 43 : angle % 4 ? 59 : 79;
        const width = small ? 22 : angle % 2 ? 12 : 18;
        path([[-width, 0], [0, -length], [width, 0]], "#ffba2c", "#713011", small ? 3 : 2);
        path([[0, -length], [0, 0], [-width, 0]], "#fffbd8");
        path([[0, -length], [width, 0], [0, 0]], gold);
        g.restore();
      }
      if (!small) {
        diamond(0, 0, 20, 31, "#703113");
        diamond(0, 0, 18, 28, "#fff5a4");
        diamond(0, 0, 14, 24, "#00a7ae");
        path([[0, -24], [-14, 0], [0, 7]], "#9efff8");
        path([[0, 7], [14, 0], [0, 24]], "#054780");
        diamond(0, -4, 6, 12, "#ffffff");
      } else {
        diamond(0, 0, 12, 20, "#fffdf6");
      }
      if (detail) {
        flare(-55, -85, 18);
        flare(43, 66, 12);
      }
    }
    g.restore();
  }
  return canvas;
}
