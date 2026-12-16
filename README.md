# TXD Manager

Native Linux editor for RenderWare `.txd` texture dictionaries used by GTA III, Vice City, and San Andreas on PC.

It opens a dictionary, previews every PC texture (including DXT and palettes), and lets you rename, replace, add, remove, and export them. Textures you replace are written back as uncompressed 32-bit with a generated mip chain. Everything else — including console textures — is saved byte for byte.

## Install

```bash
git clone https://github.com/majomkenyerfa/TXD-MANAGER.git
./install.sh
```

The script asks whether to compile on this machine or install the bundled x86_64 binary in `dist/`. It installs the shared libraries the window and the file dialog need, copies `txd-manager` to `~/.local/bin`, and adds an application menu entry. Open it from the menu, or run `txd-manager`.

```bash
./install.sh build
./install.sh prebuilt
```

Building needs Rust 1.95 or newer. The first release build compiles wgpu and takes a few minutes. eframe is vendored in `vendor/eframe` (0.37). The window needs a GPU driver that wgpu can use (Vulkan or GL), and either X11 or Wayland.

## What it edits

| Game | Platform in the file |
| --- | --- |
| GTA III, Vice City | Direct3D 8 |
| GTA San Andreas | Direct3D 9 |

Preview covers A8R8G8B8, X8R8G8B8, R5G6B5, A1R5G5B5, X1R5G5B5, A4R4G4B4, L8, A8L8, paletted, DXT1, DXT3, and DXT5. The inspector can resize a texture, convert it between those formats, rebuild or clear mipmaps, and change filter, wrap mode, and D3D8/D3D9. Import accepts PNG and JPEG.

Open, save, import, and export use the system file dialog. It starts in the folder of the last TXD you opened. That path, the file, and the selected texture are stored in `$XDG_DATA_HOME/txd-manager/session.json`, or `~/.local/share/txd-manager/session.json`. The next launch opens that dictionary again, unless a file was passed on the command line or opened from the file manager — that file is opened instead.

Drop a `.txd` onto the window to open it. Drop a PNG onto a selected texture to replace it, or drop one with nothing selected to add it.

**Batch** walks a folder. Export writes a PNG for every texture (flat, prefixed with the TXD name, or one folder per TXD). Convert rewrites every TXD into the chosen format and platform. Build turns each folder of PNG/JPEG files into one TXD.

The preview can switch to a rotatable plane or box. **Log** (F7) keeps the status history and batch messages.
