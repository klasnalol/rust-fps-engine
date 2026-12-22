# Gameplay mods

A gameplay mod is a freestanding WebAssembly module. The game loads a `.wasm` binary, a `.wat` source file, or a self-contained `.mod.ron` package. Use the editor's mod panel to validate a module, package it, and select it for the 3D playtest. The [patrol example](../../examples/patrol.wat) changes bot aggression every 180 simulation ticks.

## Host API version 1

Export `mod_tick: () -> ()` to run game logic once per fixed simulation tick. A module instance keeps its WebAssembly globals and memory between ticks.

| Import module | Function | Behavior |
| --- | --- | --- |
| `fps_v1` | `tick_index() -> i32` | Reads the unsigned simulation tick as a 32-bit value. |
| `fps_v1` | `set_ai_aggression(i32)` | Sets bot aggression for the game on a 0–1000 scale. Out-of-range values are clamped and the last call in a tick wins. |

The host applies commands after the tick succeeds. A trap disables the instance and discards its pending commands. Every call has a fresh fuel budget of 100,000 and the module can allocate up to 16 MiB of linear memory. The host links the two gameplay functions above. Imports outside that API, including WASI file and network functions, fail during loading.

The package records its format, version, display name, and the original portable module bytes. Copy the package by itself to share the mod across supported operating systems.

Run a local playtest directly from the workspace:

```sh
cargo run -p game-client -- --mod examples/patrol.wat
```
