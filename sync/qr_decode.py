"""Decode the square module paths emitted by the Rust qrcode SVG renderer."""
from pathlib import Path
import re
import sys

from PIL import Image, ImageDraw
import zxingcpp

svg = Path(sys.argv[1]).read_text()
side = int(re.search(r'width="(\d+)"', svg)[1])
image = Image.new("L", (side, side), 255)
draw = ImageDraw.Draw(image)
for item in re.findall(r'M(\d+) (\d+)h(\d+)v(\d+)', svg):
    x, y, width, height = map(int, item)
    draw.rectangle([x, y, x + width - 1, y + height - 1], fill=0)
result = zxingcpp.read_barcode(image)
assert result is not None
sys.stdout.buffer.write(result.bytes)
