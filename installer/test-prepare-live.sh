#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
cat > "$tmp/bin/dpkg-deb" <<'EOF'
#!/bin/sh
case "$3" in Package) echo vantage;; Architecture) echo amd64;; *) exit 1;; esac
EOF
cat > "$tmp/bin/lb" <<'EOF'
#!/bin/sh
[ "$1" = config ]
printf '%s\n' "$@" > lb-arguments
EOF
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"
touch "$tmp/vantage.deb"
sh "$root/installer/prepare-live.sh" "$tmp/vantage.deb" "$tmp/build"
test -f "$tmp/build/config/packages.chroot/vantage.deb"
cmp "$root/installer/preseed.cfg" "$tmp/build/config/includes.installer/preseed.cfg"
if grep -qx -- "--debian-installer-preseedfile" "$tmp/build/lb-arguments"; then exit 1; fi
cmp "$root/installer/vantage.list.chroot" "$tmp/build/config/package-lists/vantage.list.chroot"
cmp "$root/installer/50-vantage.conf" "$tmp/build/config/includes.chroot/etc/lightdm/lightdm.conf.d/50-vantage.conf"
test -f "$tmp/build/config/hooks/live/0900-enable-timesync.hook.chroot"
grep -qx -- '--debian-installer' "$tmp/build/lb-arguments"
grep -qx -- 'live' "$tmp/build/lb-arguments"
if sh "$root/installer/prepare-live.sh" "$tmp/vantage.deb" "$tmp/build"; then
    echo "Existing build directory was accepted" >&2; exit 1
fi
if sh "$root/installer/prepare-live.sh" "$tmp/missing.deb" "$tmp/other"; then
    echo "Missing package was accepted" >&2; exit 1
fi
test ! -e "$tmp/other"
echo "PASS: mocked image preparation and rejection paths"
