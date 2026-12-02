"""GTK smoke tests for the Vantage greeter. Run under an X server."""

from pathlib import Path
from types import SimpleNamespace
import runpy
import unittest

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

GREETER = Path(__file__).resolve().parents[1] / "session/greeter/vantage-greeter"


class PowerMenuTests(unittest.TestCase):
    def make_greeter(self, locked=False, restart=True, shutdown=True):
        greeter_class = runpy.run_path(str(GREETER))["Greeter"]
        lightdm = SimpleNamespace(
            get_can_restart=lambda: restart,
            restart=lambda: self.fail("Building the menu must never restart the computer"),
            get_can_shutdown=lambda: shutdown,
            shutdown=lambda: self.fail("Building the menu must never shut down the computer"),
        )
        greeter_class.configure_power.__globals__.update(Gtk=Gtk, LightDM=lightdm)
        greeter = greeter_class.__new__(greeter_class)
        greeter.daemon = SimpleNamespace(get_lock_hint=lambda: locked)
        greeter.power = Gtk.MenuButton()
        return greeter

    def test_power_actions_are_visible_without_showing_the_popover(self):
        greeter = self.make_greeter()
        greeter.configure_power()
        popover = greeter.power.get_popover()
        self.assertIsNotNone(popover)
        self.assertFalse(popover.get_visible())
        content = popover.get_child()
        self.assertTrue(content.get_visible())
        self.assertEqual(
            [button.get_label() for button in content.get_children() if button.get_visible()],
            ["Restart", "Shut down"],
        )

    def test_power_actions_respect_lightdm_permissions(self):
        greeter = self.make_greeter(restart=False)
        greeter.configure_power()
        content = greeter.power.get_popover().get_child()
        self.assertEqual([button.get_label() for button in content.get_children()], ["Shut down"])

    def test_power_menu_is_omitted_when_locked_or_when_no_action_is_allowed(self):
        for greeter in (self.make_greeter(locked=True), self.make_greeter(restart=False, shutdown=False)):
            greeter.configure_power()
            self.assertIsNone(greeter.power.get_popover())


if __name__ == "__main__":
    unittest.main()
