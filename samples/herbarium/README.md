# Herbarium

One screen that uses no grid. Plant seeds, give them what they ask for, and spend the harvest in the tree.

| | Mouse or finger | Keys or gamepad |
|---|---|---|
| Plant | Drag a card into a pot, or click it | Choose the card |
| Care | Click a pot, then a petal of the ring | The same; left and right go around the ring |
| Learn | Click a node that a dotted branch reaches | The same |
| Give up | Click beside the ring | Escape |

What to copy from here:

- `ui/desk.html`: `<svg>` branches drawn from data, with buttons at free positions over them. The branch grows by `stroke-dashoffset`.
- Cards: `data-drag` on the card, `data-drop` with a selector on the pot. The fan is `rotate(calc(var(--at) * 7deg))`.
- The ring: rotated `<path>` petals that take the pointer only where they are drawn, and `nav-left`, `nav-right` around them. In the tree `nav-up`
  and `nav-down` follow the branches.
- The note: `perspective` with `rotateY`, and `clip-path` for the cut corner.
- `ui/plant.part`: a drawing with parameters, used on the cards and in the pots.

`scripts/Desk.cs` has the rules and hands the state to the markup. Font: Caladea, SIL Open Font License 1.1
(`fonts/LICENSE-Caladea.txt`).
