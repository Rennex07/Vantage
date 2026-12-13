#!/bin/sh
# Build an installable Vantage package on Debian 13 amd64, as a regular user.
set -eu
repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
. /etc/os-release
[ "${ID:-}" = debian ] && [ "${VERSION_ID:-}" = 13 ] && [ "$(dpkg --print-architecture)" = amd64 ] || {
    echo "Build on Debian 13 amd64." >&2; exit 1;
}
[ "$(id -u)" -ne 0 ] || { echo "Build as a regular user." >&2; exit 1; }
[ "$#" -eq 1 ] || { echo "Usage: $0 OUTPUT_DIRECTORY" >&2; exit 1; }
mkdir -p "$1"
out=$(CDPATH= cd -- "$1" && pwd)
cd "$repo"
version="0.1.0~experimental+git$(git rev-parse --short=12 HEAD)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' HUP INT TERM
pkg="$tmp/package"
target=${CARGO_TARGET_DIR:-target}
cargo build --release --locked --no-default-features --bin vantage
install -Dm755 "$target/release/vantage" "$pkg/usr/bin/vantage-gles"
cargo build --release --locked --bins
install -Dm755 "$target/release/vantage" "$pkg/usr/bin/vantage"
install -Dm755 "$target/release/vantage-console" "$pkg/usr/bin/vantage-console"
install -Dm644 session/org.vantage.Notes.desktop "$pkg/usr/share/applications/org.vantage.Notes.desktop"
install -Dm644 session/org.vantage.Console.desktop "$pkg/usr/share/applications/org.vantage.Console.desktop"
install -Dm644 session/org.vantage.TaskManager.desktop "$pkg/usr/share/applications/org.vantage.TaskManager.desktop"
install -Dm644 assets/icons/org.vantage.TaskManager.svg "$pkg/usr/share/icons/hicolor/scalable/apps/org.vantage.TaskManager.svg"
install -Dm755 session/greeter/vantage-greeter "$pkg/usr/lib/vantage/vantage-greeter"
install -Dm644 session/greeter/vantage-greeter.desktop "$pkg/usr/share/xgreeters/vantage-greeter.desktop"
install -Dm644 session/greeter/greeter.css "$pkg/usr/share/vantage/greeter.css"
install -Dm644 assets/contours.png "$pkg/usr/share/vantage/greeter-background.png"
install -Dm644 session/pam/vantage-lock "$pkg/etc/pam.d/vantage-lock"
install -Dm644 LICENSE "$pkg/usr/share/doc/vantage/copyright"
install -Dm644 README.md "$pkg/usr/share/doc/vantage/README.md"
mkdir -p "$pkg/usr/share/wayland-sessions" "$pkg/DEBIAN" "$tmp/debian"
# Keep the manual /usr/local installation path unchanged in the source tree.
sed 's|/usr/local/bin/vantage|/usr/bin/vantage|g' session/vantage.desktop > "$pkg/usr/share/wayland-sessions/vantage.desktop"
cat > "$tmp/debian/control" <<'CONTROL'
Source: vantage
Section: x11
Priority: optional
Maintainer: Vantage contributors
Standards-Version: 4.7.0

Package: vantage
Architecture: amd64
Description: Vantage Wayland desktop
CONTROL
# Resolve actual ELF library dependencies on the target distribution.
deps=$(cd "$tmp" && dpkg-shlibdeps -O -e"$pkg/usr/bin/vantage" -e"$pkg/usr/bin/vantage-gles" -e"$pkg/usr/bin/vantage-console")
case "$deps" in shlibs:Depends=*) deps=${deps#shlibs:Depends=};; *) echo "Unexpected dependency output" >&2; exit 1;; esac
[ -n "$deps" ] || { echo "Empty ELF dependency list" >&2; exit 1; }
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: vantage
Version: $version
Architecture: amd64
Section: x11
Priority: optional
Maintainer: Vantage contributors
Depends: $deps, dbus-daemon, at-spi2-core, fonts-jetbrains-mono, fonts-inter-variable, thunar, network-manager, blueman, pavucontrol, pulseaudio-utils, pipewire-pulse, wireplumber, lxpolkit, power-profiles-daemon, libvulkan1, mesa-vulkan-drivers, libgl1-mesa-dri, libegl-mesa0, libpam-modules, tzdata, python3, python3-gi, python3-gi-cairo, gir1.2-gtk-3.0, gir1.2-lightdm-1
Recommends: lightdm, lightdm-gtk-greeter
Description: Vantage Wayland desktop for Debian 13
 Experimental compositor, shell, Settings and Console.
CONTROL
printf '%s\n' /etc/pam.d/vantage-lock > "$pkg/DEBIAN/conffiles"
desktop-file-validate "$pkg/usr/share/wayland-sessions/vantage.desktop"
desktop-file-validate "$pkg/usr/share/applications/org.vantage.Notes.desktop"
desktop-file-validate "$pkg/usr/share/applications/org.vantage.Console.desktop"
desktop-file-validate "$pkg/usr/share/applications/org.vantage.TaskManager.desktop"
desktop-file-validate "$pkg/usr/share/xgreeters/vantage-greeter.desktop"
artifact="$out/vantage_${version}_amd64.deb"
dpkg-deb --root-owner-group --build "$pkg" "$artifact"
printf '%s\n' "$artifact"
