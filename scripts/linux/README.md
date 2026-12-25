# Ubuntu / Linux builds

NumTacStudio builds as a **`.deb`** package and an **AppImage** for Ubuntu
22.04+ on **x86_64 (`amd64`)** and **arm64**. The local build runs in an Ubuntu
22.04 Docker container, so the macOS host only needs Colima/Docker.

External scientific tools are deliberately **not bundled**: Quarto, OpenCode,
Python with Playwright/Chromium, `xdg-utils`, and optional `ssh`/`Rscript` are
installed on the Ubuntu machine and found through the app's tool path.

The Present deck's brand-neutral generic Quarto theme is embedded in the app
as a fallback, so a fresh Ubuntu install does not need a COLIBRI checkout. If
`NUMTAC_CERFACS_TEMPLATE` or a study-sibling `quarto-cerfacs` template is
available, that theme still takes precedence.

## Build with Colima (macOS)

Start Colima first (the default aarch64 VM is enough for arm64):

```bash
colima start
./scripts/linux/build-ubuntu.sh --arch arm64
```

Build x86_64 too:

```bash
./scripts/linux/build-ubuntu.sh --arch amd64
# or both sequentially
./scripts/linux/build-ubuntu.sh --arch all
```

On Apple Silicon, `amd64` containers need emulation in the Colima VM
(`--platform linux/amd64`). If emulation is unavailable, create an x86_64
profile and point `DOCKER_HOST` at it:

```bash
colima start --profile numtac-amd64 --arch x86_64
DOCKER_HOST="unix://$HOME/.colima/numtac-amd64/docker.sock" \
  ./scripts/linux/build-ubuntu.sh --arch amd64
```

Artifacts land under:

```text
dist-linux/
├── arm64/
│   ├── bundle/deb/*.deb
│   ├── bundle/appimage/*.AppImage
│   └── SHA256SUMS
└── amd64/
    └── ...
```

The script can also be run directly on an Ubuntu 22.04/24.04 host with Docker
installed; it uses the same `scripts/linux/Dockerfile`.

## Ubuntu runtime requirements

Install the package:

```bash
# Debian package (arm64 example; use amd64 on x86_64)
sudo apt install ./NumTacStudio_0.1.0_arm64.deb

# Or the self-contained AppImage (aarch64 example; use x86_64 on x86_64)
chmod +x NumTacStudio_0.1.0_aarch64.AppImage
./NumTacStudio_0.1.0_aarch64.AppImage
```

The `.deb` metadata declares its WebKit/GTK runtime libraries. For the app's
scientific workflow also install:

```bash
sudo apt install xdg-utils python3 python3-venv python3-pip
# Only if you run the AppImage instead of the .deb:
sudo apt install libfuse2
```

### External tools

The app resolves desktop-launched tools from `PATH` plus standard locations:
`~/.local/bin`, `~/.opencode/bin`, `~/bin`, `/opt/quarto/bin` and
`/usr/local/bin`.

- **Quarto** — install the official Linux `.deb` from quarto.org; it installs
  under `/opt/quarto/bin` (also linked from `/usr/local/bin` on typical installs).
- **OpenCode** — install to `~/.opencode/bin` or `~/.local/bin`.
- **Python + Playwright/Chromium** for Present PDF export:

  ```bash
  python3 -m venv ~/.venvs/numtac
  ~/.venvs/numtac/bin/pip install playwright
  ~/.venvs/numtac/bin/playwright install chromium
  ```

  The app looks for `~/.venvs/numtac/bin/python` automatically, or set
  `NUMTAC_PDF_PYTHON=/path/to/python`. `python3` on `PATH` is the final fallback.
- **Optional**: `ssh` for Slurm job submission and `Rscript` for R-based runs.

The desktop integration uses `xdg-open` to reveal plots and open exported PDFs.

## Build without Docker on Ubuntu

On Ubuntu 22.04 install the Tauri v2 prerequisites:

```bash
sudo apt update
sudo apt install -y build-essential curl wget file libssl-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
  librsvg2-dev libxdo-dev patchelf libfuse2 desktop-file-utils
curl -fsSL https://deb.nodesource.com/setup_22.x | sudo -E bash -
sudo apt install -y nodejs
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
npm ci
npm run tauri build -- --bundles deb,appimage
```

The Linux-specific Tauri settings live in `src-tauri/tauri.linux.conf.json`
(`deb` + `appimage` targets and PNG icons); macOS keeps its overlay titlebar
settings in `src-tauri/tauri.macos.conf.json`.
