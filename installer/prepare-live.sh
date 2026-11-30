#!/bin/sh
# Prepare a fresh Debian Live build directory. Does not build or write a disk.
set -eu
[ "$#" -eq 2 ] || { echo "Usage: $0 VANTAGE_DEB NEW_BUILD_DIRECTORY" >&2; exit 1; }
repo=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
deb_dir=$(CDPATH= cd -- "$(dirname -- "$1")" && pwd)
deb="$deb_dir/$(basename -- "$1")"
[ -f "$deb" ] || { echo "Package not found" >&2; exit 1; }
[ "$(dpkg-deb -f "$deb" Package)" = vantage ] &&
[ "$(dpkg-deb -f "$deb" Architecture)" = amd64 ] || {
    echo "Expected a Vantage amd64 package" >&2; exit 1;
}
# Refuse existing paths, including symlinks, to avoid overwriting builds.
mkdir -- "$2"
cd -- "$2"
lb config --mode debian --distribution trixie --architectures amd64 \
    --binary-images iso-hybrid --archive-areas "main non-free-firmware" \
    --debian-installer live --debian-installer-gui true \
    --bootappend-live "boot=live components" \
    --iso-application "Vantage experimental" --iso-volume "VANTAGE_EXPERIMENTAL"
mkdir -p config/packages.chroot config/package-lists \
    config/includes.chroot/etc/lightdm/lightdm.conf.d \
    config/hooks/live config/includes.installer
cp -- "$repo/preseed.cfg" config/includes.installer/preseed.cfg
cp -- "$deb" config/packages.chroot/
cp -- "$repo/vantage.list.chroot" config/package-lists/
cp -- "$repo/50-vantage.conf" config/includes.chroot/etc/lightdm/lightdm.conf.d/
cp -- "$repo/0900-enable-timesync.hook.chroot" config/hooks/live/
chmod 755 config/hooks/live/0900-enable-timesync.hook.chroot
echo "Prepared live-build configuration. Build only inside a disposable Debian 13 build VM."
