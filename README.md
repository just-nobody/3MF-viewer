# 3MF Viewer

A tiny, portable 3MF viewer for Windows that opens instantly and shows all objects from every plate in full color, with simple mouse controls to rotate, pan and zoom.

![3MF Viewer showing objects from a 3MF project](ss.png)

## Features

- Single executable of about 800 KB, no installation
- Shows the objects from all plates at once, in their original positions
- Reads filament, part and painted colors from Bambu Studio / Orca Slicer projects, plus standard 3MF colors
- Redraws only when something changes, so it uses practically no CPU while idle
- No menus, buttons or slicer settings: just the model

Image textures are not supported.

## Usage

Run `3mf-viewer.exe` and pick a file, drop a `.3mf` file onto the executable, or set it as the default app for `.3mf` files.

| Input | Action |
|---|---|
| Left mouse button + drag | Rotate |
| Right mouse button + drag | Pan |
| Mouse wheel | Zoom |
| `Esc` or `Alt+F4` | Close |

Requires 64-bit Windows 10 or 11 and a graphics driver with OpenGL support.

## Building

### 1. Install Rust

Download `rustup-init.exe` (x64) from [rustup.rs](https://rustup.rs) and run it in PowerShell from the download folder:

```powershell
.\rustup-init.exe --default-host x86_64-pc-windows-gnu --profile minimal
```

The GNU toolchain is enough on its own; Visual Studio is not needed.

### 2. Run the build script

From the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Rust "$env:USERPROFILE\.cargo"
```

`-Rust` is the path to your Rust folder. If it is omitted, or Rust is not found there, the script asks for the path. The first build needs an internet connection to download the libraries.

The script compiles the project, embeds `icon.png` (must be a 256×256 PNG) and creates `3mf-viewer.exe` in the project folder.

### Building without the script

```powershell
cargo build --release --locked
```

This creates `target\release\viewer3mf.exe` without the icon.

### Required files

`src\`, `Cargo.toml`, `Cargo.lock`, `build.ps1` and `icon.png`. Keep `Cargo.lock`: some newer library versions need extra build tools.

## Built with

[three-d](https://github.com/asny/three-d), [winit](https://github.com/rust-windowing/winit), [quick-xml](https://github.com/tafia/quick-xml), [zip](https://github.com/zip-rs/zip2) and [rfd](https://github.com/PolyMeilex/rfd).
