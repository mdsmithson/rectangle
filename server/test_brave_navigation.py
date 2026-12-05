"""Regression coverage for a Brave page that temporarily loses its attachment."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch


spec = importlib.util.spec_from_file_location("brave_browser", Path(__file__).with_name("brave-browser.py"))
brave = importlib.util.module_from_spec(spec)
spec.loader.exec_module(brave)


class BraveNavigationTest(unittest.TestCase):
    def test_inactive_page_reattaches_without_losing_other_pages_or_commands(self):
        browser = Mock()
        navigation = brave.Navigation(browser, "")
        navigation.sessions = {"wishlist": "old-session", "other": "other-session"}
        navigation.active = "wishlist"
        browser.request.side_effect = [
            brave.CommandRejected("Not attached to an active page"),
            {"targetInfos": [
                {"type": "page", "targetId": "wishlist", "url": "https://example.com/wishlist"},
                {"type": "page", "targetId": "other", "url": "https://example.com/"},
            ]},
            {"windowId": 3, "bounds": {"windowState": "fullscreen"}},
            {"sessionId": "new-session"},
            {"result": {"value": True}},
            {"currentIndex": 0, "entries": [{"id": 1, "url": "https://example.com/wishlist"}]},
        ]

        with tempfile.TemporaryDirectory() as directory, patch.object(brave, "NAVIGATION", Path(directory)):
            state = brave.NAVIGATION / "state"
            state.write_text("00 https://example.com/\n")
            command = brave.NAVIGATION / "command"
            command.write_text('{"action": "reload"}')
            navigation.tick("wishlist")
            self.assertEqual(navigation.sessions, {"other": "other-session"})
            browser.send.assert_called_once_with("Target.detachFromTarget", {"sessionId": "old-session"})
            self.assertEqual(state.read_text(), "00 https://example.com/\n")
            self.assertTrue(command.exists())

            self.assertEqual(navigation.page(), "wishlist")
            navigation.tick("wishlist")
            self.assertEqual(navigation.sessions, {"other": "other-session", "wishlist": "new-session"})
            self.assertEqual(state.read_text(), "00 https://example.com/wishlist\n")
            self.assertFalse(command.exists())
            browser.send.assert_called_with("Page.reload", session="new-session")
