# Third-party parts

What in this repository isn't SulphurS16's own, where it came from and under which license. The
launcher itself is under the GNU General Public License, version 3 or later (`LICENSE`).

| Part | Where | From | License |
| --- | --- | --- | --- |
| Inter 4.1 (the font of every text) | `assets/fonts/InterVariable.ttf` | https://github.com/rsms/inter, release v4.1, `Inter-4.1.zip` (SHA-256 `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e`), unchanged | SIL Open Font License 1.1, `assets/fonts/Inter-LICENSE.txt` |
| Phosphor Icons 2.1.2 (the icons) | `assets/fonts/Phosphor.ttf`, `assets/fonts/Phosphor-Fill.ttf` | https://github.com/phosphor-icons/web, tag v2.1.2, `src/regular` and `src/fill`, unchanged | MIT, `assets/fonts/Phosphor-LICENSE.txt` |

The libraries the program is built with come from crates.io and are named with their exact versions in
`Cargo.lock`. `deny.toml` lists the licenses they may have, and cargo-deny checks them. Their license
texts go into the `licenses` folder of each release, written by cargo-about.

The pictures in `catalog/` are SulphurS16's own: `catalog/regaliant/logo.png` is Regaliant's logo, from
its repository, and each port's `page.jpg` and `card.jpg` are screenshots taken in that port.
