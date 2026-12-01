#!/usr/bin/env python3
"""Collect read-only VirtualBox evidence for an explicitly selected QA VM."""
import argparse
import json
import re
import subprocess
import sys
from pathlib import Path


def parse_info(output):
    result = {}
    for line in output.splitlines():
        match = re.fullmatch(r'(?:"([^"]+)"|([^=]+))=(.*)', line)
        if match:
            key = match[1] or match[2]
            value = match[3]
            if value.startswith('"') and value.endswith('"'):
                value = value[1:-1].replace('\\\\', '\\').replace('\\"', '"')
            result[key] = value
    return result


def validate(info, firmware, network, disk):
    """Return named assertions; never change a VM or its storage."""
    storage = [value for key, value in info.items()
               if any(re.fullmatch(re.escape(controller) + r'-\d+-\d+', key)
                      for controller in (v for k, v in info.items()
                                         if re.fullmatch(r'storagecontrollername\d+', k)))]
    media = [v for v in storage if v not in ('none', 'emptydrive')]
    nics = [v for k, v in info.items() if re.fullmatch(r'nic\d+', k)]
    same_disk = len(media) == 1 and Path(media[0]).resolve() == disk.resolve()
    return {
        "running": info.get("VMState") == "running",
        "firmware": info.get("firmware", "").lower() == firmware.lower(),
        "only_expected_virtual_disk": same_disk and disk.suffix.lower() == ".vdi",
        "network": bool(nics) and (all(v == "none" for v in nics)
                                    if network == "offline" else "nat" in nics),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vbox", default="VBoxManage")
    parser.add_argument("--vm", required=True, help="Explicit QA VM UUID")
    parser.add_argument("--disk", required=True, type=Path)
    parser.add_argument("--firmware", required=True, choices=("BIOS", "EFI"))
    parser.add_argument("--network", required=True, choices=("online", "offline"))
    parser.add_argument("--out", required=True, type=Path, help="New evidence directory")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}", args.vm):
        parser.error("--vm must be the explicit VM UUID")
    args.out.mkdir(parents=True, exist_ok=False)
    raw = subprocess.check_output([args.vbox, "showvminfo", args.vm,
                                   "--machinereadable"], text=True, timeout=30)
    (args.out / "vm-info.txt").write_text(raw, encoding="utf-8")
    info = parse_info(raw)
    checks = validate(info, args.firmware, args.network, args.disk)
    checks["vm_identity"] = info.get("UUID", "").lower() == args.vm.lower()
    # A screenshot is evidence for human review, not proof of successful login.
    checks["screenshot_captured"] = False
    if all(v for k, v in checks.items() if k != "screenshot_captured"):
        screenshot = args.out / "screen.png"
        result = subprocess.run([args.vbox, "controlvm", args.vm, "screenshotpng",
                                 str(screenshot)], capture_output=True, text=True, timeout=30)
        (args.out / "screenshot.log").write_text(result.stdout + result.stderr, encoding="utf-8")
        checks["screenshot_captured"] = (result.returncode == 0 and screenshot.is_file()
                                        and screenshot.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n")
    report = {"vm": args.vm, "host_checks": checks,
              "guest_checks": "not_run", "desktop_authentication": "not_verified"}
    (args.out / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0 if all(checks.values()) else 1


if __name__ == "__main__":
    sys.exit(main())
