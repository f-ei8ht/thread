"""Build Thread's desktop icon assets with Python 3 and ImageMagick 7."""

from pathlib import Path
from struct import pack
from subprocess import run
from tempfile import TemporaryDirectory


out = Path(__file__).resolve().parent
body = (out.parent / "thread-mark.svg.inc").read_text()
master = out / "thread.svg"
master.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">\n{body}</svg>\n')


def magick(*args):
    run(["magick", *map(str, args)], check=True)


art = out / "thread-1024.png"
magick("-background", "none", "-size", "1024x1024", master, f"PNG32:{art}")
linux = out / "linux"
linux.mkdir(exist_ok=True)
for size in (16, 22, 24, 32, 48, 64, 128, 256, 512):
    magick(art, "-resize", f"{size}x{size}", f"PNG32:{linux / f'{size}.png'}")
magick(art, "-define", "icon:auto-resize=256,128,96,64,48,40,32,24,20,16", out / "thread.ico")

chunks = bytearray()
with TemporaryDirectory() as tmp:
    mac_art = Path(tmp) / "mac.png"
    slot = Path(tmp) / "slot.png"
    # The source tile spans 896 px; macOS uses an 824 px tile on its 1024 px grid.
    magick(art, "-resize", "942x942", "-background", "none", "-gravity", "center",
           "-extent", "1024x1024", "(", "+clone", "-background", "black",
           "-shadow", "35x12+0+12", ")", "+swap", "-gravity", "center",
           "-compose", "over", "-composite", "-extent", "1024x1024", f"PNG32:{mac_art}")
    for kind, size in ((b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128),
                       (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)):
        magick(mac_art, "-resize", f"{size}x{size}", f"PNG32:{slot}")
        png = slot.read_bytes()
        chunks.extend(pack(">4sI", kind, len(png) + 8) + png)
(out / "thread.icns").write_bytes(pack(">4sI", b"icns", len(chunks) + 8) + chunks)
