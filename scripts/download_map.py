"""Install the latest BBBike Shortbread extract; retain the last good map on failure."""

import hashlib
import tempfile
import urllib.request
import zipfile
from pathlib import Path

URL = "https://download.bbbike.org/osm/bbbike/SanktPetersburg/SanktPetersburg.osm.pmtiles-shortbread.zip"
PREFIX = "SanktPetersburg-pmtiles-shortbread/"
NAME = "SanktPetersburg.pmtiles"
DESTINATION = Path(__file__).resolve().parents[1] / "data/maps/spb.pmtiles"


def install(source, destination):
    destination.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(source) as archive:
        expected, name = archive.read(PREFIX + "CHECKSUM.txt").decode().split()
        data = archive.read(PREFIX + NAME)
        # BBBike publishes an MD5 checksum for transfer integrity inside the ZIP.
        if name != NAME or hashlib.md5(data, usedforsecurity=False).hexdigest() != expected:
            raise ValueError("BBBike checksum mismatch")
        if not data.startswith(b"PMTiles\x03"):
            raise ValueError("Expected a PMTiles v3 archive")
    with tempfile.TemporaryDirectory(dir=destination.parent) as directory:
        path = Path(directory) / NAME
        path.write_bytes(data)
        path.replace(destination)


if __name__ == "__main__":
    with urllib.request.urlopen(URL, timeout=90) as response, tempfile.TemporaryFile() as source:
        source.write(response.read())
        install(source, DESTINATION)
    print(f"Installed {DESTINATION} ({DESTINATION.stat().st_size:,} bytes)")
