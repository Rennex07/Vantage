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
grep -qx 'greeter-session=vantage-greeter' "$tmp/build/config/includes.chroot/etc/lightdm/lightdm.conf.d/50-vantage.conf"
test -f "$tmp/build/config/hooks/live/0900-enable-timesync.hook.chroot"
test -x "$tmp/build/config/hooks/live/0950-vantage-splash.hook.chroot"
cmp "$root/installer/60-vantage-splash.cfg" "$tmp/build/config/includes.chroot/etc/default/grub.d/60-vantage-splash.cfg"
cmp "$root/session/plymouth/vantage/vantage.plymouth" "$tmp/build/config/includes.chroot/usr/share/vantage/plymouth/vantage/vantage.plymouth"
cmp "$root/session/plymouth/zz-vantage-plymouth" "$tmp/build/config/includes.chroot/usr/share/vantage/plymouth/zz-vantage-plymouth"
grep -qx -- 'boot=live components splash' "$tmp/build/lb-arguments"
test -x "$tmp/build/config/hooks/live/1000-vantage-installer.hook.binary"
cmp "$root/installer/vantage-greeter.conf" "$tmp/build/config/includes.chroot/etc/lightdm/lightdm-gtk-greeter.conf"
for asset in localechooser-country.inc location.templates installer-path.sh installer-time-zone.sh 59vantage-apt-sources vantage-banner.png vantage-banner-dark.png; do
    cmp "$root/installer/$asset" "$tmp/build/config/installer-assets/$asset"
done
grep -qx -- '--debian-installer' "$tmp/build/lb-arguments"
grep -qx -- 'live' "$tmp/build/lb-arguments"
if sh "$root/installer/prepare-live.sh" "$tmp/vantage.deb" "$tmp/build"; then
    echo "Existing build directory was accepted" >&2; exit 1
fi
if sh "$root/installer/prepare-live.sh" "$tmp/missing.deb" "$tmp/other"; then
    echo "Missing package was accepted" >&2; exit 1
fi
test ! -e "$tmp/other"
# The QA profile is explicitly selected and cannot change the production profile.
test ! -e "$tmp/build/config/includes.chroot/usr/local/lib/vantage-qa"
grep -qx VANTAGE_EXPERIMENTAL "$tmp/build/lb-arguments"
sh "$root/installer/prepare-live.sh" "$tmp/vantage.deb" "$tmp/qa" --qa
cat "$root/installer/preseed.cfg" "$root/installer/qa-preseed.cfg" > "$tmp/expected-preseed"
cmp "$tmp/expected-preseed" "$tmp/qa/config/includes.installer/preseed.cfg"
cmp "$root/installer/qa-guest.sh" "$tmp/qa/config/includes.chroot/usr/local/lib/vantage-qa/check-guest"
test -x "$tmp/qa/config/includes.chroot/usr/local/lib/vantage-qa/check-guest"
grep -qx VANTAGE_QA "$tmp/qa/lb-arguments"
# Explicit allowlist: no unattended storage/account decisions or shell execution.
if ! awk '!/^#/ && NF && ($1 != "d-i" || $2 !~ /^(debian-installer\/locale|keyboard-configuration\/xkb-keymap|netcfg\/get_hostname|netcfg\/get_domain|time\/zone|clock-setup\/ntp)$/) { bad=1 } END { exit bad }' "$tmp/expected-preseed"; then
    echo "Unexpected QA preseed key" >&2; exit 1
fi
if sh "$root/installer/prepare-live.sh" "$tmp/vantage.deb" "$tmp/invalid" --unknown; then
    echo "Unknown profile accepted" >&2; exit 1
fi
test ! -e "$tmp/invalid"
apt_hook="$tmp/build/config/installer-assets/59vantage-apt-sources"
apt_dir="$tmp/installed/etc/apt"
mkdir -p "$apt_dir"
disc='deb cdrom:[Vantage installer]/ trixie main non-free-firmware'
printf '%s\n' "$disc" > "$apt_dir/sources.list"
sh "$apt_hook" "$tmp/installed"
grep -Fxq "# $disc" "$apt_dir/sources.list"
debian_sources="$apt_dir/sources.list.d/debian.sources"
grep -Fxq 'Suites: trixie trixie-updates' "$debian_sources"
grep -Fxq 'Suites: trixie-security' "$debian_sources"
test "$(grep -Fxc 'Signed-By: /usr/share/keyrings/debian-archive-keyring.gpg' "$debian_sources")" -eq 2
cp "$debian_sources" "$tmp/expected-debian.sources"
sh "$apt_hook" "$tmp/installed"
cmp "$tmp/expected-debian.sources" "$debian_sources"
test "$(cat "$apt_dir/sources.list")" = "# $disc"

apt_dir="$tmp/installed-with-mirror/etc/apt"
mkdir -p "$apt_dir"
mirror='deb [arch=amd64] https://mirror.example/debian trixie main'
printf '%s\n' "$disc" "$mirror" > "$apt_dir/sources.list"
sh "$apt_hook" "$tmp/installed-with-mirror"
grep -Fxq "$mirror" "$apt_dir/sources.list"
grep -Fxq "# $disc" "$apt_dir/sources.list"
test ! -e "$apt_dir/sources.list.d/debian.sources"
echo "PASS: mocked image preparation, QA isolation, rejection paths and installed APT sources"
