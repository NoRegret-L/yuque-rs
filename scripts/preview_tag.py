"""Select a monotonic CI preview tag without downgrading the Scoop bucket."""
import json
import pathlib
import re
import sys
import tomllib


def version_key(version):
    match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:-preview\.(\d+))?", version)
    if not match:
        raise ValueError("Unsupported Scoop version")
    major, minor, patch, preview = match.groups()
    return int(major), int(minor), int(patch), preview is None, int(preview or 0)


def preview_tag(base, run_number, current):
    if not re.fullmatch(r"\d+\.\d+\.\d+", base) or run_number < 1:
        raise ValueError("Invalid workspace version or CI run number")
    candidate = f"{base}-preview.{run_number}"
    if current and version_key(candidate) < version_key(current):
        raise ValueError("Refusing to downgrade Scoop")
    return "v" + candidate


if __name__ == "__main__":
    cargo, run, bucket = sys.argv[1:]
    base = tomllib.loads(pathlib.Path(cargo).read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    path = pathlib.Path(bucket)
    current = json.loads(path.read_text(encoding="utf-8"))["version"] if path.exists() else None
    print(preview_tag(base, int(run), current))
