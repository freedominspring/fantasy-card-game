# Fantasy card art style

Status: proposal for Tim's approval. Only six sample cards have been illustrated.

The design page specifies hand-painted classic storybook fantasy with visible brushwork, grounded materials, clear thumbnail silhouettes, and consistent faction palettes. It excludes photorealism, anime, 3D renders, and embedded text. This document makes that direction concrete. The style is original and does not imitate a specific artist.

## Reusable prompt prefix

Use this exact prefix for every illustration:

<!-- STYLE_PREFIX_START -->
```text
Original hand-painted early-1990s classic fantasy storybook illustration, traditional gouache and oil paint on textured illustration board, visible expressive brushstrokes and dry-brush details, realistic grounded proportions and materials, warm directional key light from the upper left, soft cool fill light, gentle rim light separating the subject, rich but slightly muted pigments, deep colored shadows, atmospheric depth, bold readable silhouette, a single cohesive landscape scene at 4:3 with the main subject centered and fully contained within the middle 80 percent, full-bleed artwork with no border. Absolutely no text, letters, numbers, runes, signatures, watermarks, logos, cards, or frames. Not photorealistic, not anime, not a 3D render.
```
<!-- STYLE_PREFIX_END -->

## Prompt construction

Join, with spaces: the prefix + the faction palette + "Scene: " + the card's `image_idea` (fall back to `suggested_image_idea` if empty). Run `python3 /workspace/fantasy-card-game/art/compose_cards.py --ids 0001 --print-prompts` to print the assembled prompts.

Generate at 4:3. The art window is 682 × 512 px, almost exactly 4:3; the composer center-crops only the small difference. Save separate art files as `art/illustrations/<id>.png` (or .jpg/.webp). A card's `art_file`, if set, takes priority and is resolved relative to the directory containing cards.json.

For consistency, optionally attach `art/illustrations/0001.jpg` as a style reference and tell the generator to match only its brushwork, lighting, and paint texture, not its subject or palette. Do not use another card's reference if it causes the subject to leak into the new image.

## Factions

| Faction | Art palette | Frame colors (dark / main / light) | Original Essence icon |
|---|---|---|---|
<!-- PALETTE_START -->
| Verdant (V) | Verdant palette: deep pine green, moss green, fresh leaf green, warm brown bark, and small pale-gold highlights. | #173D29 / #2F6B3E / #6D9B55 | Three-leaf sprout on a pointed leaf-shaped badge |
| Frost (F) | Frost palette: deep slate blue, steel blue, pale ice blue, snow white, and small touches of cool gray. | #17364F / #376F96 / #8FBFD8 | Six-armed frost crystal on a hexagonal badge |
| Shadow (S) | Shadow palette: ink-black, deep indigo, muted plum, smoky violet, and small warm amber accents; keep the subject clearly readable. | #21182F / #503765 / #8A689E | Almond-shaped eye on a badge with a pointed bottom |
| Ember (E) | Ember palette: burnt umber, terracotta red, rust orange, sandy ochre, and golden flame highlights. | #57231A / #A34728 / #D98545 | Forked flame on a five-sided badge |
| Dawn (D) | Dawn palette: warm ivory, honey gold, pale sky blue, soft green, and small accents of royal blue. | #6B4D1D / #C7A45D / #F0DDA5 | Five-ray rising sun on a rounded arch badge |
| Colorless | Colorless palette: warm gray, aged pewter, silver, walnut brown, and soft champagne highlights, with only faint colors in magical light. | #34383C / #6B7073 / #A9ADAE | Faceted neutral stone on a square badge |
<!-- PALETTE_END -->

Dual-faction cards use both palettes in roughly equal measure and a diagonally split frame. The two factions are stored as a space-separated value such as `Verdant Shadow`.

## Card frame

750 × 1050 px (5:7), with transparent rounded corners. This is an original frame with chamfered plates, brass inlays, and angular corner clasps. All four card types use the same layout.

| Area | Coordinates (x0, y0, x1, y1) |
|---|---|
| Name and Essence cost | 34, 34, 716, 120 |
| Illustration | 34, 132, 716, 644 |
| Type and rarity | 34, 656, 716, 706 |
| Rules | 34, 716, 716, 922 |
| Collector number, faction, and Soldier stats | 34, 932, 716, 1016 |

- Lands have no cost, so the cost area stays empty.
- Rules include separately stored keywords and Equip costs. Soldiers alone show Attack and Health.
- Explicit flavor text is printed when available. Otherwise, the card's description (or suggested description) is used as optional italic flavor text if it fits. Overly long optional descriptions are dropped before game rules are shortened.
- Rarity icons follow the design page: Folk circle, Choice diamond, Renowned shield, Crown star. Basic Lands use a small triangle.
- Essence icons are drawn by code. Generic costs and X use plain octagonal tokens. Hybrid costs are split between their two factions.
- All text is drawn by the composer, so rules changes only require recomposing the existing illustration.

## Composing cards

```bash
cd /workspace/fantasy-card-game/art
python3 compose_cards.py --ids 0001 0003 0005 0016 0018 0058 --contact-sheet
python3 compose_cards.py --all --check
python3 compose_cards.py --ids 0002 --print-prompts
python3 compose_cards.py --all --skip-missing --out /workspace/fantasy-card-game/art/finished
```

Use `--cards`, `--art-dir`, and `--out` to change paths. The default contact sheet has three columns; change this with `--contact-columns`. The script does not modify cards.json.

## Fonts

Cinzel (titles), Alegreya (rules and labels), and Liberation Serif (cost, collector, and stat numbers), all under the SIL Open Font License 1.1. Bundled copies and licenses are in `art/fonts/`.

## Review checklist

Check each image for unwanted lettering, malformed faces, extra limbs or fingers, cropped subjects, and a different rendering style. Reject and regenerate anything that fails before composing the final card.
- Supply mark: the bottom bar shows an original stacked-copies icon followed by Supply: N, read from supply_cap in cards.json. It sits on the right of the collector/faction panel, next to the collector number. Basic lands, whose supply_cap is null, show Unlimited and an infinity sign.


---

## Mandatory AI Illustration Audit Checklist

Every illustration must be visually inspected before framing and before committing to Git LFS. Never commit un-audited or draft generations.

**Check every image for:**
1. **Hands & fingers:** Exact 5-finger hands; no 6-finger hands, fused fingers, or extra hands/arms (e.g., three-handed wraiths).
2. **Limbs & anatomy:** Correct wing/leg counts (no three-winged birds), natural joints, grounded feet (no characters floating off branches or ground).
3. **Weapons & props:** Straight, coherent blades/staves/bows; weapons gripped properly rather than fused into wrists.
4. **Zero embedded text:** No stray AI-generated gibberish or fake lettering on blades, scrolls, banners, or relics.
5. **Style & palette match:** Hand-painted storybook fantasy brushwork matching the faction palette — no photorealism, anime, or 3D renders.
6. **Git LFS discipline:** Commit only the final approved illustration **once**, compressed as `.webp` via Git LFS. Never commit intermediate retries or duplicate PNG/JPG/WebP copies.

### Production Audit Excerpt (`/workspace/fantasy-card-game/art/production/audit.md`)

```markdown
# Illustration audit

Every listed illustration was viewed directly. OK = no obvious AI errors; REDO = needs regeneration. Audit every new illustration before considering it finished.

Audited: 163. OK: 163. REDO: 0.

| ID | Problem | Verdict |
| --- | --- | --- |
| #0001 | No obvious errors. | OK |
| #0002 | No obvious anatomy errors; figures resemble goblins more than halflings, a subject mismatch only. | OK |
| #0003 | No obvious errors; tail shadow is intentional magic. | OK |
| #0004 | No obvious errors; soldier's armor is unusually bark-like but coherent. | OK |
| #0005 | No obvious errors. | OK |
| #0006 | No obvious errors. | OK |
| #0007 | No obvious anatomy errors; depicts a hooded figure rather than the empty Shadow Lands landscape (scene mismatch only). | OK |
| #0008 | Minor: two cloaks overlap at the shoulders; bow and figures read coherently. | OK |
| #0009 | No obvious errors. | OK |
| #0010 | Engraved lines are abstract intersecting diamond patterns rather than the requested stars; not readable text, and objects are coherent. | OK |
| #0011 | Originally flagged: Letters resembling 'FA' are engraved on the sword blade (illustration must contain no text). Fixed and re-audited. | OK |
| #0012 | Small carved alcoves and recessed panels on the tower read as architecture, not lettering; no obvious errors. | OK |
| #0013 | Originally flagged: Wraith has three distinct clawed hands, two extending from its left side. Fixed and re-audited. | OK |
| #0014 | Crouching troll is somewhat bulky and occluded, but face, hands, feet, and bridge remain coherent. | OK |
```
