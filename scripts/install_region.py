"""Install or update a validated region in the debuggable Rowan Maps app."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import uuid


PACKAGE = "app.rowanmaps"
ROOT = "no_backup/regions"
REPO = Path(__file__).resolve().parents[1]


def adb(*args, **kwargs):
    return subprocess.run(["adb", *args], check=True, **kwargs)


def run_as(command, **kwargs):
    remote = shlex.join(["run-as", PACKAGE, "sh", "-c", "umask 077; " + command])
    return adb("shell", "-T", remote, **kwargs)


def activate(slot):
    adb("shell", "am", "force-stop", PACKAGE)
    if slot:
        run_as(f"echo {slot} > {ROOT}/{slot}/next && mv {ROOT}/{slot}/next {ROOT}/current")
    else:
        run_as(f"rm -f {ROOT}/current")
    adb("shell", "am", "start", "-W", "-n", f"{PACKAGE}/.MainActivity")


def install(region):
    # Validate on the host. A failed transfer must never replace a usable map.
    manifest = (region / "manifest.json").read_bytes()
    subprocess.run(
        ["cargo", "run", "--locked", "--release", "-p", "map-compiler", "--",
         "validate", "--region", region],
        cwd=REPO, check=True,
    )
    if (region / "manifest.json").read_bytes() != manifest:
        raise ValueError("Region changed during validation")
    metadata = json.loads(manifest)
    files = metadata["files"]
    # The validator checks the exact file set for each manifest version.
    expected = {name: entry["sha256"] for name, entry in files.items()}
    expected["manifest.json"] = hashlib.sha256(manifest).hexdigest()

    slot = uuid.uuid4().hex
    directory = f"{ROOT}/{slot}"
    current = f"{ROOT}/current"
    previous = run_as(f"if test -f {current}; then cat {current}; fi", capture_output=True)
    old = previous.stdout.decode(errors="replace").strip()
    if not re.fullmatch("[0-9a-f]{32}", old):
        old = ""
    run_as(f"mkdir -p {ROOT} && chmod 700 {ROOT} && mkdir {directory}")
    try:
        for name, digest in expected.items():
            path = shlex.quote(f"{directory}/{name}")
            with (region / name).open("rb") as source:
                run_as(f"cat > {path}", stdin=source)
            result = run_as(f"sha256sum {path}", capture_output=True)
            if result.stdout.split()[0].decode() != digest:
                raise ValueError(f"Device checksum mismatch: {name}")
        run_as(f"touch {directory}/.pending")
    except BaseException:
        run_as(f"rm -rf {directory}")
        raise
    try:
        activate(slot)
        # am start only waits for the activity, not the offline map.
        run_as(f"while test -f {directory}/.pending; do sleep 0.2; done", timeout=20)
    except BaseException:
        # If adb disconnects, preserve both slots until we can confirm rollback.
        activate(old)
        run_as(f"rm -rf {directory}")
        raise
    if old:
        run_as(f"rm -rf {ROOT}/{old}")
    print(f"Installed {metadata['region_id']}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("region", type=Path, help="directory produced by map-compiler build")
    parser.add_argument("--serial", help="adb device serial (defaults to ANDROID_SERIAL)")
    args = parser.parse_args()
    if args.serial:
        os.environ["ANDROID_SERIAL"] = args.serial
    install(args.region.resolve())
