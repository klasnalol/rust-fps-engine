#!/usr/bin/env python3
"""Build and package the three native game applications and the sample project."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from urllib.request import urlopen
import zipfile


WORKSPACE = Path(__file__).resolve().parents[1]
APPLICATIONS = ("game-client", "game-editor", "game-server")
TARGETS = ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu")
DXC_URL = (
    "https://github.com/microsoft/DirectXShaderCompiler/releases/download/"
    "v1.8.2505.1/dxc_2025_07_14.zip"
)
DXC_SHA256 = "9ad895a6b039e3a8f8c22a1009f866800b840a74b50db9218d13319e215ea8a4"
DXC_FILES = {
    "bin/x64/dxcompiler.dll": "dxcompiler.dll",
    "bin/x64/dxil.dll": "dxil.dll",
    "LICENSE-LLVM.txt": "licenses/dxc/LICENSE-LLVM.txt",
    "LICENSE-MIT.txt": "licenses/dxc/LICENSE-MIT.txt",
    "LICENSE-MS.txt": "licenses/dxc/LICENSE-MS.txt",
}
SAMPLE_FILES = (
    "examples/arena.map.ron",
    "examples/patrol.wat",
    "examples/art/arena-panel/panel.gltf",
    "examples/art/arena-panel/panel.bin",
    "examples/art/arena-panel/textures/hazard.png",
)


def native_target():
    version = subprocess.check_output(["rustc", "-vV"], cwd=WORKSPACE, text=True)
    return next(
        line.removeprefix("host: ") for line in version.splitlines() if line.startswith("host: ")
    )


def build_binaries(target):
    command = ["cargo", "build", "--locked", "--release", "--target", target]
    for application in APPLICATIONS:
        command.extend(["--bin", application])
    subprocess.run(command, cwd=WORKSPACE, check=True)
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
        cwd=WORKSPACE,
        text=True,
    )
    return Path(json.loads(metadata)["target_directory"]) / target / "release"


def copy_samples(bundle):
    for filename in SAMPLE_FILES:
        destination = bundle / filename
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(WORKSPACE / filename, destination)


def copy_binaries(binary_dir, bundle, suffix):
    for application in APPLICATIONS:
        binary = application + suffix
        shutil.copy2(binary_dir / binary, bundle / binary)


def copy_dxc(bundle, local_archive):
    archive = bundle.parent / "dxc.zip"
    if local_archive:
        archive = local_archive.resolve()
    else:
        with urlopen(DXC_URL, timeout=30) as response, archive.open("wb") as destination:
            max_size = 32 * 1024 * 1024
            data = response.read(max_size + 1)
            if len(data) > max_size:
                raise RuntimeError("DirectX Shader Compiler archive exceeds the size limit")
            destination.write(data)
    with archive.open("rb") as contents:
        if hashlib.file_digest(contents, "sha256").hexdigest() != DXC_SHA256:
            raise RuntimeError("DirectX Shader Compiler archive checksum mismatch")
    with zipfile.ZipFile(archive) as source:
        for member, filename in DXC_FILES.items():
            destination = bundle / filename
            destination.parent.mkdir(parents=True, exist_ok=True)
            with source.open(member) as data, destination.open("wb") as output:
                shutil.copyfileobj(data, output)


def write_quickstart(bundle, prefix, suffix):
    (bundle / "QUICKSTART.txt").write_text(
        "Rust FPS Engine\n"
        "Open a terminal in this extracted folder before running these commands.\n\n"
        "Open the editor\n"
        f"  {prefix}game-editor{suffix}\n\n"
        "Run the local arena with the bundled patrol mod\n"
        f"  {prefix}game-client{suffix} --mod examples/patrol.wat\n\n"
        "Host a dedicated match\n"
        f"  {prefix}game-server{suffix} --bind 127.0.0.1:27015\n"
        "Join from another terminal\n"
        f"  {prefix}game-client{suffix} --server 127.0.0.1:27015\n\n"
        "The editor launches the bundled client for playtests.\n"
        "The headless server can be started without graphics hardware.\n"
        "Desktop graphics require Vulkan on Linux or Direct3D 12 on Windows.\n",
        encoding="utf-8",
    )


def smoke_binaries(bundle, suffix, runner):
    for application in APPLICATIONS:
        help_text = subprocess.check_output(
            [*runner, str(bundle / (application + suffix)), "--help"],
            cwd=bundle,
            text=True,
            timeout=15,
        )
        if "Usage:" not in help_text:
            raise RuntimeError(f"Missing help output from {application}")


def smoke_graphics(bundle, suffix, runner, backend):
    editor_output = subprocess.check_output(
        [*runner, str(bundle / ("game-editor" + suffix)), "--smoke-graphics"],
        cwd=bundle,
        text=True,
        timeout=60,
    )
    if "Read a rendered " not in editor_output or f" editor frame using {backend} " not in editor_output:
        raise RuntimeError(f"Editor did not report a rendered {backend} frame:\n{editor_output}")
    print(editor_output, end="")
    output = subprocess.check_output(
        [
            *runner,
            str(bundle / ("game-client" + suffix)),
            "--mod",
            "examples/patrol.wat",
            "--smoke-frames",
            "3",
        ],
        cwd=bundle,
        text=True,
        timeout=60,
    )
    if f"Graphics backend: {backend}," not in output or "Presented 3 local 3D frames" not in output:
        raise RuntimeError(f"Client exited before presenting the expected frames:\n{output}")
    print(output, end="")


def archive_bundle(bundle, output, windows):
    with tempfile.NamedTemporaryFile(dir=output.parent, delete=False) as temp:
        temporary_path = Path(temp.name)
    try:
        if windows:
            with zipfile.ZipFile(temporary_path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
                for path in sorted(bundle.rglob("*")):
                    if path.is_file():
                        archive.write(path, path.relative_to(bundle.parent).as_posix())
        else:
            with tarfile.open(temporary_path, "w:gz") as archive:
                archive.add(bundle, arcname=bundle.name)
        temporary_path.replace(output)
    finally:
        temporary_path.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=WORKSPACE / "dist", help="Archive directory")
    parser.add_argument("--binaries", type=Path, help="Use this directory of prebuilt executables")
    parser.add_argument("--target", choices=TARGETS, help="Target of the prebuilt executables")
    parser.add_argument("--runner", help="Program that can run cross-built executables, such as wine")
    parser.add_argument("--dxc-archive", type=Path,
                        help="Use a local copy of the pinned Windows DirectX Shader Compiler archive")
    parser.add_argument("--smoke-graphics", action="store_true",
                        help="Render the editor and three client frames before packaging")
    args = parser.parse_args()
    host = native_target()
    target = args.target or host
    if target not in TARGETS:
        parser.error("Packaging supports Linux and Windows x86-64 builds")
    if target != host and (not args.binaries or not args.runner):
        parser.error("Cross-built packages require --binaries and --runner")
    windows = "-windows-" in target
    if args.dxc_archive and not windows:
        parser.error("--dxc-archive requires a Windows target")
    suffix = ".exe" if windows else ""
    prefix = ".\\" if windows else "./"
    runner = [args.runner] if args.runner else []
    binaries = args.binaries.resolve() if args.binaries else build_binaries(target)
    with (WORKSPACE / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["workspace"]["package"]["version"]
    name = f"rust-fps-{version}-{target}"
    output_dir = args.output.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    output = output_dir / f"{name}{'.zip' if windows else '.tar.gz'}"
    with tempfile.TemporaryDirectory() as directory:
        bundle = Path(directory) / name
        bundle.mkdir()
        copy_binaries(binaries, bundle, suffix)
        if windows:
            copy_dxc(bundle, args.dxc_archive)
        copy_samples(bundle)
        write_quickstart(bundle, prefix, suffix)
        smoke_binaries(bundle, suffix, runner)
        if args.smoke_graphics:
            smoke_graphics(bundle, suffix, runner, "Dx12" if windows else "Vulkan")
        archive_bundle(bundle, output, windows)
    print(output)


if __name__ == "__main__":
    main()
