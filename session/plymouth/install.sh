#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "Run this installer with sudo." >&2
    exit 1
fi

base=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
themes=/usr/share/plymouth/themes
if [ ! -f "$themes/spinner/entry.png" ] || ! command -v plymouth-set-default-theme >/dev/null; then
    echo "Install Debian's plymouth and plymouth-themes packages first." >&2
    exit 1
fi

install -d -m 755 "$themes/vantage"
install -m 644 "$base/vantage/vantage.plymouth" "$themes/vantage/vantage.plymouth"
install -m 644 "$base/vantage/wordmark.png" "$themes/vantage/watermark.png"
background="$base/vantage/background-tile.png"
if [ ! -f "$background" ]; then
    background="$base/../../assets/contours.png"
fi
install -m 644 "$background" "$themes/vantage/background-tile.png"
# Use the standard Plymouth spinner and its built-in password dialog artwork.
for image in "$themes"/spinner/throbber-*.png "$themes"/spinner/animation-*.png     "$themes/spinner/entry.png" "$themes/spinner/bullet.png" "$themes/spinner/lock.png"     "$themes/spinner/capslock.png" "$themes/spinner/keyboard.png" "$themes/spinner/keymap-render.png"
do
    install -m 644 "$image" "$themes/vantage/"
done

install -Dm755 "$base/boot-clock.sh" /etc/initramfs-tools/scripts/local-bottom/vantage-boot-clock
install -Dm755 "$base/zz-vantage-plymouth" /etc/initramfs-tools/hooks/zz-vantage-plymouth
plymouth-set-default-theme vantage
update-initramfs -u -k all

# Keep bootloader changes opt-in for installations that already have a splash.
if [ "${1-}" = "--enable-grub-splash" ] && command -v update-grub >/dev/null; then
    install -d -m 755 /etc/default/grub.d
    cat > /etc/default/grub.d/60-vantage-splash.cfg <<'GRUB'
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' quiet '*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT quiet" ;;
esac
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' splash '*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT splash" ;;
esac
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' loglevel='*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT loglevel=3" ;;
esac
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' systemd.show_status='*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT systemd.show_status=auto" ;;
esac
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' rd.systemd.show_status='*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT rd.systemd.show_status=auto" ;;
esac
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' udev.log_level='*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT udev.log_level=3" ;;
esac
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' rd.udev.log_level='*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT rd.udev.log_level=3" ;;
esac
case " $GRUB_CMDLINE_LINUX_DEFAULT " in
    *' plymouth.ignore-serial-consoles '*) ;;
    *) GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT plymouth.ignore-serial-consoles" ;;
esac
# Hidden autoboot suppresses GRUB's own Booting announcement.
# Keep a short interruptible window for the recovery menu (Esc/Shift).
GRUB_BACKGROUND="${GRUB_BACKGROUND:-/usr/share/plymouth/themes/vantage/background-tile.png}"
GRUB_TIMEOUT_STYLE=hidden
GRUB_TIMEOUT=2
# Preserve firmware graphics through the kernel handoff where supported.
GRUB_GFXMODE="${GRUB_GFXMODE:-auto}"
GRUB_GFXPAYLOAD_LINUX="${GRUB_GFXPAYLOAD_LINUX:-keep}"
GRUB
    # Debian's generator can print Loading Linux/initrd even with quiet
    # on the kernel command line. Opt into its built-in quiet normal-entry
    # behavior, retaining verbose advanced/recovery entries.
    generator=/etc/grub.d/10_linux
    if [ -f "$generator" ]; then
        install -d -m 755 /var/lib/vantage
        if [ ! -e /var/lib/vantage/10_linux.pre-quiet ]; then
            cp -p "$generator" /var/lib/vantage/10_linux.pre-quiet
        fi
        # Debian also labels non-recovery entries in the advanced submenu
        # as non-simple. Suppress routine loading echoes for those too.
        python3 - "$generator" <<'PYGRUB'
import pathlib, sys
p = pathlib.Path(sys.argv[1])
s = p.read_text()
s = s.replace('quiet_boot="0"', 'quiet_boot="1"')
s = s.replace('[ x"$type" != xsimple ]', '[ x"$type" = xrecovery ]')
p.write_text(s)
PYGRUB
        sh -n "$generator"
    fi
    update-grub
fi
