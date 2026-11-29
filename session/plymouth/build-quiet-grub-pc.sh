#!/bin/sh
# Build Debian's patched legacy BIOS GRUB with quiet boot enabled.
# This deliberately does not install anything or write to a boot device.
set -eu

if [ "$(id -u)" -eq 0 ]; then
    echo "Build as a regular user, not root." >&2
    exit 1
fi
if [ "$(dpkg --print-architecture)" != amd64 ]; then
    echo "This helper targets Debian amd64 hosts and i386-pc GRUB." >&2
    exit 1
fi
for tool in apt-get dpkg-query dpkg-checkbuilddeps python3 make; do
    command -v "$tool" >/dev/null || { echo "Missing tool: $tool" >&2; exit 1; }
done
version=$(dpkg-query -W -f='${source:Version}' grub-pc-bin)
test -n "$version"
work=$(mktemp -d "${TMPDIR:-/tmp}/vantage-quiet-grub.XXXXXXXX")
printf 'Build workspace: %s\nDebian source version: %s\n' "$work" "$version"
cd "$work"
# Requires matching authenticated deb-src indexes; never fall back to an
# arbitrary upstream version or to a binary from another distribution.
apt-get source --only-source "grub2=$version"
set -- grub2-*/
[ "$#" -eq 1 ] && [ -f "$1/debian/rules" ] || {
    echo "Expected one unpacked Debian grub2 source directory." >&2
    exit 1
}
cd "$1"
[ "$(dpkg-parsechangelog -SVersion)" = "$version" ] || {
    echo "Source version mismatch." >&2
    exit 1
}
test -f debian/patches/maybe-quiet.patch
dpkg-checkbuilddeps
# Enable only the quiet compile-time option, not Ubuntu's other boot defaults.
python3 - <<'PY'
from pathlib import Path
p = Path("debian/rules")
s = p.read_text()
anchor = "\n# Secure Boot\n"
if s.count(anchor) != 1 or "--enable-quiet-boot" not in s:
    raise SystemExit("Unknown Debian build rules; refusing to patch")
p.write_text(s.replace(anchor, "\nconfflags += --enable-quiet-boot\n" + anchor))
PY
export DEB_BUILD_OPTIONS="${DEB_BUILD_OPTIONS:-parallel=2}"
# Debian's autoreconf step incorporates its downstream patches and extras.
debian/rules override_dh_autoreconf
debian/rules build/grub-pc
build="$PWD/obj/grub-pc"
grep -Eq '^#define[[:space:]]+QUIET_BOOT[[:space:]]+1([[:space:]]|$)' "$build/config.h"
for f in boot.img diskboot.img kernel.img normal.mod moddep.lst; do
    test -s "$build/grub-core/$f"
done
printf '%s\n' "$version" > "$work/source-version.txt"
printf 'Quiet BIOS build completed: %s\n' "$build"
printf 'No bootloader installed. Test on a recoverable VM before deployment.\n'
