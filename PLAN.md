# Custom Rust FPS Engine and Creation Tools

## Summary

Build a Rust engine and integrated editor in stages. The first playable demonstrator will prove the author-to-play workflow: create a map, assemble and bake a weapon and ammunition, add node logic and a WebAssembly mod, then launch a local preview with one AI opponent. The eventual MVP adds dedicated-server multiplayer for 8–16 players.

## Implementation

- Start a Cargo workspace with separate engine, renderer, physics, asset, editor, weapon-simulation, scripting, networking, client, and server components. Use `wgpu` behind a shared renderer interface, targeting DX12 on Windows and Vulkan on Linux. Its documented backends include both APIs. [wgpu backend docs](https://docs.rs/wgpu/latest/wgpu/enum.Backend.html)
- Build one integrated editor for custom map layout and gameplay entities, standard mesh and texture imports, weapon and ammunition assembly, simulation and baking, node graphs, mod packaging, and runtime preview. Store project content in versioned engine formats.
- Make weapon authoring data-driven. An offline deterministic gameplay model calculates heat, wear, failure behavior, and projectile outputs from fictional material and ammo properties. Save validated runtime stats and curves for use in matches. Use Rapier for general 3D physics. [Rapier documentation](https://rapier.rs/docs/)
- Support visual node graphs for common gameplay logic and sandboxed WebAssembly modules for advanced mods. Expose engine features through a constrained host API, with resource limits and no direct filesystem or network access by default. Wasmtime provides an embeddable WebAssembly runtime and sandboxing features. [Wasmtime security documentation](https://docs.wasmtime.dev/security.html)
- Use a fixed-tick, server-authoritative model for the eventual online game: clients send player inputs, the dedicated server simulates gameplay and AI, and clients interpolate replicated state. Keep simulation and rendering separable so the server builds without graphics dependencies.

## Acceptance and Test Plan

- Build and launch the editor and client on Linux and Windows, using Vulkan and DX12 respectively; load an imported asset and a saved custom map.
- In the editor, build a 3D weapon from selectable parts, assign each part a role and fictional material, and bake the weapon/ammunition set; confirm identical inputs and tool versions produce identical baked outputs, and that geometry, heat, and wear change the expected runtime values.
- Round-trip a map and node graph through save/load, then launch the local preview with the baked weapon, a Wasm mod, and one AI opponent.
- Verify a mod cannot access host files or network outside its granted API, and that execution limits stop runaway modules.
- For the eventual MVP, run an 8–16-player dedicated-server match with AI, and exercise packet loss, disconnects, and client state recovery.

## Assumptions

- The empty repository is the starting point; implementation begins by establishing the workspace and build pipeline.
- The first demonstrator is local and editor-led; dedicated multiplayer follows it.
- The weapon simulation targets repeatable, tunable gameplay authoring.
- Map structures and gameplay entities use custom formats; standard visual assets can be imported.

## Implementation decisions

- Playtest opens the native 3D client with a snapshot of the editor's current map, weapon bake, graph, and mod.
- Weapon parts are independent 3D scene objects with built-in shapes, transforms, simulation roles, tints, and fictional material properties. The editor's orbitable assembly view and first-person client share one procedural geometry generator. Part bulk and materials feed the deterministic bake, which emits projectile and heat values plus a heat-dependent wear curve. The runtime applies the bake and animates carrier, spring, and magazine parts at 60 Hz.
- The editor's software preview uses per-pixel depth and part-ID buffers, backface culling, and near-plane clipping to prevent polygon artifacts and provide exact picking. AR-15 Northstar and AK Emberline are stylized, editable platform presets.
- Procedural PCM audio follows shot and mechanism state in the editor bench and client. The client renders alpha-blended muzzle flash and smoke in a depth-tested pass that does not write transparent depth.
- Static map blocks provide Rapier collision. Imported glTF/GLB adds geometry and PNG/JPEG base color textures.
- The dedicated server runs the same arena rules as local play. The client interpolates snapshots. Maps and art are distributed as project assets before joining a trusted LAN session.

## Verification record

| Acceptance check | Evidence |
| --- | --- |
| Linux workspace | The locked workspace build passed, and all 55 tests passed in both debug and release profiles. Clippy passed for all targets with warnings denied. |
| Linux release archive | The extracted client presented Vulkan frames with the bundled map and mod, both locally and after joining the bundled server. The packaging smoke check also read back a 1150×720 Vulkan editor frame. |
| Linux editor and textured 3D playtest | Opened the example on XWayland, imported and saved glTF with its texture, connected a graph node, saved the baked design and mod package, and clicked **Play 3D**. Vulkan rendered 180 frames. |
| 3D part and material authoring | The editor and client share procedural part geometry with role animation. Tests cover every shape, transforms, per-part materials, geometry-dependent action timing, exact part-data round trips, and the original overlapping-polygon failure. The depth-buffered Vulkan editor returned a 1150×720 Weapons-tab frame. |
| Platform presets and audiovisual effects | AR-15 Northstar and AK Emberline pass validation and bake tests. Ten audio tests cover deterministic PCM and mechanism events; client tests cover flash, smoke, and transparent geometry. Vulkan presented 10 first-person frames with the alpha-blended effects pipeline. |
| Local and networked 3D client | The Linux client presented 30 Vulkan frames with the sample mod, then presented 30 more after receiving authoritative state from the dedicated server. |
| Bake and runtime | Tests cover repeatable output, thermal and wear effects, collision, projectile damage, and application of the saved bake, graph, and mod. |
| Mod isolation | Wasmtime tests cover fuel exhaustion, memory ceilings, and rejection of WASI file and network imports. |
| Dedicated match | A loopback integration test runs 16 client connections plus the AI, rejects the 17th player, and verifies server movement, dropped packets, timeout, and rejoin. |
| Windows release archive | Cross-built the three Windows x64 executables, bundled DXC and DXIL, and ran the packaged editor and client on Wine with DXVK and VKD3D-Proton. WGPU selected DX12, returned a 1150×720 editor frame, and presented the 3D sample with the bundled mod. |
| Windows workspace | All 22 Windows-target release tests passed under Wine, including project save and reopen, Wasm limits, and a 16-client match under packet loss with disconnect and rejoin. |
| Linux and Windows interoperability | The extracted Windows client joined the extracted Linux server and rendered 12 frames with replicated state. The Linux client repeated the check against the Windows server under Wine. |
| Native Windows and DX12 | The native Windows MSVC workflow is configured. A run of the editor and client on a Windows desktop remains pending. The Wine checks exercise the DX12 application path through a translation layer. |
