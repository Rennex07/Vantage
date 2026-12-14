# Update and recovery design

Status: design only. No OTA client, update server, boot rollback, or custom disk partitioner is implemented.

## Current baseline

Vantage is a Debian 13 desktop package and an experimental Debian Live image using the graphical Debian Installer. The installer currently delegates storage layout, partitioning and UEFI bootloader behavior to Debian Installer. Existing test installations may use a single ext4 root. Do not treat that layout as capable of unattended failed-boot rollback. The current ISO has not passed the documented installation verification gates.

## Decision: separate package updates from transactional system updates

1. **Existing Debian installations:** use normal Debian APT for OS and Vantage package updates once a Vantage repository with signed `InRelease` metadata is deployed. APT checks repository signatures and package hashes. This offers verified download and retry behavior, but not guaranteed rollback of arbitrary system changes. The UI must not call this a boot-safe OTA update.
2. **Boot-safe Vantage edition:** require a new, explicitly supported A/B installation layout before offering transactional OS updates. Maintain two independent system roots, keep user data on a separate filesystem, write and verify the inactive system, then switch boot selection. Retain the previous bootable root for rollback. This is a new installer and recovery project, not a flag that can safely be enabled on today's ext4 installations.
3. Prefer established Debian packaging and update tooling over a bespoke cryptographic format. Do not implement custom signature primitives. Any separate image/bundle metadata must use a reviewed update framework with signed hashes, expiration, version monotonicity and key rotation.

## Trust and channel model

- Separate channels are Canary, Experimental, Nightly and Stable. A channel is a deliberate choice, not an implicit Git branch switch. Channel promotion must not silently downgrade the installed system or bypass verification.
- Package distribution requires HTTPS and signed APT repository metadata bound to a dedicated `Signed-By` keyring. A bare unsigned `.deb`, GitHub asset hash or TLS session alone does not establish a trusted update.
- Reject missing, expired, incorrect, unknown-key and rollback metadata; retain known-good locally verified metadata for recovery. Key rotation must overlap trusted old and new keys and have a tested revocation path.
- Version eligibility must check Debian release, architecture, boot layout, renderer dependencies, available space, channel and a declared minimum supported source version.
- Display the version, channel, package changes, expected download, required disk space, reboot requirement and recovery behavior before the user agrees.

## State machine and failure handling

- `idle`: identify installation type and available channels without changing packages or boot state.
- `checking`: refresh authenticated metadata and check supported target compatibility.
- `downloading`: save immutable temporary files, verify lengths and digests, and safely resume or retry interrupted transfers. Cancel leaves the installed system unchanged.
- `staging`: in a supported A/B installation only, populate the inactive root without writing to the active root. Verify contents, boot assets and dependency closure. Abort before changing the boot choice if anything fails.
- `pending-reboot`: atomically record the candidate slot and previous known-good slot through the bootloader's supported mechanism. Preserve recovery entries and an accessible manual fallback.
- `trial-boot`: permit a bounded number of candidate starts. A separate health service verifies the required system services, greeter and Vantage session readiness before marking the candidate good. Do not equate a kernel boot with a healthy desktop.
- `confirmed`: switch the candidate to known-good after health gates. Retain the preceding slot for an explicit rollback window.
- `rollback`: automatically choose the former slot after exhausted trials, and expose a manual recovery selection even if the automatic mechanism fails. A failed rollback is a high-priority recovery incident, not an invitation to erase data.

The bootloader behavior, health service, atomic state journal and storage durability must be established and tested for BIOS and UEFI before the state machine is implemented. APT-only installations must remain on the non-transactional path.

## Data safety and installer rules

- User data must not be formatted, overwritten or silently migrated by the updater. A/B OS roots must not share mutable system package databases. Document exactly which configuration and application data are preserved across rollback; do not promise that arbitrary application schemas can be downgraded.
- Before partition changes, show physical device identity, capacity, partitions, encryption, EFI entries and the exact proposed operations. Require explicit confirmation, and test only with empty disposable virtual disks.
- Dual-boot preserves existing boot entries and EFI data unless the user explicitly authorizes a change. Secure Boot compatibility must be detected and described; never disable signature enforcement as a workaround.
- Low-space, corrupt metadata, interrupted power, unavailable network, driver mismatch and incomplete migration must fail without discarding the existing bootable slot or user files.
- Provide offline rescue media instructions, a TTY recovery path, rollback status, verifiable logs and a way to restore a known-good Vantage session. Do not assume an always-working network.

## Required verification before release

| Scenario | Proof |
| --- | --- |
| Authenticity | Valid signed repository accepted; unsigned, altered, expired and wrong-key metadata rejected. |
| Interrupted transfer | Reboot or cancel during download, retry safely, and verify final payload. |
| Interrupted install | Power loss during inactive-root staging leaves active root bootable. |
| Trial boot failure | Force failed service/greeter and verify bounded automatic fallback plus manual recovery entry. |
| Data preservation | Compare file hashes in a separate user-data partition before upgrade, after reboot and after rollback. |
| Low disk space | Preflight refuses without modifying root or boot entries; failed staging cleans its temporary data. |
| Compatibility | Reject wrong architecture, unsupported Debian base, older signed version and channel mismatch. |
| Installer | Boot BIOS/UEFI and validate disk confirmation, encryption, dual-boot and recovery on disposable VMs. |
| Hardware | Repeat boot, power-failure and storage tests on dedicated non-personal test hardware before any physical release. |

Record VM UUID, disk image identities, package and firmware versions, signed artifact hashes, command exit codes and clean rollback evidence. Passing a UI or configuration-level test is not proof of a safe update.

## Upstream specifications

- Debian APT repository trust: https://manpages.debian.org/trixie/apt/apt-secure.8.en.html
- Debian `Signed-By` sources: https://manpages.debian.org/trixie/apt/sources.list.5.en.html
- The Update Framework metadata and rollback protection: https://theupdateframework.github.io/specification/latest/
