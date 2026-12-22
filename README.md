# Greybox Arena

Greybox Arena is a Rust 3D FPS engine and editor. The sample project includes a map made from editable collision blocks, a textured glTF model, a moving AI opponent, and an optional WebAssembly gameplay mod. Both local and dedicated matches use the same 60 Hz Rapier simulation. Rendering uses Vulkan on Linux and DirectX 12 on Windows.

## Build and play

From the workspace root:

```sh
cargo build --locked --workspace
cargo run --locked -p game-editor
cargo run --locked -p game-client
```

Click the 3D window to capture the mouse. Use WASD to move, Space to jump, the mouse to aim, and hold left click to fire. Press R to reload or clear a feed stall, I to inspect the launcher, and Escape to release the mouse. Shots and moving mechanisms use procedural audio, with muzzle flash and drifting smoke. If no audio device is available, the game continues silently.

Linux audio builds require the ALSA development package (`libasound2-dev` on Debian/Ubuntu). No sound asset downloads are needed.

## Build a launcher

1. Open **Weapons** in `game-editor`. Choose **Arc Carbine**, **AR-15 Northstar**, or **AK Emberline** under **Platform presets**, or keep the current design. Drag the depth-buffered **3D assembly** to orbit, use the wheel to zoom, and click a rendered part or its assembly card to select it.
2. Use **Add part**, **Duplicate**, and **Remove** to customize any preset. The part inspector controls its shape, simulation role, position, rotation, size, and tint. Blocks, beveled forms, cylinders, wedges, and coils are built in.
3. Choose a fictional material type for each part, or name a custom material and tune its thermal mass, cooling, wear resistance, and heat tolerance. Part size, role, and material all feed the deterministic bake. A playable assembly needs receiver, barrel, carrier, return spring, magwell, and magazine roles.
4. Open **Action simulation** to choose matching Arc or Flux feed patterns, set magazine capacity, and tune the fictional carrier response, spring return, and feed stability. **Ammunition simulation** controls the cell properties.
5. Click **Bake weapon** to validate the assembly and calculate its game stats. A slower carrier or spring lengthens the cycle. A less stable feed can stall as heat and wear rise. Full wear persists until respawn.
6. Use **Simulation cycle test** to fire and reload the actual 3D model with mechanism and shot sounds. Then use **Play 3D** to try the same model in a match with synchronized audio, muzzle flash, and smoke. Fire until the magazine runs dry, press **R** to reload, and **I** to inspect it. **Save project** keeps the editable parts and their runtime bake.

To launch a saved project from a terminal, pass its map and bake to the client:

```sh
cargo run --release -p game-client -- --map examples/my-arena.map.ron --weapon examples/my-arena.weapon-bake.ron
```

## Author a project

1. Start the editor with `cargo run -p game-editor -- --map examples/my-arena.map.ron`. The Map tab lets you move and resize collision blocks, place player and AI starts, and import glTF or GLB art. PNG and JPEG textures referenced by the model are included in the project import. Use blocks for gameplay collision around imported art.
2. Use the Weapons tab to assemble and bake your launcher. The bake includes projectile speed, damage, heat, cooling, wear, carrier timing, feed behavior, and magazine capacity.
3. Use the Logic tab to add and connect nodes. A Start node runs its connected actions when the match loads. Use the Mods tab to validate and package a WebAssembly module. The sample module changes AI aggression during a match. The [mod API](crates/mod-runtime/README.md) describes the permitted imports.
4. Click **Save project** to write the map, weapon design, bake, and graph as sibling files. Mods are saved as a sibling package. Click **Play 3D** to preview the current project, including unsaved edits. Run the workspace build once first so the editor can find its sibling `game-client`. Use `GAME_CLIENT` to select another executable.

Try the supplied mod from the command line:

```sh
cargo run --locked -p game-client -- --mod examples/patrol.wat
```

## Dedicated matches

```sh
cargo run --locked -p game-server -- --bind 127.0.0.1:27015
cargo run --locked -p game-client -- --server 127.0.0.1:27015
```

Use the same map file and art on each client. Set `--map` on both binaries for a custom arena. Configure the gameplay bake, node graph, and mod with `--weapon`, `--graph`, and `--mod` on the server. Also pass the same `--weapon` bake to each client to display its authored 3D parts; the client treats that copy as visual data. The server owns movement, projectiles, damage, launcher state, and AI. A match admits up to 16 players plus the AI opponent. The UDP protocol is intended for local and trusted LAN sessions. It has no account identity or encryption.

Use matching client and server releases. Version 0.2 adds replicated magazine, action, and reload state to the match protocol.

## Verification

```sh
cargo test --locked --workspace
cargo run --locked -p game-client -- --smoke-frames 10
```

The first command covers asset round trips, baking, gameplay collision, graph evaluation, mod bounds, and the dedicated server under loopback traffic. The second opens a real window, presents ten frames, then exits. See [PLAN.md](PLAN.md) for the acceptance criteria and platform verification status.

Run `python3 scripts/package-game.py` to build a release archive for the host platform. Add `--smoke-graphics` to read back a rendered editor frame and present three client frames before packaging. The Windows archive includes the pinned DirectX Shader Compiler and its validator. Keep both DLLs beside the executables when extracting it. [DirectX Shader Compiler release](https://github.com/microsoft/DirectXShaderCompiler/releases/tag/v1.8.2505.1)

The build workflow runs native Linux and Windows builds and tests. A manual run can also require the Windows DX12 frame checks. [Build workflow](.github/workflows/build-game.yml)
