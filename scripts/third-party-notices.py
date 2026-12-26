#!/usr/bin/env python3
"""汇总随二进制分发的 Rust 依赖及其许可证原文，写到标准输出。

用法：third-party-notices.py <target-triple>
"""

import json
import re
import subprocess
import sys
from pathlib import Path

LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|notice|unlicense)", re.IGNORECASE)


def runtime_packages(target: str) -> list[dict]:
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", target]
        )
    )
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


def main() -> None:
    packages = runtime_packages(sys.argv[1])
    texts: dict[str, list[str]] = {}
    without_text = []
    print("FoldCap includes the following third-party components.\n")
    for package in packages:
        name = f"{package['name']} {package['version']}"
        if not package["license"] and not package["license_file"]:
            sys.exit(f"missing license metadata: {name}")
        source = package["repository"] or package["homepage"] or "https://crates.io"
        print(f"- {name} ({package['license'] or 'see text below'}) {source}")
        files = [
            f
            for f in sorted(Path(package["manifest_path"]).parent.iterdir())
            if f.is_file() and LICENSE_FILE.match(f.name)
        ]
        for file in files:
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(text, []).append(name)
        if not files:
            without_text.append(name)
    if without_text:
        print("\nNo license file is shipped in these packages; the license named above applies:")
        print("  " + ", ".join(without_text))
    for text, names in texts.items():
        print("\n" + "=" * 78)
        print("Applies to: " + ", ".join(dict.fromkeys(names)))
        print("=" * 78 + "\n")
        print(text)


if __name__ == "__main__":
    main()
