#!/bin/sh
# Prepare a fresh Debian Live build directory. Does not build or write a disk.
set -eu
[ "$#" -eq 2 ] || [ "$#" -eq 3 ] || { echo "Usage: $0 VANTAGE_DEB NEW_BUILD_DIRECTORY [--qa]" >&2; exit 1; }
case "${3:-}" in
    "") application="Vantage experimental"; volume=VANTAGE_EXPERIMENTAL; qa=false;;
    --qa) application="Vantage QA (disposable VM only)"; volume=VANTAGE_QA; qa=true;;
    *) echo "Unknown build profile: $3" >&2; exit 1;;
esac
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
    --bootappend-live "boot=live components splash" \
    --iso-application "$application" --iso-volume "$volume"
mkdir -p config/packages.chroot config/package-lists \
    config/includes.chroot/etc/lightdm/lightdm.conf.d \
    config/hooks/live config/includes.installer config/installer-assets
cp -- "$repo/preseed.cfg" config/includes.installer/preseed.cfg
if [ "$qa" = true ]; then
    cat "$repo/qa-preseed.cfg" >> config/includes.installer/preseed.cfg
    mkdir -p config/includes.chroot/usr/local/lib/vantage-qa
    install -m 755 "$repo/qa-guest.sh" config/includes.chroot/usr/local/lib/vantage-qa/check-guest
    printf "%s\n" "QA media: manual account and storage confirmation required." > config/includes.chroot/usr/local/lib/vantage-qa/PROFILE
fi
cp -- "$deb" config/packages.chroot/
cp -- "$repo/vantage.list.chroot" config/package-lists/
cp -- "$repo/50-vantage.conf" config/includes.chroot/etc/lightdm/lightdm.conf.d/
install -D -m 644 "$repo/vantage-greeter.conf" config/includes.chroot/etc/lightdm/lightdm-gtk-greeter.conf
cp -- "$repo/0900-enable-timesync.hook.chroot" config/hooks/live/
chmod 755 config/hooks/live/0900-enable-timesync.hook.chroot
install -m 755 "$repo/0950-vantage-splash.hook.chroot" config/hooks/live/
install -D -m 644 "$repo/60-vantage-splash.cfg" config/includes.chroot/etc/default/grub.d/60-vantage-splash.cfg
splash="$repo/../session/plymouth"
install -D -m 755 "$splash/install.sh" config/includes.chroot/usr/share/vantage/plymouth/install.sh
install -D -m 755 "$splash/boot-clock.sh" config/includes.chroot/usr/share/vantage/plymouth/boot-clock.sh
install -D -m 755 "$splash/zz-vantage-plymouth" config/includes.chroot/usr/share/vantage/plymouth/zz-vantage-plymouth
for asset in vantage.plymouth wordmark.png; do
    install -D -m 644 "$splash/vantage/$asset" "config/includes.chroot/usr/share/vantage/plymouth/vantage/$asset"
done
install -D -m 644 "$repo/../assets/contours.png" config/includes.chroot/usr/share/vantage/plymouth/vantage/background-tile.png
install -m 755 "$repo/1000-vantage-installer.hook.binary" config/hooks/live/
cp -- "$repo/localechooser-country.inc" "$repo/location.templates" "$repo/installer-path.sh" \
    "$repo/installer-time-zone.sh" "$repo/59vantage-apt-sources" "$repo/vantage-banner.png" \
    "$repo/vantage-banner-dark.png" config/installer-assets/
echo "Prepared live-build configuration. Build only inside a disposable Debian 13 build VM."
