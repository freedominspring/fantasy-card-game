# Base set art review for 0.8.0

Cards 0001–0512 were extracted from the 0.7.0 Windows pre-release after checking the ZIP against the published checksum. The first 512 rows of the new face manifest match those files byte for byte.

Cards 0513–1000 use original AI-generated illustration sheets made from the scene briefs and the style guide. A visual pass covered the sheets before distribution. The artist review focused on silhouettes, legibility at card size, anatomy, props, visible text and tile separation. The card composer supplies names, costs, rules, keywords, equip costs, rarity, supply and combat stats from the database. Four combat-only spells use the corrected Reply timing.

| Cards | Review action |
| --- | --- |
| 0530, 0539 | Replaced repeated scenes with a crescent wraith and abandoned lantern. |
| 0555, 0560, 0567, 0569, 0576, 0582, 0585, 0591, 0594, 0603, 0611, 0614, 0623, 0627 | Replaced unclear undead hands and claws with new silhouettes and portraits. |
| 0644, 0709, 0731, 0736, 0755, 0757 | Reworked the drum, weapons, rider, alchemist, scout and slinger for clearer props and anatomy. |
| 0784, 0788, 0839, 0858, 0872, 0880, 0912 | Replaced repeated poses, unclear gauntlets and hard-to-read gestures. Used a separate painting for 0788 after the second review. |
| 0958, 0964, 0975 | Replaced the faerie, ghoul and amulet for clearer silhouettes and subject matching. |

Several related spells and units share descriptions, costume designs, settings or poses. A visual pass cannot rule out every illustration defect. Publisher approval, full-size art direction review and real-device readability checks are still open.

Run `node art/check.mjs assets/cards` and `(cd assets/cards && sha256sum -c ../../art/SHA256SUMS)` to check a local installation.
