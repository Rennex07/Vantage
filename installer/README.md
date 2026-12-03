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
configuration and includes the Vantage Plymouth theme. The installed GRUB
configuration adds Plymouth to normal boot entries. Press Esc during the
splash to view boot messages or select a recovery entry from GRUB.

## Installation experience

Use the ISO in a separate disposable VM with an empty virtual disk. Boot the
Install Vantage option, select language and country, keyboard, time
zone, account and storage layout through Debian Installer. Read the target and
partitioning confirmation before approving; do not attach any personal disks
or use a physical machine for initial tests.

The graphical installer uses Vantage-branded banners, an updated palette, larger
text and prefers 1024 x 768. It remains Debian Installer, not a replacement
frontend. The image also configures LightDM with the Vantage wallpaper and a
dark GTK greeter. Choose your
country from the full list. The time-zone page shows the country's default and
any regional choices. Sign in once through LightDM to open Vantage. The desktop
can still be locked during the session.

The installer requests NTP clock synchronization and the image enables
systemd-timesyncd for synchronization when a network becomes available. Debian
Installer uses your selected country to offer time zones.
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

## Repeatable VM regression evidence

The host collector is read-only and accepts an explicit VirtualBox VM UUID,
expected disposable VDI path, firmware and network mode. It requires Python 3
and VBoxManage. It refuses to capture a screenshot if the configuration checks
fail, writes a new evidence directory, and reports guest checks as not run.
Here is an example (replace the UUID and paths with those of your QA VM):

```sh
python3 installer/qa-vbox.py --vm 00000000-0000-0000-0000-000000000000 \
  --disk /qa/disposable.vdi --firmware EFI --network online --out /qa/evidence
```

The `--vbox` option accepts the full path to VBoxManage. Online mode checks for
NAT configuration, not actual internet connectivity. Offline mode requires all
reported adapters to be disabled. The host checks require the ISO to be detached.
After a manual graphical login, copy the guest checker into the disposable guest
using an authorized file transfer method and run it from the desktop session:

```sh
sh qa-guest.sh 0ded2d39a166 Asia/Phnom_Penh online
```

Supply the actual 12-character build revision, expected time zone and online or
offline mode. Save stdout and the exit status with the host evidence. The script
checks the installed root device, ext4, package version, LightDM, the active local
Wayland session, compositor process, time zone and timesyncd. Offline mode skips
actual synchronization; rerun in online mode after restoring NAT connectivity
and allowing time for NTP. Neither script submits passwords, changes configuration,
proves successful lock/unlock, or automates partitioning. A screenshot alone is
not proof of an authenticated desktop. Installer automation and guest transport
are still separate development tasks. Never use physical disks for QA.

The host parser and configuration checks have unit tests:

```sh
python3 -B installer/test-qa-vbox.py -v
```

### QA-only installation media

For a separate disposable test image, pass the explicit `--qa` option:

```sh
sh installer/prepare-live.sh /path/to/vantage.deb /path/to/new-qa-build --qa
```

Build with live-build as above. The image volume is VANTAGE_QA rather than
VANTAGE_EXPERIMENTAL. Its embedded preseed requests US English, US keyboard,
QA hostname/domain and Asia/Phnom_Penh time zone. The standard preseed and
standard ISO remain unchanged. Network selection, credentials, partitioning,
disk-write confirmation and GRUB target selection remain interactive; this is
partial automation, not a fully unattended installer. The actual answers and
skipped screens still require a BIOS/UEFI boot test.

After logging into an installed QA guest, the guest checker is intended to be
available at /usr/local/lib/vantage-qa/check-guest without an extra file transfer.
Run it with the installed package revision, time zone and network mode as above.
This inclusion is tested at the configuration level; installed-file persistence
must still be verified on a built QA ISO. No credentials are embedded, and no
SSH service or automatic login is enabled. Keep QA artifacts separate from the
regular CI-published ISO. Reference: Debian 13 installation guide, appendix B.4
(https://www.debian.org/releases/trixie/amd64/apbs04.en.html).

The separate QA installer workflow builds and publishes `vantage-qa-amd64`
from Experimental changes. Its container uses `ci-build.sh --qa`, verifies the
actual installer initrd preseed and the guest checker in the squashfs, and
publishes `vantage-qa-amd64.iso` with SHA256SUMS. The standard workflow keeps its
existing artifact name and now also rejects leaked QA files. Running builds are
not cancelled by newer commits; newer queued runs may supersede pending runs.
Successful CI builds are not evidence of runtime installation or login.
