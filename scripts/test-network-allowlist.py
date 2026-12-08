#!/usr/bin/env python3
"""Exercise the allowlist checker with one permitted and one new destination."""

import importlib.util
import pathlib
import sys
import tempfile


checker_path = pathlib.Path(__file__).with_name("check-network-allowlist.py")
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("network_allowlist_checker", checker_path)
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    source = root / "windows/src"
    source.mkdir(parents=True)
    (source / "app.ts").write_text(
        'const allowed = "https://api.example.net/v1";\n'
        'const forbidden = "https://new.example.org/path";\n',
        encoding="utf-8",
    )
    allowlist = root / "network-allowlist.txt"
    allowlist.write_text("api.example.net # test fixture\n", encoding="utf-8")
    assert checker.check(root, allowlist) == 1
    assert checker.hosts_in_line('const host = "https://api.example.net/v1";') == {
        "api.example.net"
    }

print("Network allowlist checker test passed.")
