# Apus icon

Use `apus.svg` for the full-color app icon at 32 px and above. Its 128-unit
grid includes a 6-unit inset. Preserve the space between the lower wing and
the cursor so the silhouette still reads as a terminal prompt.

| Source | Use |
| --- | --- |
| `apus-16.svg` | 16 px, flat fills and a one-pixel cursor |
| `apus-24.svg` | 24 px, flat fills and a two-pixel cursor |
| `apus-symbolic.svg` | Theme-colored glyph without a tile |

Run `sh icons/export.sh` from the repository root with librsvg and ImageMagick 7.
Commit the regenerated PNGs and the straight RGBA buffer together. The window
uses the 64 px buffer, the READMEs use the 128 px PNG, and Linux packages
include both small PNGs and the scalable and symbolic SVGs.

Review changes at native sizes on light and dark backgrounds. Check that
the beak stays pointed, the two wings meet cleanly, and the cursor remains
separate from the bird. Check the symbolic glyph in a single color.
