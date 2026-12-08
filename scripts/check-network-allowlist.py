#!/usr/bin/env python3
"""Check URL hosts in shipped source against scripts/network-allowlist.txt."""

import argparse
import pathlib
import re
import sys

ROOTS = (
    "windows/src-tauri/src", "windows/src", "windows/hook", "windows/core",
    "android/app/src/main", "JichoBot/Sources", "relay/src", "android/relay/src",
)
SOURCE_SUFFIXES = {".rs", ".ts", ".tsx", ".js", ".mjs", ".kt", ".swift", ".xml"}
URL_HOST = re.compile(r"(?i)\b(?:https?|wss?)://(?:[^/@\s]+@)?((?:[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?\.)+[a-z0-9-]+)(?::\d+)?")
HOST_LITERAL = re.compile(
    r'''["']([a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)+)["']''', re.I
)
LOCAL = {"localhost", "127.0.0.1", "::1", "example.com"}
DOC_HOSTS = {"www.w3.org", "schemas.android.com", "schemas.microsoft.com"}
FIXTURE_HOSTS = {
    "attacker.example", "evil.example", "evil.com", "notgithub.com", "x.dev",
    "arrow.up.forward.app", "my-app-abc123.vercel.app", "my-app-prev.vercel.app",
    "relay.example.workers.dev",
}
PUBLIC_SUFFIXES = {
    "ai", "app", "com", "co", "dev", "edu", "finance", "gg", "gov", "io",
    "me", "net", "org", "tech", "uk", "us", "cloud", "xyz", "info", "biz",
}


def source_files(base):
    for root in ROOTS:
        directory = base / root
        if not directory.exists():
            continue
        for path in directory.rglob("*"):
            if not path.is_file() or path.suffix not in SOURCE_SUFFIXES:
                continue
            if any(part.lower() in {"test", "tests", "__tests__", "examples"} for part in path.parts):
                continue
            if re.search(r"(^|[._-])tests?([._-]|$)", path.name.lower()):
                continue
            yield path


def hosts_in_line(line):
    if line.lstrip().startswith(("//", "/*", "*", "#", "<!--")):
        return set()
    # Remove comments without mistaking URL slashes inside strings for comments.
    code = []
    quote = None
    escaped = False
    index = 0
    while index < len(line):
        char = line[index]
        if quote:
            code.append(char)
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == quote:
                quote = None
            index += 1
            continue
        if char in "\"'`":
            quote = char
            code.append(char)
            index += 1
            continue
        if line.startswith(("//", "/*", "<!--"), index):
            break
        code.append(char)
        index += 1
    line = "".join(code)
    found = {match.group(1).lower().rstrip(".") for match in URL_HOST.finditer(line)}
    for match in HOST_LITERAL.finditer(line):
        host = match.group(1).lower().rstrip(".")
        # A quoted dotted host literal must have a conventional public suffix.
        if host.rsplit(".", 1)[-1] in PUBLIC_SUFFIXES:
            found.add(host)
    return {
        host for host in found
        if host not in LOCAL | DOC_HOSTS | FIXTURE_HOSTS
        and not host.endswith((".example.com", ".example", ".evil.com"))
        and not host.startswith("192.168.")
        and host != "gpu-box.lan"
        and ".." not in host
    }


def check(base, allowlist_path):
    allowed = {
        line.split("#", 1)[0].strip().lower()
        for line in allowlist_path.read_text(encoding="utf-8").splitlines()
        if line.split("#", 1)[0].strip()
    }
    unexpected = []
    for path in source_files(base):
        try:
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        except OSError as error:
            print(f"could not read {path}: {error}", file=sys.stderr)
            return 2
        for number, line in enumerate(lines, 1):
            for host in sorted(hosts_in_line(line) - allowed):
                unexpected.append((path, number, host))
    for path, number, host in unexpected:
        print(f"{path}:{number}: unlisted network host {host}")
    if unexpected:
        return 1
    print("Network host allowlist check passed.")
    return 0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=pathlib.Path, default=pathlib.Path.cwd())
    parser.add_argument("--allowlist", type=pathlib.Path)
    args = parser.parse_args()
    allowlist = args.allowlist or args.root / "scripts/network-allowlist.txt"
    return check(args.root, allowlist)


if __name__ == "__main__":
    raise SystemExit(main())
