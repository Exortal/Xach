"""Build and package Xach for Windows with Python 3.11+ and Inno Setup."""
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
TARGET = "x86_64-pc-windows-msvc"


def notices(packages):
    parts = ["Windows dependency inventory including build and test dependencies.",
             "Phosphor Icons (https://github.com/phosphor-icons/web)",
             (ROOT / "scripts/Phosphor-LICENSE.txt").read_text("utf-8")]
    texts = {}
    for pkg in sorted(packages, key=lambda p: (p["name"], p["version"])):
        if not pkg["source"]:
            continue
        name, version = pkg["name"], pkg["version"]
        base = Path(pkg["manifest_path"]).parent
        paths = [p for p in base.iterdir() if p.is_file() and p.name.upper().startswith(
            ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"))]
        if name == "epaint_default_fonts":
            paths.extend((base / "fonts").glob("*.txt"))
        refs = []
        for path in sorted(paths):
            body = path.read_text("utf-8").strip()
            refs.append(texts.setdefault(body, len(texts) + 1))
        parts.extend([f"{name} {version} | {pkg['license']} | {', '.join(pkg['authors'])}",
                      f"https://crates.io/crates/{name}/{version}"])
        if refs:
            parts.append("Bundled notices " + ", ".join(map(str, refs)))
        elif "Apache-2.0" not in pkg["license"] and pkg["license"] != "BSL-1.0":
            raise ValueError(f"Missing license for {name}")
    for term in ["Apache License", "Boost Software License"]:
        matches = [str(i) for body, i in texts.items() if term in body[:120] and len(body) > 1000]
        if not matches:
            raise ValueError(f"Missing {term}")
        parts.append(f"Shared {term} text in notice {matches[0]}")
    parts.extend(f"\n--- Notice {index} ---\n{body}" for body, index in texts.items())
    return "\n".join(parts).encode()


def compiler():
    if "ISCC" in os.environ:
        paths = [Path(os.environ["ISCC"])]
    else:
        paths = [Path(folder) / "Inno Setup 6/ISCC.exe" for folder in (
            Path(os.environ["LOCALAPPDATA"]) / "Programs", os.environ["ProgramFiles(x86)"],
            os.environ["ProgramFiles"])]
        found = shutil.which("ISCC.exe")
        if found:
            paths.append(Path(found))
    for path in paths:
        if path.is_file() and path.name.lower() == "iscc.exe":
            return path.resolve()
    raise FileNotFoundError("Install Inno Setup 6.7.3 or set ISCC to the path of ISCC.exe")


def release():
    build = subprocess.check_output(
        ["cargo", "build", "--release", "--locked", "--quiet", "--message-format=json-render-diagnostics"],
        cwd=ROOT)
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--offline",
         "--quiet", "--filter-platform", TARGET], cwd=ROOT))
    app, = (p for p in meta["packages"] if p["name"] == "xach" and p["id"] in meta["workspace_members"])
    version = app["version"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(f"Expected a numeric Xach version, got {version}")
    events = [event for event in map(json.loads, build.splitlines()) if event.get("package_id") == app["id"]]
    binary, = (Path(e["executable"]) for e in events if e.get("executable"))
    data = binary.read_bytes()
    pe = int.from_bytes(data[60:64], "little")
    if binary.name != "Xach.exe" or data[pe:pe+6] != b"PE\0\0\x64\x86":
        raise ValueError("Expected an x64 Windows Xach.exe")
    subprocess.run([binary, "--self-test"], check=True, timeout=60)
    return binary, version, meta["packages"]


def stage_files(stage, binary, packages):
    payload = stage / "payload"
    payload.mkdir()
    shutil.copyfile(binary, payload / binary.name)
    shutil.copyfile(ROOT / "desktop/assets/Xach.ico", payload / "Xach-Tripwire.ico")
    (payload / "THIRD-PARTY.txt").write_bytes(notices(packages))
    for name in ["README.md", "LICENSE", "docs/guide.md", "docs/aba-comparison.md"]:
        (payload / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / name, payload / name)
    sources = ["README.md", "LICENSE", "docs/aba-comparison.md", "Cargo.toml", "Cargo.lock", ".gitignore",
               "desktop/Cargo.toml", "desktop/build.rs", "desktop/update.pub", "docs/guide.md", "engine/Cargo.toml",
               "scripts/package.py", "scripts/verify-installer.ps1", "scripts/Phosphor-LICENSE.txt",
               "installer/Xach.iss", "installer/welcome.png",
               "desktop/assets/Xach.ico", "desktop/assets/icon.png",
               "desktop/assets/wordmark-on-light.png", "desktop/assets/wordmark-on-dark.png"]
    for folder in ["desktop/src", "engine/src", "engine/tests"]:
        sources.extend(p.relative_to(ROOT).as_posix() for p in (ROOT / folder).rglob("*.rs"))
    for name in sorted(sources):
        dest = payload / "source" / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / name, dest)


def package():
    iscc = compiler()
    binary, version, packages = release()
    DIST.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="build-", dir=DIST) as temp:
        stage = Path(temp)
        stage_files(stage, binary, packages)
        subprocess.run([iscc, "/Q", f"/DAppVersion={version}", f"/DStage={stage}",
                        ROOT / "installer/Xach.iss"], cwd=ROOT, check=True)
        setup = stage / f"Xach-Setup-{version}-x64.exe"
        data = setup.read_bytes()
        if len(data) < 1024 or data[:2] != b"MZ":
            raise ValueError("Invalid setup executable")
        checks = stage / "SHA256SUMS.txt"
        checks.write_text(f"{sha256(data).hexdigest()}  {setup.name}\n", encoding="ascii")
        setup.replace(DIST / setup.name)
        checks.replace(DIST / checks.name)
        print(DIST / setup.name)


if __name__ == "__main__":
    try:
        package()
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        sys.exit(f"Packaging failed. {exc}")
