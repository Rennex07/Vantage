# Experimental installer (Debian 13 amd64)

This is a first installation pipeline, not a finished or tested ISO. It uses
Debian Live and the graphical Debian Installer in live mode, which copies the
live system onto the selected target. There is no custom partitioning engine.
No disk is selected or confirmed by the Vantage configuration.

## Build prerequisites

Use a disposable Debian 13 amd64 build VM, with a regular build user and enough
free storage for a live image. Install the build dependencies in the root
README, a stable Rust toolchain, plus the following:

```sh
sudo apt install dpkg-dev desktop-file-utils live-build
```

## Package and prepare

From the repository root:

```sh
sh installer/build-package.sh "$HOME/vantage-packages"
sh installer/prepare-live.sh "$HOME/vantage-packages/vantage_VERSION_amd64.deb" "$HOME/vantage-live-build"
```

Replace VERSION with the version printed by the package build. The build
directory must not already exist. Inspect the generated configuration before
building. To build in the disposable Debian VM:

```sh
cd "$HOME/vantage-live-build"
sudo lb build
```

The package installs Vantage under /usr/bin, registers its Wayland session and
PAM configuration, and resolves linked library dependencies using Debian tools.
Installing the package alone does not change an existing default session or
bootloader. The Live image selects Vantage through an image-specific LightDM
configuration. Boot splash customization is intentionally excluded until its
package and rollback path are validated.

## Installation experience

Use the ISO in a separate disposable VM with an empty virtual disk. Boot the
graphical installation option, select language and country, keyboard, time
zone, account and storage layout through Debian Installer. Read the target and
partitioning confirmation before approving; do not attach any personal disks
or use a physical machine for initial tests.

The installer requests NTP clock synchronization and the image enables
systemd-timesyncd for synchronization when a network becomes available.
Country selection supplies Debian Installer's time zone choices; it is not
IP-based location detection. NTP synchronizes absolute time, not time zone.
The existing Settings > Date & Time page changes the installed system time
zone through timedatectl. Network and authorization errors must remain visible.

## Verification gates (not yet passed)

- Build the .deb on Debian 13; inspect its metadata and dependencies.
- Build the Live ISO and record its checksum.
- Boot Live under BIOS and UEFI, verify Vantage starts.
- Install offline and online onto a new empty VM disk; validate explicit
  storage confirmation and boot from the installed disk without the ISO.
- Verify account creation, PAM unlock, locale, keyboard, selected time zone,
  NTP enabled and actual synchronization after network becomes available.
- Verify time zone changes in Settings, reinstall/remove package, and retain
  an alternate session on an existing Debian VM.
- Test cancellation and failure recovery before considering physical hardware.

References: https://live-team.pages.debian.net/live-manual/html/live-manual/customizing-installer.en.html
and https://manpages.debian.org/trixie/live-build/lb_config.1.en.html

## Automated build

The Experimental installer GitHub Actions workflow builds on Debian 13
inside a disposable privileged container on a hosted runner. It runs the Rust
release tests, builds the package and Live ISO, checks the image contents and
produces SHA256SUMS. Successful builds upload both artifacts; failures upload
logs. This does not replace BIOS/UEFI boot and interactive installation tests.
The workflow runs only on experimental pushes or manual dispatch.
