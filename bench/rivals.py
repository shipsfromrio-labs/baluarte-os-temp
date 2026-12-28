"""Gets the images of rivals.toml: downloads them, checked against the sums their authors publish, or makes them.

Usage: rivals.py <folder> [name ...]
Writes <folder>/<name>.qcow2 and <folder>/<name>.json, which records exactly what was measured.
"""

import hashlib
import json
import lzma
import re
import subprocess
import sys
import tomllib
import urllib.request
from datetime import UTC, datetime
from pathlib import Path


def request(url):
    # Some mirrors turn Python's own name away.
    return urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "rivals/1"}), timeout=60)


def fetch(url):
    with request(url) as response:
        return response.read().decode()


def published_sum(text, name):
    """The strongest sum listed for `name`: 128 hexadecimal digits for SHA-512, 64 for SHA-256."""
    digits, name = "([0-9a-f]{64}|[0-9a-f]{128})", re.escape(name)
    sums = re.findall(rf"^{digits}\s+\*?{name}$", text, re.MULTILINE)
    sums += re.findall(rf"^SHA(?:256|512) \({name}\) = {digits}$", text, re.MULTILINE)
    if not sums:
        raise SystemExit(f"no published sum for {name}")
    return max(sums, key=len)


def newest(listing, pattern):
    """The last name that the page of a folder links to and `pattern` fits. The names carry their date or version."""
    fits = re.escape(pattern).replace(r"\*", '[^/"]*')
    names = re.findall(rf'href="(?:\./)?({fits})"', listing)
    if not names:
        raise SystemExit(f"nothing here is called {pattern}")
    return max(names)


def settle(url):
    folder, pattern = url.rsplit("/", 1)
    return f"{folder}/{newest(fetch(folder + '/'), pattern)}" if "*" in pattern else url


def locate(rival):
    if "stream" in rival:
        disk = json.loads(fetch(rival["stream"]))["architectures"]["x86_64"]["artifacts"]["qemu"]
        found = disk["formats"]["qcow2.xz"]["disk"]
        return found["location"], found["sha256"]
    url = settle(rival["url"])
    return url, published_sum(fetch(settle(rival["sums"])), url.rsplit("/", 1)[1])


def download(url, expected, target):
    digest = hashlib.new("sha512" if len(expected) == 128 else "sha256")
    unpack = lzma.LZMADecompressor().decompress if url.endswith(".xz") else bytes
    partial, size = target.with_suffix(".partial"), 0
    with request(url) as response, partial.open("wb") as file:
        modified = response.headers["Last-Modified"]
        while block := response.read(1 << 20):
            digest.update(block)
            size += len(block)
            file.write(unpack(block))
    if digest.hexdigest() != expected:
        partial.unlink()
        raise SystemExit(f"{url}: the content does not match the published sum")
    partial.rename(target)
    return modified, size


def versions(manifest):
    return {package["name"]: package["version"] for package in json.loads(manifest)["packages"]}


def make(script, target):
    subprocess.run([Path(__file__).with_name(script), target], check=True)
    listed = target.with_name(f"{target.name}.manifest").read_text(encoding="utf-8")
    return {"made": script, "packages": versions(listed)}


def take(rival, target):
    if "make" in rival:
        return make(rival["make"], target)
    url, expected = locate(rival)
    modified, size = download(url, expected, target)
    return {"url": url, "bytes": size, "sum": expected, "published": modified}


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    rivals = tomllib.loads(Path(__file__).with_name("rivals.toml").read_text(encoding="utf-8"))
    for name in sys.argv[2:] or rivals:
        record = take(rivals[name], folder / f"{name}.qcow2") | {"fetched": datetime.now(UTC).isoformat()}
        (folder / f"{name}.json").write_text(json.dumps(record, indent=1), encoding="utf-8")
        print(name, record.get("published", "made here"), flush=True)
