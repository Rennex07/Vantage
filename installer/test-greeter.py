"""GTK smoke tests for the Vantage greeter. Run under an X server."""

from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock
import runpy
import unittest

import gi

gi.require_version("GdkPixbuf", "2.0")
gi.require_version("Gtk", "3.0")
from gi.repository import GdkPixbuf, Gtk

GREETER = Path(__file__).resolve().parents[1] / "session/greeter/vantage-greeter"
SECRET = object()


class SignInTests(unittest.TestCase):
    def setUp(self):
        self.daemon = Mock()
        self.daemon.get_lock_hint.return_value = False
        self.daemon.get_select_user_hint.return_value = None
        greeter_class = runpy.run_path(str(GREETER))["Greeter"]
        greeter_class.__init__.__globals__.update(
            Gtk=Gtk,
            LightDM=SimpleNamespace(
                Greeter=lambda: self.daemon, PromptType=SimpleNamespace(SECRET=SECRET)
            ),
            DATA=GREETER.parent,
            GdkPixbuf=SimpleNamespace(
                Pixbuf=SimpleNamespace(
                    new_from_file=lambda _: GdkPixbuf.Pixbuf.new(
                        GdkPixbuf.Colorspace.RGB, False, 8, 1, 1
                    )
                )
            ),
        )
        self.greeter = greeter_class()
        self.addCleanup(self.greeter.window.destroy)
        self.greeter.locked_user = None
        self.greeter.window.show_all()
        self.greeter.account_form()

    def enter_credentials(self):
        self.greeter.username.set_text("demo")
        self.greeter.response.set_text("test-password")
        self.greeter.submit()
        self.daemon.authenticate.assert_called_once_with("demo")
        self.greeter.show_prompt(self.daemon, "Password: ", SECRET)
        self.daemon.respond.assert_called_once_with("test-password")

    def test_both_fields_are_visible_and_submit_starts_vantage(self):
        self.assertTrue(self.greeter.username.get_visible())
        self.assertTrue(self.greeter.response.get_visible())
        self.assertFalse(self.greeter.response.get_visibility())
        self.assertEqual(self.greeter.submit_button.get_label(), "Sign in")
        self.enter_credentials()
        self.greeter.authentication_complete(self.daemon)
        self.daemon.start_session_sync.assert_called_once_with("vantage")
        self.assertEqual(self.greeter.response.get_text(), "")

    def test_rejected_password_can_be_retried_with_the_same_username(self):
        self.enter_credentials()
        self.daemon.get_is_authenticated.return_value = False
        self.greeter.authentication_complete(self.daemon)
        self.daemon.start_session_sync.assert_not_called()
        self.assertEqual(self.greeter.username.get_text(), "demo")
        self.assertEqual(self.greeter.response.get_text(), "")
        self.assertTrue(self.greeter.response.get_sensitive())
        self.assertTrue(self.greeter.message.get_visible())

    def test_an_additional_secret_prompt_requires_a_new_response(self):
        self.enter_credentials()
        self.greeter.show_prompt(self.daemon, "Verification code:", SECRET)
        self.daemon.respond.assert_called_once()
        self.assertEqual(self.greeter.prompt_label.get_text(), "Verification code")
        self.assertTrue(self.greeter.response.get_sensitive())
        self.greeter.response.set_text("123456")
        self.greeter.submit()
        self.daemon.respond.assert_called_with("123456")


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
