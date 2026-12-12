#!/bin/bash
# Invoked only inside a disposable Debian 13 amd64 build container.
set -euo pipefail
case "${1:-}" in
    "") profile=experimental;;
    --qa) profile=qa;;
    *) echo "Unknown CI build profile" >&2; exit 2;;
esac
test "$#" -le 1
export DEBIAN_FRONTEND=noninteractive
exec > >(tee /output/build.log) 2>&1
apt-get update
apt-get install -y --no-install-recommends \
    ca-certificates curl git build-essential pkg-config dpkg-dev desktop-file-utils \
    libwayland-dev libxkbcommon-dev libdrm-dev libgbm-dev libudev-dev libinput-dev \
    libseat-dev glslc libvulkan1 mesa-vulkan-drivers libegl-mesa0 libgl1-mesa-dri libxkbcommon-x11-0 libgtk-4-dev \
    libvte-2.91-gtk4-dev live-build debootstrap xorriso squashfs-tools \
    isolinux syslinux-common grub-pc-bin grub-efi-amd64-bin dosfstools mtools \
    rsync cpio file gpg debian-archive-keyring xvfb xauth python3-gi gir1.2-gtk-3.0
useradd -m builder
mkdir -p /work/source /work/packages
cp -a /source/. /work/source/
chown -R builder:builder /work
runuser -u builder -- bash -c '
    set -e
    cd /work/source
    curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    export PATH="$HOME/.cargo/bin:$PATH"
    rustc -V
    xvfb-run -a env NO_AT_BRIDGE=1 python3 -B installer/test-greeter.py
    cargo test --release --locked --no-default-features --bin vantage
    cargo test --release --locked
    sh installer/build-package.sh /work/packages
'
deb=$(find /work/packages -maxdepth 1 -name 'vantage_*_amd64.deb' -print -quit)
test -n "$deb"
dpkg-deb --info "$deb" | tee /output/package-info.log
dpkg-deb --contents "$deb" | tee /output/package-contents.log
cp "$deb" /output/
if [ "$profile" = qa ]; then
    sh /work/source/installer/prepare-live.sh "$deb" /work/live --qa
else
    sh /work/source/installer/prepare-live.sh "$deb" /work/live
fi
cd /work/live
lb build 2>&1 | tee /output/live-build.log
test -s live-image-amd64.hybrid.iso
iso="/output/vantage-$profile-amd64.iso"
cp live-image-amd64.hybrid.iso "$iso"
# Validate image contents before publishing; this is not a VM boot test.
xorriso -indev "$iso" -report_el_torito plain 2>&1 | tee /output/boot-catalog.log
mkdir -p /work/iso-check
# Inspect the graphical installer initrd for the actual embedded preseed.
xorriso -osirrox on -indev "$iso" -extract /install/gtk/initrd.gz /work/iso-check/installer-initrd.gz
mkdir -p /work/iso-check/installer-initrd
(cd /work/iso-check/installer-initrd && gzip -dc ../installer-initrd.gz | cpio -id --quiet \
    preseed.cfg usr/bin/localechooser usr/local/sbin/tzsetup \
    usr/lib/finish-install.d/59vantage-apt-sources \
    var/lib/dpkg/info/vantage-location.templates etc/gtk-2.0/gtkrc \
    usr/share/graphics/logo_debian.png usr/share/graphics/logo_debian_dark.png)
expected=/work/iso-check/expected-preseed.cfg
cp /work/source/installer/preseed.cfg "$expected"
if [ "$profile" = qa ]; then
    cat /work/source/installer/qa-preseed.cfg >> "$expected"
fi
cmp "$expected" /work/iso-check/installer-initrd/preseed.cfg
grep -q 'db_input critical vantage-installer/country' /work/iso-check/installer-initrd/usr/bin/localechooser
cmp /work/source/installer/location.templates /work/iso-check/installer-initrd/var/lib/dpkg/info/vantage-location.templates
cmp /work/source/installer/installer-time-zone.sh /work/iso-check/installer-initrd/usr/local/sbin/tzsetup
apt_hook=/work/iso-check/installer-initrd/usr/lib/finish-install.d/59vantage-apt-sources
test -x "$apt_hook"
cmp /work/source/installer/59vantage-apt-sources "$apt_hook"
grep -q 'DejaVu Sans 11' /work/iso-check/installer-initrd/etc/gtk-2.0/gtkrc
cmp /work/source/installer/vantage-banner.png /work/iso-check/installer-initrd/usr/share/graphics/logo_debian.png
cmp /work/source/installer/vantage-banner-dark.png /work/iso-check/installer-initrd/usr/share/graphics/logo_debian_dark.png
xorriso -osirrox on -indev "$iso" -extract /live /work/iso-check/live
find /work/iso-check/live -name '*.squashfs' -print | grep -q .
squash=$(find /work/iso-check/live -name '*.squashfs' -print -quit)
unsquashfs -ll "$squash" > /output/live-files.log
grep -Eq '/usr/bin/vantage$' /output/live-files.log
grep -Eq '/usr/bin/vantage-gles$' /output/live-files.log
grep -Eq '/usr/bin/vantage-console$' /output/live-files.log
grep -Eq '/usr/share/wayland-sessions/vantage.desktop$' /output/live-files.log
grep -Eq '/usr/share/applications/org.vantage.Notes.desktop$' /output/live-files.log
grep -Eq '/usr/share/applications/org.vantage.Console.desktop$' /output/live-files.log
grep -Eq '/etc/pam.d/vantage-lock$' /output/live-files.log
grep -Eq '^-rwxr-xr-x .*/usr/lib/vantage/vantage-greeter$' /output/live-files.log
grep -Eq '/usr/share/plymouth/themes/vantage/vantage.plymouth$' /output/live-files.log
grep -Eq '/etc/initramfs-tools/scripts/local-bottom/vantage-boot-clock$' /output/live-files.log
unsquashfs -cat "$squash" usr/share/plymouth/themes/vantage/background-tile.png > /work/iso-check/splash-background.png
cmp /work/source/assets/contours.png /work/iso-check/splash-background.png
unsquashfs -cat "$squash" etc/plymouth/plymouthd.conf | grep -Eq '^Theme[[:space:]]*=[[:space:]]*vantage$'
unsquashfs -cat "$squash" etc/default/grub.d/60-vantage-splash.cfg > /work/iso-check/vantage-splash.cfg
cmp /work/source/installer/60-vantage-splash.cfg /work/iso-check/vantage-splash.cfg
unsquashfs -cat "$squash" etc/lightdm/lightdm.conf.d/50-vantage.conf > /work/iso-check/lightdm-seat.conf
cmp /work/source/installer/50-vantage.conf /work/iso-check/lightdm-seat.conf
unsquashfs -cat "$squash" usr/share/xgreeters/vantage-greeter.desktop > /work/iso-check/vantage-greeter.desktop
cmp /work/source/session/greeter/vantage-greeter.desktop /work/iso-check/vantage-greeter.desktop
unsquashfs -cat "$squash" usr/share/vantage/greeter.css > /work/iso-check/greeter.css
cmp /work/source/session/greeter/greeter.css /work/iso-check/greeter.css
unsquashfs -cat "$squash" etc/lightdm/lightdm-gtk-greeter.conf > /work/iso-check/greeter.conf
cmp /work/source/installer/vantage-greeter.conf /work/iso-check/greeter.conf
unsquashfs -cat "$squash" usr/share/vantage/greeter-background.png > /work/iso-check/greeter-background.png
cmp /work/source/assets/contours.png /work/iso-check/greeter-background.png
if [ "$profile" = qa ]; then
    grep -Eq '/usr/local/lib/vantage-qa/check-guest$' /output/live-files.log
    grep -Eq '/usr/local/lib/vantage-qa/PROFILE$' /output/live-files.log
    unsquashfs -cat "$squash" usr/local/lib/vantage-qa/check-guest > /work/iso-check/check-guest
    cmp /work/source/installer/qa-guest.sh /work/iso-check/check-guest
else
    if grep -Eq '/usr/local/lib/vantage-qa(/|$)' /output/live-files.log; then
        echo "QA files leaked into standard ISO" >&2; exit 1
    fi
fi
if [ -f /work/iso-check/live/filesystem.packages-remove ]; then
    if grep -Eq '^vantage([[:space:]]|$)' /work/iso-check/live/filesystem.packages-remove; then
        echo "Vantage is marked for removal during installation" >&2
        exit 1
    fi
fi
cd /output
sha256sum ./*.deb ./*.iso > SHA256SUMS
