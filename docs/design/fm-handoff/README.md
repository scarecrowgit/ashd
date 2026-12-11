# ashd-fm — developer handoff

| path | what |
|---|---|
| `SPEC.md` | the full spec: layout, sizes, components, states, Quick Look, keys, motion, a11y |
| `tokens/tokens.json` | design tokens for all 5 themes (source of truth) |
| `tokens/tokens.css` | CSS custom properties; `data-theme="ash|ink|midnight|moss|dusk"` |
| `tokens/tokens.scss` | the same as SCSS maps (for AGS / GTK CSS pipelines) |
| `prototype/index.html` | **interactive** main screen: click a row, `space` Quick Look, `↑↓`, `f`, `esc`, list / grid toggle, editable path |
| `prototype/states.html` | empty / error / loading / rename / selection / drag / key-hint states |
| `prototype/dialogs.html` | jobs panel, conflict dialog, context menus |

Open the prototype files straight in a browser; nothing needs installing. They load the fonts from Google Fonts, and the theme switcher is in the top bar.

The prototype runs on a ~120-line template runtime (`dc-lite`, inlined in each page) and uses fake data. Treat it as a pixel and behaviour reference, not as code to ship. Every colour, font and radius in it is a `var(--token)`.

Default theme: **Ash**.
