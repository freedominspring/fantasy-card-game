// Verify the complete distribution before bundling either platform.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";
import { loadImage } from "@napi-rs/canvas";
const folder =
  process.argv[2] ?? fileURLToPath(new URL("./cards/", import.meta.url));
const { cards } = JSON.parse(
  readFileSync(new URL("../data/cards.json", import.meta.url)),
);
const files = readdirSync(folder).filter((f) => f.endsWith(".webp"));
if (cards.length !== 1000 || files.length !== cards.length)
  throw Error("Expected exactly 1,000 card faces");
const hashes = new Set();
for (const [i, card] of cards.entries()) {
  if (
    card.id !== String(i + 1).padStart(4, "0") ||
    !card.description.trim() ||
    !card.image_idea.trim()
  )
    throw Error("Incomplete definition at " + (i + 1));
  const file = join(folder, card.id + ".webp");
  const bytes = readFileSync(file);
  const hash = createHash("sha256").update(bytes).digest("hex");
  if (hashes.has(hash)) throw Error("Duplicate face: " + file);
  hashes.add(hash);
  if (bytes.toString("ascii", 8, 12) !== "WEBP")
    throw Error("Wrong format: " + file);
  const image = await loadImage(bytes);
  if (image.width !== 375 || image.height !== 525)
    throw Error("Wrong dimensions: " + file);
}
console.log(
  "Verified 1,000 distinct 375 × 525 WebP faces and all descriptions and illustration briefs.",
);
