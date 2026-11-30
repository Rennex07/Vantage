import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("qa_vbox", Path(__file__).with_name("qa-vbox.py"))
qa = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qa)


class VBoxChecks(unittest.TestCase):
    def setUp(self):
        self.disk = Path("test.vdi").resolve()
        self.info = {
            "VMState": "running", "firmware": "BIOS",
            "storagecontrollername0": "SATA", "SATA-0-0": str(self.disk),
            "SATA-1-0": "emptydrive", "nic1": "none", "nic2": "none",
        }

    def test_parse(self):
        self.assertEqual(qa.parse_info(r'"SATA-0-0"="C:\\qa\\disk.vdi"')["SATA-0-0"],
                         r"C:\qa\disk.vdi")

    def test_offline(self):
        self.assertTrue(all(qa.validate(self.info, "BIOS", "offline", self.disk).values()))

    def test_iso_attached(self):
        self.info["SATA-1-0"] = "test.iso"
        self.assertFalse(qa.validate(self.info, "BIOS", "offline", self.disk)["only_expected_virtual_disk"])

    def test_wrong_disk(self):
        self.assertFalse(qa.validate(self.info, "BIOS", "offline", Path("other.vdi"))["only_expected_virtual_disk"])

    def test_network(self):
        self.info["nic2"] = "nat"
        self.assertFalse(qa.validate(self.info, "BIOS", "offline", self.disk)["network"])
        self.assertTrue(qa.validate(self.info, "BIOS", "online", self.disk)["network"])

    def test_stopped_or_wrong_firmware(self):
        self.info["VMState"] = "poweroff"
        checks = qa.validate(self.info, "EFI", "offline", self.disk)
        self.assertFalse(checks["running"])
        self.assertFalse(checks["firmware"])

    def test_missing_nics(self):
        del self.info["nic1"], self.info["nic2"]
        self.assertFalse(qa.validate(self.info, "BIOS", "offline", self.disk)["network"])


if __name__ == "__main__":
    unittest.main()
