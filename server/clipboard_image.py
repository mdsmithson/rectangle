"""Publish a bounded PNG payload on the target display's X11 clipboard."""
import struct
import subprocess
import sys

BYTE_LIMIT = 40 * 1024 * 1024
PIXEL_LIMIT = 16 * 1024 * 1024
PNG_HEADER = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"


def set_image(source):
    data = source.read(BYTE_LIMIT + 1)
    if not 33 <= len(data) <= BYTE_LIMIT or not data.startswith(PNG_HEADER):
        raise ValueError("Expected a PNG image of at most 40 MiB.")
    width, height = struct.unpack_from(">II", data, len(PNG_HEADER))
    if not width or not height or width * height > PIXEL_LIMIT:
        raise ValueError("Clipboard image exceeds the pixel limit.")
    xclip = ("xclip", "-selection", "clipboard")
    subprocess.run((*xclip, "-target", "image/png", "-in", "-silent"),
                   input=data, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                   check=True, timeout=3)
    targets = subprocess.check_output((*xclip, "-target", "TARGETS", "-out"), timeout=3)
    if b"image/png" not in targets.splitlines():
        raise ValueError("Could not set the remote image clipboard.")


if __name__ == "__main__":
    try:
        set_image(sys.stdin.buffer)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
    print("OK")
