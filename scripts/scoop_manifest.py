"""Generate a Scoop manifest from the exact Windows release archive."""
import hashlib
import json
import pathlib
import re
import sys
import zipfile


def manifest(archive, tag, repository):
    if not re.fullmatch(r"v\d+\.\d+\.\d+(?:-preview\.\d+)?", tag):
        raise ValueError("Expected vMAJOR.MINOR.PATCH or a numbered preview tag")
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository):
        raise ValueError("Invalid repository")
    with zipfile.ZipFile(archive) as package:
        if package.namelist() != ["yuque.exe"] or package.testzip() is not None:
            raise ValueError("Invalid Windows release archive")
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    base = f"https://github.com/{repository}"
    result = {
        "version": tag[1:],
        "description": "Rust CLI for authorized Yuque access",
        "homepage": base,
        "architecture": {
            "64bit": {
                "url": f"{base}/releases/download/{tag}/{archive.name}",
                "hash": digest,
            }
        },
        "bin": "yuque.exe",
        "checkver": {"github": base},
        "autoupdate": {
            "architecture": {
                "64bit": {
                    "url": f"{base}/releases/download/v$version/{archive.name}",
                    "hash": {"url": "$baseurl/SHA256SUMS"},
                }
            }
        },
    }
    if "-preview." in tag:
        result.pop("checkver")
        result.pop("autoupdate")
    return result


if __name__ == "__main__":
    archive, tag, repository, output = sys.argv[1:]
    result = manifest(pathlib.Path(archive), tag, repository)
    path = pathlib.Path(output)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(result, indent=4) + "\n", encoding="utf-8")
