#!/usr/bin/env python3
"""Generate offline notices for a locked build, including the active Rust toolchain."""

import argparse
import json
import os
import re
import subprocess
import sys
from html.parser import HTMLParser
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
CRATE_LICENSES = SCRIPTS / "crate-licenses"
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|unlicense)(?:$|[._-])", re.IGNORECASE)
WIN7_LIBRARIES = [("VC-LTL5", "v5.2.2", "EPL-2.0"), ("YY-Thunks", "v1.1.7", "MIT")]


def runtime_packages(target: str, features: str = "") -> list[dict]:
    cmd = ["cargo", "metadata", "--format-version=1", "--locked", "--offline",
           "--filter-platform", target]
    if features:
        cmd.extend(["--features", features])
    meta = json.loads(subprocess.check_output(cmd))
    nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
    root = meta["resolve"]["root"]
    seen, queue = {root}, [root]
    while queue:
        for dep in nodes[queue.pop()]["deps"]:
            # kind 为空表示普通依赖；构建与开发依赖不会进入二进制
            linked = any(kind["kind"] is None for kind in dep["dep_kinds"])
            if linked and dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                queue.append(dep["pkg"])
    packages = [p for p in meta["packages"] if p["id"] in seen and p["id"] != root]
    return sorted(packages, key=lambda p: (p["name"], p["version"]))


def required_text(path: Path, name: str) -> str:
    try:
        text = path.read_text(encoding="utf-8-sig").strip()
    except (OSError, UnicodeError) as err:
        sys.exit(f"cannot read license text for {name}: {err}")
    if not text:
        sys.exit(f"empty license text for {name}: {path}")
    return text


def crate_texts(package: dict, name: str, supplements: dict) -> list[str]:
    root = Path(package["manifest_path"]).parent
    files, notices = set(), []
    for f in root.iterdir():
        if not f.is_file():
            continue
        if f.name.lower().startswith("notice") or f.name.lower() == "license.spdx":
            notices.append(f)
        elif LICENSE_FILE.match(f.name):
            files.add(f)
    if package["license_file"]:
        files.add(root / package["license_file"])
    result = []
    if not files and name in supplements:
        entry = supplements[name]
        files.update(CRATE_LICENSES / f for f in entry["files"])
        result.append(entry["source"])
    if not files:
        sys.exit(f"missing license text: {name}")
    for f in sorted(files):
        text = required_text(f, name)
        if text == package["license"] or re.fullmatch(r"SPDX-License-Identifier:.*", text):
            sys.exit(f"missing license text: {name} ({f.name} contains only an identifier)")
        result.append(text)
    # NOTICE 和 SPDX 清单随附，但不能单独充当许可原文。
    return result + [required_text(f, name) for f in sorted(notices)]


class CopyrightText(HTMLParser):
    def __init__(self):
        super().__init__()
        self.parts = []

    def handle_data(self, data):
        self.parts.append(data)


def rust_library(lines: list[str], texts: dict) -> None:
    rustc = os.environ.get("RUSTC", "rustc")
    version = subprocess.check_output([rustc, "-vV"], encoding="utf-8")
    fields = dict(line.split(": ", 1) for line in version.splitlines() if ": " in line)
    name = f"Rust standard library {fields['release']}"
    lines.append(f"- {name} (Apache-2.0 OR MIT, with exceptions below) "
                 f"https://github.com/rust-lang/rust/tree/{fields['commit-hash']}/library")
    sysroot = subprocess.check_output([rustc, "--print", "sysroot"], encoding="utf-8").strip()
    docs = Path(sysroot) / "share/doc/rust"
    # These files ship with rustc, including in rustup's minimal profile.
    parser = CopyrightText()
    html = required_text(docs / "COPYRIGHT-library.html", name)
    parser.feed(html.split("</head>", 1)[-1])
    parser.close()
    copyright_text = re.sub(r"\n(?:[ \t]*\n)+", "\n\n", "".join(parser.parts)).strip()
    if not copyright_text:
        sys.exit(f"missing copyright text: {name}")
    texts.setdefault(copyright_text, []).append(f"{name} (COPYRIGHT-library.html)")
    for license_id in ("MIT", "Apache-2.0", "BSD-2-Clause", "Unicode-3.0"):
        text = required_text(docs / "licenses" / f"{license_id}.txt", name)
        texts.setdefault(text, []).append(f"{name} ({license_id})")


def build_notices(target: str, features: str = "") -> str:
    packages = runtime_packages(target, features)
    entries = json.loads((CRATE_LICENSES / "sources.json").read_text(encoding="utf-8"))
    supplements = {name: entry for entry in entries for name in entry["packages"]}
    texts: dict[str, list[str]] = {}
    lines = [f"FoldCap includes the following third-party components for {target}.\n"]
    for package in packages:
        name = f"{package['name']} {package['version']}"
        if not package["license"] and not package["license_file"]:
            sys.exit(f"missing license metadata: {name}")
        source = package["repository"] or package["homepage"] or "https://crates.io"
        lines.append(f"- {name} ({package['license'] or 'see text below'}) {source}")
        for text in crate_texts(package, name, supplements):
            texts.setdefault(text, []).append(name)
    if "windows" in target.split("-") and "win7" in re.split(r"[,\s]+", features):
        for project, version, license_id in WIN7_LIBRARIES:
            name = f"{project} {version}"
            repo = f"https://github.com/Chuyu-Team/{project}"
            lines.append(f"- {name} ({license_id}) {repo}/releases/tag/{version}")
            lines.append(f"  Source code: {repo}/archive/refs/tags/{version}.zip")
            text = required_text(SCRIPTS / "licenses" / f"{project}.txt", name)
            texts.setdefault(text, []).append(name)
    rust_library(lines, texts)
    for text, names in texts.items():
        lines.append("\n" + "=" * 78)
        lines.append("Applies to: " + ", ".join(dict.fromkeys(names)))
        lines.append("=" * 78 + "\n")
        lines.append(text)
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("target", help="Rust target triple")
    parser.add_argument("--features", default="", help="Cargo features used for this build")
    parser.add_argument("--output", "-o", help="Write UTF-8 output to file instead of stdout")
    args = parser.parse_args()

    content = build_notices(args.target, args.features)
    if args.output:
        with Path(args.output).open("w", encoding="utf-8", newline="\n") as output:
            output.write(content)
    else:
        if hasattr(sys.stdout, "reconfigure"):
            sys.stdout.reconfigure(encoding="utf-8")
        sys.stdout.write(content)


if __name__ == "__main__":
    main()
