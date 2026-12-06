# Windows font license inputs

These files are copied verbatim from the `fonts/` directory of the
`epaint_default_fonts` 0.38.0 crate, which `eframe` 0.38.0 pulls in through
its `default_fonts` feature:

    https://github.com/emilk/egui/tree/main/crates/epaint_default_fonts

They are explicit generation inputs for `scripts/generate-windows-notices`.
The script verifies each SHA-256 against `manifest.json` and reproduces the
texts in the generated notice. Font binaries are not copied into this
directory.

| File | License | Font software | Embedded by the current Windows build? |
| --- | --- | --- | --- |
| `Hack-Regular.txt` | MIT AND Bitstream Vera License | Hack-Regular.ttf | Yes |
| `UFL.txt` | Ubuntu-font-1.0 | Ubuntu-Light.ttf | Yes |
| `emoji-icon-font-mit-license.txt` | MIT | egui-icons.ttf (subset), emoji-icon-font.ttf | egui-icons.ttf yes; the full emoji font only with `monochrome_emoji_fonts` |
| `OFL.txt` | OFL-1.1 | NotoEmoji-Regular.ttf | No; `monochrome_emoji_fonts` is not enabled |

The current desktop feature set is `eframe` with `glow` and `default_fonts`
and no `monochrome_emoji_fonts`. That embeds Hack, Ubuntu Light, and the
five-glyph `egui-icons.ttf` subset. The full Noto Emoji and emoji-icon fonts
are not embedded, but their license files are kept here so that enabling the
feature later does not silently drop a notice.

To refresh these files, unpack the pinned crate from the local Cargo cache and
copy the four files again, then update `manifest.json` with the new SHA-256
values. Do not edit the license texts.
