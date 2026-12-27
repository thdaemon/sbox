# SPDX-License-Identifier: AGPL-3.0-or-later

"""Build one Cargo binary and copy its reported executable to Meson's output."""

import filecmp
import json
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory


def main():
    cargo, source, output, *args = sys.argv[1:]
    manifest = (Path(source) / "Cargo.toml").resolve()
    output = Path(output)
    name = output.name

    command = [cargo, "build", "--locked", "--bin", name]
    result = subprocess.run(
        [*command, "--message-format=json-render-diagnostics", *args],
        cwd=source,
        stdout=subprocess.PIPE,
    )
    if result.returncode:
        sys.exit(result.returncode)

    executables = []
    for line in result.stdout.splitlines():
        if not line.startswith(b"{"):
            continue
        msg = json.loads(line)
        if (
            msg.get("reason") == "compiler-artifact"
            and msg["target"]["name"] == name
            and "bin" in msg["target"]["kind"]
            and not msg["profile"]["test"]
            and msg["executable"]
            and Path(msg["manifest_path"]).resolve() == manifest
        ):
            executables.append(msg["executable"])

    if len(executables) != 1:
        sys.exit(f"Expected one executable for {name}, got {executables}")

    executable = executables[0]
    if output.exists() and filecmp.cmp(executable, output, shallow=False):
        return

    with TemporaryDirectory(dir=output.parent) as tmp:
        staged = Path(tmp) / name
        shutil.copy(executable, staged)
        staged.replace(output)


if __name__ == "__main__":
    main()
