#!/usr/bin/env bash
# Install TXD Manager on Linux: system libraries, then either a source build
# or the bundled x86_64 binary. The app lands in ~/.local/bin and the menu.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NAME="txd-manager"
PREBUILT="${ROOT}/dist/txd-manager-linux-x86_64"
INSTALL_DIR="${HOME}/.local/bin"
DESKTOP_DIR="${HOME}/.local/share/applications"
MIN_RUST="1.95"

usage() {
    cat <<EOF
Usage: ./install.sh [build|prebuilt]

  build      compile TXD Manager on this machine
  prebuilt   install dist/txd-manager-linux-x86_64

With no argument the script asks which one you want.
EOF
}

say() {
    printf '%s\n' "$*" >&2
}

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

have() {
    command -v "$1" >/dev/null 2>&1
}

rust_is_new_enough() {
    have rustc || return 1
    local ver
    ver="$(rustc --version | awk '{print $2}')"
    [[ "$(printf '%s\n' "$MIN_RUST" "$ver" | sort -V | head -n 1)" == "$MIN_RUST" ]]
}

pkg_installed() {
    local pkg="$1"
    if have pacman; then
        pacman -Q "$pkg" >/dev/null 2>&1
    elif have dpkg; then
        dpkg -s "$pkg" >/dev/null 2>&1
    elif have rpm; then
        rpm -q "$pkg" >/dev/null 2>&1
    else
        return 1
    fi
}

install_pkgs() {
    local missing=()
    local pkg
    for pkg in "$@"; do
        pkg_installed "$pkg" || missing+=("$pkg")
    done
    if ((${#missing[@]} == 0)); then
        return 0
    fi
    say "Installing: ${missing[*]}"
    if ! have sudo; then
        die "these packages are missing and sudo is not available: ${missing[*]}"
    fi
    if have pacman; then
        sudo pacman -S --needed --noconfirm "${missing[@]}"
    elif have apt-get; then
        sudo apt-get update
        sudo apt-get install -y "${missing[@]}"
    elif have dnf; then
        sudo dnf install -y "${missing[@]}"
    else
        die "install these packages yourself, then run the script again: ${missing[*]}"
    fi
}

runtime_packages() {
    if have pacman; then
        install_pkgs vulkan-icd-loader libxkbcommon wayland libxcb xdg-desktop-portal
    elif have apt-get; then
        install_pkgs libvulkan1 libxkbcommon0 libwayland-client0 libxcb1 xdg-desktop-portal
    elif have dnf; then
        install_pkgs vulkan-loader libxkbcommon wayland-libs libxcb xdg-desktop-portal
    else
        say "Could not detect pacman, apt, or dnf."
        say "Install a Vulkan loader, libxkbcommon, Wayland, libxcb, and xdg-desktop-portal, then continue."
    fi
}

build_packages() {
    if have pacman; then
        install_pkgs base-devel pkgconf vulkan-headers
    elif have apt-get; then
        install_pkgs build-essential pkg-config libxkbcommon-dev libwayland-dev libvulkan-dev libxcb1-dev
    elif have dnf; then
        install_pkgs gcc make pkgconf-pkg-config libxkbcommon-devel wayland-devel vulkan-loader-devel libxcb-devel vulkan-headers
    else
        say "Install a C compiler, pkg-config, and the Wayland, xkbcommon, and Vulkan development files before building."
    fi
}

ensure_rust() {
    if rust_is_new_enough; then
        say "Using $(rustc --version)"
        return 0
    fi
    say "Rust ${MIN_RUST} or newer is required."
    if ! have curl; then
        if have pacman; then
            install_pkgs curl
        elif have apt-get; then
            install_pkgs curl ca-certificates
        elif have dnf; then
            install_pkgs curl ca-certificates
        else
            die "install curl, then run the script again"
        fi
    fi
    say "Installing Rust with rustup."
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
    # shellcheck disable=SC1091
    source "${HOME}/.cargo/env"
    rust_is_new_enough || die "rustup finished, but rustc is still older than ${MIN_RUST}"
}

build_from_source() {
    ensure_rust
    build_packages
    say "Building TXD Manager. The first release build compiles wgpu and takes a few minutes."
    (cd "$ROOT" && cargo build --release)
    [[ -x "${ROOT}/target/release/${NAME}" ]] || die "the build finished without target/release/${NAME}"
    install_binary "${ROOT}/target/release/${NAME}"
}

install_prebuilt() {
    [[ "$(uname -m)" == "x86_64" ]] || die "the prebuilt binary is only for x86_64"
    [[ -f "$PREBUILT" ]] || die "missing ${PREBUILT}. Run ./install.sh build instead."
    install_binary "$PREBUILT"
}

install_binary() {
    local source="$1"
    local mime_dir="${HOME}/.local/share/mime"
    mkdir -p "$INSTALL_DIR" "$DESKTOP_DIR" "${mime_dir}/packages"
    install -m 755 "$source" "${INSTALL_DIR}/${NAME}"
    cat >"${DESKTOP_DIR}/${NAME}.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=TXD Manager
GenericName=TXD editor
Comment=Edit GTA RenderWare texture dictionaries
Exec=${INSTALL_DIR}/${NAME} %f
Terminal=false
Categories=Graphics;
MimeType=application/x-renderware-txd;
StartupNotify=true
EOF
    cat >"${mime_dir}/packages/${NAME}.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-renderware-txd">
    <comment>RenderWare texture dictionary</comment>
    <glob pattern="*.txd"/>
  </mime-type>
</mime-info>
EOF
    if have update-mime-database; then
        update-mime-database "$mime_dir" >/dev/null 2>&1 || true
    fi
    if have update-desktop-database; then
        update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true
    fi
    if have xdg-mime; then
        xdg-mime default "${NAME}.desktop" application/x-renderware-txd || true
    fi
    say "Installed ${INSTALL_DIR}/${NAME}"
    say "A TXD Manager entry was added to the application menu."
    say "Double-clicking a .txd file opens that file."
    case ":${PATH}:" in
        *":${INSTALL_DIR}:"*) ;;
        *) say "Add ${INSTALL_DIR} to PATH if the command is not found from a terminal." ;;
    esac
}

choose_mode() {
    local answer
    say "How should TXD Manager be installed?"
    say "  1) Build it on this machine"
    say "  2) Use the prebuilt binary"
    read -r -p "Choice [1/2]: " answer
    case "$answer" in
        1|build) printf 'build\n' ;;
        2|prebuilt) printf 'prebuilt\n' ;;
        *) die "choose 1 or 2" ;;
    esac
}

main() {
    local mode="${1:-}"
    [[ "$(uname -s)" == "Linux" ]] || die "TXD Manager runs on Linux"
    case "$mode" in
        -h|--help|help) usage; exit 0 ;;
        build|--build) mode="build" ;;
        prebuilt|--prebuilt) mode="prebuilt" ;;
        "")
            [[ -t 0 ]] || die "pass build or prebuilt when there is no terminal"
            mode="$(choose_mode)"
            ;;
        *) usage; exit 1 ;;
    esac

    runtime_packages
    if [[ "$mode" == "build" ]]; then
        build_from_source
    else
        install_prebuilt
    fi
}

main "$@"
