"""Download and verify Apache-2.0 Google PDFium binaries into vendor/pdfium/ using stdlib urllib."""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import shutil
import tarfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VENDOR_PDFIUM_DIR = ROOT / "vendor" / "pdfium"
DEFAULT_TAG = "chromium/8193"
USER_AGENT = "Mozilla/5.0 ZunPDF-Setup/1.0"


def _detect_platform_slug() -> tuple[str, Path]:
    """Return (bblanchon archive slug, expected relative shared library path)."""
    sys_name = platform.system().lower()
    machine = platform.machine().lower()
    arch = "arm64" if machine in {"arm64", "aarch64"} else "x64"

    if sys_name == "windows":
        return f"win-{arch}", Path("bin") / "pdfium.dll"
    if sys_name == "darwin":
        return f"mac-{arch}", Path("lib") / "libpdfium.dylib"
    if sys_name == "linux":
        return f"linux-{arch}", Path("lib") / "libpdfium.so"
    raise RuntimeError(f"Unsupported OS for PDFium fetch: {sys_name} ({machine})")


def _resolve_latest_tag() -> str:
    """Query GitHub releases/latest for the newest chromium/<build> tag."""
    req = urllib.request.Request(
        "https://api.github.com/repos/bblanchon/pdfium-binaries/releases/latest",
        headers={"User-Agent": USER_AGENT},
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    tag = data.get("tag_name")
    if not isinstance(tag, str) or not tag:
        raise RuntimeError("Missing tag_name in pdfium-binaries latest release response")
    return tag


def _resolve_asset_digest(tag: str, asset_name: str) -> str | None:
    """Fetch GitHub release metadata to look up an optional sha256 asset digest."""
    quoted = tag.replace("/", "%2F")
    req = urllib.request.Request(
        f"https://api.github.com/repos/bblanchon/pdfium-binaries/releases/tags/{quoted}",
        headers={"User-Agent": USER_AGENT},
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        for asset in data.get("assets", []):
            if asset.get("name") == asset_name:
                digest = asset.get("digest", "")
                if isinstance(digest, str) and digest.startswith("sha256:"):
                    return digest.split(":", 1)[1].lower()
    except Exception:
        return None
    return None


def _extract_archive(archive_path: Path, dest_dir: Path) -> None:
    """Safely extract .tgz archive into a clean staging directory."""
    staging_dir = dest_dir.with_name(f"{dest_dir.name}.staging")
    if staging_dir.exists():
        shutil.rmtree(staging_dir)
    staging_dir.mkdir(parents=True, exist_ok=True)

    with tarfile.open(archive_path, "r:gz") as tf:
        tf.extractall(staging_dir, filter="data")

    if dest_dir.exists():
        shutil.rmtree(dest_dir)
    staging_dir.replace(dest_dir)


def fetch_pdfium(tag: str, force: bool) -> Path:
    """Download and extract PDFium binary if missing or forced; return shared library path."""
    slug, rel_lib = _detect_platform_slug()
    expected_lib = VENDOR_PDFIUM_DIR / rel_lib
    if expected_lib.exists() and expected_lib.stat().st_size > 1_000_000 and not force:
        return expected_lib

    resolved_tag = _resolve_latest_tag() if tag == "latest" else tag
    asset_name = f"pdfium-{slug}.tgz"
    expected_sha = _resolve_asset_digest(resolved_tag, asset_name)
    url = f"https://github.com/bblanchon/pdfium-binaries/releases/download/{resolved_tag}/{asset_name}"
    VENDOR_PDFIUM_DIR.parent.mkdir(parents=True, exist_ok=True)
    tmp_tgz = VENDOR_PDFIUM_DIR.parent / f"{asset_name}.tmp"
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    try:
        hasher = hashlib.sha256()
        with urllib.request.urlopen(req, timeout=180) as resp, tmp_tgz.open("wb") as fh:
            while chunk := resp.read(65536):
                hasher.update(chunk)
                fh.write(chunk)
        actual_sha = hasher.hexdigest().lower()
        if expected_sha and actual_sha != expected_sha:
            raise RuntimeError(f"SHA-256 mismatch for {asset_name}: expected {expected_sha}, got {actual_sha}")
        _extract_archive(tmp_tgz, VENDOR_PDFIUM_DIR)
    finally:
        tmp_tgz.unlink(missing_ok=True)

    if not expected_lib.exists() or expected_lib.stat().st_size <= 1_000_000:
        raise RuntimeError(f"Extracted PDFium library missing or invalid at {expected_lib}")
    return expected_lib


def main() -> int:
    """CLI entrypoint for fetching PDFium binaries."""
    parser = argparse.ArgumentParser(description="Fetch Apache-2.0 Google PDFium binaries.")
    parser.add_argument("--tag", default=DEFAULT_TAG, help="Release tag (e.g., chromium/8193 or 'latest').")
    parser.add_argument("--force", action="store_true", help="Re-download even if library already exists.")
    args = parser.parse_args()

    lib_path = fetch_pdfium(args.tag, args.force)
    size_mb = lib_path.stat().st_size / (1024 * 1024)
    print(f"PDFium ready: {lib_path} ({size_mb:.2f} MB)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
