# Linger logo

Source files for the Linger logo (December 2026). The app icons in `src-tauri/icons/` are exported from these.

| File | Use |
| --- | --- |
| `logo.svg` | Master app icon: a chunky double note on a cream tile, the second note head a vinyl record. Windows icons and sizes 48 px and up. |
| `logo-small.svg` | Simplified drawing for 16 to 32 px (no highlight, larger orange centre). |
| `logo-macos.svg`, `logo-macos-small.svg` | macOS versions on Apple's icon grid (824 px tile inside 1024). `icon.icns` adds a soft shadow under the tile. |
| `menu-bar-template.svg` | Monochrome macOS menu bar glyph (`menu-bar-template.png`, 44 px). The record centre is cut out. |
| `sidebar-record.svg` | The record logo in the app sidebar (`ui/index.html`). Its label uses `var(--accent)`, so it follows the theme; this file sets the Classic orange for viewing on its own. |

Colours: ink `#26272c`, cream `#fbf3e6`, orange `#e2652b`.
