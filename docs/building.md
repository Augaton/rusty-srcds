# Building from source

[Rusty SRCDS](../README.md) | [Français](fr/building.md) | [Русский](ru/building.md)

## Windows

1. Install the [Rust toolchain](https://rustup.rs/) (stable, `x86_64-pc-windows-msvc`) and the Visual Studio Build Tools with the "Desktop development with C++" workload.
2. Open a terminal in the repository folder and build:

```sh
cargo build --profile dist -p lemni
```

3. The server is `target/dist/lemni.exe`. Copy it into your server folder as `srcds_win64.exe` (and `srcds.exe` if you use it).

If the LuaJIT build fails with a "command not found" error in PowerShell, clear the `NoDefaultCurrentDirectoryInExePath` environment variable for that terminal and build again.

## Linux

1. Install the build tools and the Rust toolchain:

```sh
sudo apt install build-essential pkg-config git curl
curl https://sh.rustup.rs -sSf | sh
```

2. Build in the repository folder:

```sh
cargo build --profile dist -p lemni
```

3. The server is `target/dist/lemni`. Copy it into your server folder as `rusty_srcds`, together with `dist/linux/srcds_run` and `dist/linux/srcds_run_x64`, and make them executable (`chmod +x rusty_srcds srcds_run srcds_run_x64`).

## Linux build from Windows

The published Linux package is built with `cargo-zigbuild` against glibc 2.17, so it runs on old and new distributions. The same build works from Windows:

1. Install `zig` (for example `pip install ziglang`) and `cargo install cargo-zigbuild`.
2. Make sure a `make` is in the `PATH` (MSYS2 `C:/msys64/usr/bin` works).
3. Build:

```sh
rustup target add x86_64-unknown-linux-gnu
set LUAJIT_XCFLAGS=-DLUAJIT_UNWIND_EXTERNAL
cargo zigbuild --profile dist -p lemni --target x86_64-unknown-linux-gnu.2.17
```

## Release packages

`python dist/package.py release` builds both systems and writes `windows.zip`, `linux.zip` and `version.txt` (it does the Linux cross build above for you). Set `RUSTY_SIGNING_KEY` to a key file to sign the packages (`windows.zip.sig`, `linux.zip.sig`). The signing tool is in `tools/sign` (`lemni-sign keygen`, `lemni-sign sign`). Servers only install packages signed with the key whose public half is `RELEASE_PUBLIC_KEY` in `server/src/updater.rs`.

The compiler makes a server that costs about 8% less processor time when it knows what a busy server executes. `python dist/pgo.py server.profdata <folder>` records it: it builds a server that counts what it runs, downloads the game content into the folder, and plays a scene with 40 players for 90 seconds. Then build with `RUSTY_PGO_PROFILE=server.profdata python dist/package.py release`. A profile is only good for the sources it was recorded with. It needs `rustup component add llvm-tools`, and each system records its own.

Releases are made by GitHub Actions ([release.yml](../.github/workflows/release.yml)). Set the version in `Cargo.toml`, write `patch-notes/X.Y.Z.md`, then push the tag `vX.Y.Z`: both systems record a profile, then they are built, tested, signed with the `RELEASE_SIGNING_KEY` secret and published. Servers with `auto_update = true` install the new version from there.

Some tests and examples need Garry's Mod game files. They read them from a relative `garrysmod` folder, or from the `GMOD_DIR` environment variable where supported.

## Project layout

| Path | Contents |
| --- | --- |
| `server/` | The server executable: networking, game loop, entities, players, vehicles, physics glue, configuration, updater. |
| `crates/gmod/` | Garry's Mod Lua runtime and API. |
| `crates/glua/` | GLua syntax translation and clientside Lua minifier. |
| `crates/physics/` | Physics world, vehicles, ragdolls and player shadows. |
| `crates/movement/` | Player movement, identical to the Source game movement. |
| `crates/proto/`, `crates/netchan/`, `crates/bitbuf/` | Source network protocol and net channel. |
| `crates/sendtable/`, `crates/stringtable/`, `crates/world/` | Networked entity state. |
| `crates/bsp/`, `crates/mdl/`, `crates/vfs/` | Maps, models and the game file system. |
| `crates/nav/`, `crates/ainet/` | Navigation meshes and AI node graphs. |
| `crates/steam/`, `crates/steamcontent/` | Steam server API and Workshop downloads. |
| `crates/a2s/`, `crates/cvar/`, `crates/soundscript/`, `crates/scene/`, `crates/tempent/` | Server queries, console variables, sounds, scenes, temporary entities. |
| `vendor/` | Patched copies of LuaJIT and mlua. |
| `data/` | Reference data used at build time. |
| `dist/` | Packaging scripts, Linux launch scripts, third-party licenses. |
| `tools/` | Development tools (test client, protocol proxy, test module). |
| `patch-notes/` | Release notes for every version. |
