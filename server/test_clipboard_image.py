import base64
import io
import os
from pathlib import Path
import struct
import subprocess
import sys
import unittest

from clipboard_image import PNG_HEADER, PIXEL_LIMIT, set_image

HELPER = Path(__file__).with_name("clipboard_image.py")
PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aL1sAAAAASUVORK5CYII="
)


class ImageClipboardTest(unittest.TestCase):
    def test_rejects_text_and_oversized_dimensions_before_starting_xclip(self):
        oversized = PNG_HEADER + struct.pack(">II", PIXEL_LIMIT, 2) + bytes(9)
        for data in (b"example text", oversized):
            with self.assertRaises(ValueError):
                set_image(io.BytesIO(data))

    @unittest.skipUnless(os.environ.get("DISPLAY"), "requires a disposable X11 display")
    def test_publishes_png_and_returns_without_waiting_for_clipboard_replacement(self):
        result = subprocess.run([sys.executable, "-I", HELPER], input=PNG,
                                capture_output=True, check=True, timeout=10)
        self.assertEqual(result.stdout, b"OK\n")
        copied = subprocess.check_output(
            ("xclip", "-selection", "clipboard", "-target", "image/png", "-out"), timeout=5
        )
        self.assertEqual(copied, PNG)
