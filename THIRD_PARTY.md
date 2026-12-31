# Third-party parts

What in this repository isn't SulphurS16's own, where it came from and under which license. The
launcher itself is under the GNU General Public License, version 3 or later (`LICENSE`), and each license here goes
with that.

| Part | Where | From | License |
| --- | --- | --- | --- |
| Inter 4.1 (the font of every text) | `assets/fonts/InterVariable.ttf` | https://github.com/rsms/inter, release v4.1, `Inter-4.1.zip` (SHA-256 `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e`), unchanged | SIL Open Font License 1.1, `assets/fonts/Inter-LICENSE.txt` |
| Phosphor Icons 2.1.2 (the icons) | `assets/fonts/Phosphor.ttf`, `assets/fonts/Phosphor-Fill.ttf` | https://github.com/phosphor-icons/web, tag v2.1.2, `src/regular` and `src/fill`, unchanged | MIT, `assets/fonts/Phosphor-LICENSE.txt` |
| wgpu-hal 30.0.2 (opens the graphics card), changed: it only opens the card it is told to | `vendor/wgpu-hal` | https://crates.io/crates/wgpu-hal/30.0.2, part of https://github.com/gfx-rs/wgpu. What was changed is in `vendor/README.md` | MIT or Apache-2.0, `vendor/wgpu-hal/LICENSE.MIT` and `LICENSE.APACHE` |

The other libraries the program is built with come from crates.io and are named with their exact versions in
`Cargo.lock`. `deny.toml` lists the licenses they may have, and cargo-deny checks them. Three of them bring C code
that is built into the program: SDL 3.4.22 with hidapi for controllers (`sdl3-src`, Zlib and BSD), Zstandard for game
archives (`zstd-sys`, BSD) and AWS-LC for secure connections (`aws-lc-sys`, ISC, Apache-2.0 and others). All license
texts are in the `licenses` folder of each release.

SulphurS16's own, from other projects of theirs:
- The names of the ports' settings, what they can be, what they do, and most of their translations (`i18n/*.txt`,
  `catalog/*/port.toml`) are from the five ports (`crates/config/src` in ISS-Port, IFL-Port, SOTC-Port and TLG-Port,
  `crates/dsconfig/src` in Regaliant), which are under the same license.
- The pictures in `catalog/` are screenshots taken in each port.

DLSS is NVIDIA's and not part of the launcher. It is fetched from https://github.com/NVIDIA/DLSS for ports that can use
it, once the player accepts NVIDIA's license.
