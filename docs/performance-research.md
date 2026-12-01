# Bevy performance research for CoffeeVisual

Research only; no code was changed. Written 2026-11-30 against Bevy 0.18.1, Rust 1.93.1, an M1 Pro (16 GB, Metal). Claims are marked **[0.18]** when they apply to the version we use, **[0.16]**, **[0.17]**, **[0.19]**, **[0.20]** when they come from another release, and **[unverified]** when I am inferring rather than citing. Sources are numbered and listed at the end.

## 1. Short version

The app is already in good shape on the CPU side: the beans are one mesh, one material, one batch, no shadow casting, transforms written only on change, physics parallelised. The headline numbers (164 fps average in Cool at 3,000 beans, headless) say the frame is mostly **GPU-bound with a fixed cost** (300 beans runs at 149 fps, 3,000 at 164 fps: beans are not what limits us). So the biggest wins are in what is drawn *around* the beans: shadow cascades, the number of separate draw calls the roaster and room make, and per-pixel post effects. The second finding is a build setting: the physics code lives in our own crate, which the dev profile compiles at `opt-level = 1`.

### Ranked opportunities (expected gain vs effort and risk)

| # | Opportunity | Expected gain | Effort | Risk | How to measure |
|---|---|---|---|---|---|
| 1 | Compile our own crate at `opt-level = 3` in dev (or move physics to its own crate at 3) | Physics is 2.5 ms of a 6 ms frame at 3,000 beans and 6.9 ms of 10 ms at 5,000; plain optimisation level could plausibly cut it by a third to a half [unverified] | 5 minutes | Slower incremental builds, worse debugging | `scripts/bench.py --physics custom --release` against the dev baseline (it already supports `--release`) |
| 2 | Trim the key light's shadows: 4 cascades out to 14 m becomes 3 cascades out to about 8 m (the room is 6.6 m across), keep the 2048 map | Fewer re-draws of the whole scene (each cascade draws every caster again), 16 MB less GPU memory per dropped cascade | 15 minutes | Slight shadow quality change at far distances (fog hides it) | `COFFEEVISUAL_BENCH` at 300 beans, before and after, same session |
| 3 | Merge the roaster's static parts into one mesh per material (keep only the moving pivots separate) | Fewer draw calls in the main pass *and* in every shadow cascade. Metal has no multi-draw-indirect in 0.18 (see 3.1), so every distinct mesh costs a draw per pass | 1 to 2 days | Medium: tests, part names and click picking use the parts | Count draws in a Metal frame capture; bench at 300 beans |
| 4 | Try `COFFEEVISUAL_AA=msaa` versus the default SMAA on Apple silicon | Unknown, could be a few percent either way (Apple GPUs are tile-based, so MSAA is cheap there [unverified]) | Zero (switch exists) | None | Same bench, 3 runs each |
| 5 | Drop the CPU copy of procedural textures and meshes after upload (`RenderAssetUsages::RENDER_WORLD`) | Saves tens of MB of resident memory (about 45 MB of textures plus mips are held twice today [unverified]) | 1 hour | Low, but anything that reads the pixels later breaks | `footprint <pid>` before and after |
| 6 | Run the physics step on a background task, one step ahead of drawing | Removes the 2.5 to 7 ms physics spike from the frames it lands on, which is what drags the 1%-low (75 fps) far below the average (164 fps) [unverified] | 1 to 2 days | Medium: ordering with the cycle and the commands, determinism | 1%-low fps in `BENCH_SUMMARY` |
| 7 | Switch the bench's memory figure from RSS to `footprint` (what macOS memory pressure counts) | Fixes the false watchdog trips; no runtime gain | 1 hour | None | Compare both for the same run |
| 8 | Strip debug info from dependencies in dev (`[profile.dev.package."*"] debug = false`) | Faster links, smaller binary (145 MB now); no frame-rate change | 5 minutes | None | Build time, binary size |
| 9 | Upgrade to Bevy 0.19/0.20 | Real engine speed-ups for big scenes (0.19), but our scene is not big; needs Rust 1.97+ and a medium migration | Days | Medium | Do later, for features, not for speed |
| 10 | Skip: occlusion culling, meshlets, GPU-driven tweaks, SSAO, dynamic linking in the shipped build | Little or negative on this scene and GPU | n/a | n/a | n/a |

### Recommended first five (in order)

1. **Opt-level 3 for our crate in dev** (and measure with `--release` to see the ceiling). Cheapest, biggest plausible gain for the 5,000-bean target.
2. **Shadow budget**: 3 cascades, shorter range. Measure once, keep if no visible change.
3. **Quiet-machine profiling pass with samply and a Metal frame capture** to find out what the 6 ms fixed cost is made of *before* spending a day on mesh merging (item 3). Everything in section 4 marked [unverified] is a hypothesis this pass should confirm or kill.
4. **Memory**: bench uses `footprint`, procedural textures lose their CPU copy.
5. **Physics off the render path** (item 6), because a game with more beans and more machines will hit the 1%-low first, not the average.

What to skip: see section 5.

## 2. What Bevy 0.18 offers (and what it does not do on a Mac)

### 2.1 GPU-driven rendering: partly available on Metal

Bevy 0.16 introduced GPU-driven rendering: the GPU builds the per-object data (GPU preprocessing), culls, and can draw many meshes with one multi-draw-indirect call, plus a "retained render world" so unchanged objects are not re-extracted each frame [1]. The post gives roughly 3x on a large scene on an Nvidia 4090 under Vulkan [1]. The platform table is what matters for us **[0.16, still the 0.18 situation]**:

| Platform | GPU transform | Multi-draw and GPU culling | Bindless |
|---|---|---|---|
| macOS Metal | yes | **no** | works, lower limits |
| Windows/Linux Vulkan | yes | yes | yes |
| WebGPU | yes | no | no |

[1] So on this machine objects get their transforms built on the GPU, but each batch is still one separate draw call, and there is no GPU-side culling. That is why *draw-call count* (distinct mesh + material combinations, per pass) matters more here than on a gaming PC. I did not find anything in the 0.17 or 0.18 release posts that changes this table [2][3].

### 2.2 What makes a batch, and what breaks one

From the 0.18.1 source (`bevy_pbr/src/render/mesh.rs`, `get_batch_data`), two draws are merged only when they share: the **same pipeline and draw function**, the **same material bind group** (the material's slab), the **same mesh asset**, and the same lightmap slab. Per-instance data (transform, material slot, `MeshTag`) rides in the instance buffer and does not break a batch [src]. Consequences:

- Our beans qualify: one mesh, one material, differing only by `MeshTag`. Confirmed in the code (`bean_material.rs`). The one thing that would split them is a second pipeline variant, for example one bean visible through a different shadow or depth path. They have `NotShadowCaster`, so they appear only in the main opaque pass.
- Every extra mesh (different mesh asset) is a separate draw even with the same material. The roaster has dozens of unique meshes, and **each shadow cascade that overlaps them draws them again**. Merging static parts per material cuts this multiplied cost.
- Skinned meshes and morph targets break batching or fall back to CPU-driven rendering [1]. We have neither.
- `MeshTag` instancing is the intended way to vary per-instance data without more materials, with the documented trade-off of giving up automatic per-material variation [1]. This is what we use.

### 2.3 Culling, LOD, virtual geometry

| Feature | Since | Applies to us? |
|---|---|---|
| Frustum culling (CPU, automatic via `Aabb`) | always | Yes, already on. 5,000 beans each have a bounding box; the bean entities that sit inside the drum or hopper are always in view anyway |
| Occlusion culling (`DepthPrepass` + `OcclusionCulling`) | 0.16 experimental [1]; 0.19 "no longer experimental" [4] | No. Needs a depth prepass (extra cost), the posts say it "won't be faster on all scenes", and our scene is a small open room. Not documented for Metal, so risky |
| Meshlets / virtual geometry | 0.14, BVH culling 0.17 [2] | No. Needs unsupported-on-Metal GPU features at the time of 0.17 [unverified], is for millions of dense triangles, our heaviest mesh is 20 x 14 segments per bean (about 560 triangles) |
| Visibility ranges (LOD distance) | 0.15 | Marginal: beans are tiny but shared; a cheaper bean mesh is already used (20 x 14) |
| Retained render world | 0.16 [1] | Already on; benefits us automatically since most of the scene is static |

### 2.4 Shadows

A `DirectionalLight` with `shadows_enabled` renders the scene once per cascade into one array texture whose layers are `DirectionalLightShadowMap.size` squared [5]. Our key light uses 4 cascades, 2048, out to 14 m (`look.rs:84`, `look.rs:116`). That is 4 x 2048 x 2048 x 4 bytes = 64 MB of depth (assuming 32-bit depth) and up to four extra passes over the casters. Knobs, all documented on the light types [5]:

- `CascadeShadowConfigBuilder`: `num_cascades`, `maximum_distance`, `first_cascade_far_bound`, `overlap_proportion`.
- `DirectionalLightShadowMap { size }` (global), `ShadowFilteringMethod` per camera (we use Gaussian; Hardware2x2 is cheaper, Temporal needs TAA).
- `NotShadowCaster` / `NotShadowReceiver` per entity. Small props that no one sees casting shadows (pendant lamp cords, beam details) are free wins; beans already have it.
- Spot and point lights only cost shadow passes if `shadows_enabled`; ours are all off, which is right [src: `scenery/mod.rs`].
- **[0.19]** `shadows_enabled` was renamed `shadow_maps_enabled` when contact shadows arrived [4]. Contact shadows are an extra per-pixel cost and are not needed here.

### 2.5 Anti-aliasing, bloom, ambient occlusion, environment map

| Effect | Cost shape | Notes for us |
|---|---|---|
| MSAA 4x | Colour and depth memory x4; cost grows with geometry edges | Cheap on tile-based Apple GPUs in general [unverified]; one switch away to test (`COFFEEVISUAL_AA=msaa`) |
| SMAA (our default) | Three full-screen passes; cost scales with pixels | A windowed retina run is 4x the pixels of the 1280x720 headless bench, so this costs more on screen than the bench shows |
| TAA | Needs motion vectors and history; best quality | Needs a prepass; skip |
| Bloom | A chain of down/up-sampled mips; cost scales with pixels | Already gentle; `COFFEEVISUAL_BLOOM=0` to test |
| SSAO | Measured 9 ms per frame here (CLAUDE.md) | Keep off |
| `GeneratedEnvironmentMapLight` | Filters the cubemap once when the image is set [unverified: confirm in a trace that it does not re-run per frame] | Cheap; the source cubemap is only 128 x 128 per face |

### 2.6 ECS, scheduling, tasks

- Systems that do not conflict run in parallel automatically. Heavy work belongs on `ComputeTaskPool` (our physics already does this) or `AsyncComputeTaskPool` (our settle task) [6].
- **Change detection**: `Changed<T>` and writing only on change are already how we work. Note `Query<&mut Transform>` iteration with `*t = x` marks changed even if equal; our code compares first. Good.
- **Fixed timestep**: 64 Hz `FixedUpdate`, catch-up capped at 100 ms. When the app runs at 160 fps most frames have zero or one fixed step; the frames with a step are the slow ones, which shapes the 1%-low [unverified].
- Transform propagation got about 11x faster in 0.16 with dirty-bit subtree skipping [1]; our scene is mostly static so it is already cheap.
- **Observers/Messages** are not performance concerns at our message volumes.

### 2.7 Asset upload

Images and meshes upload to the GPU once as render assets. By default Bevy keeps the CPU copy in `Assets<T>` too (`RenderAssetUsages::default()` is MAIN_WORLD | RENDER_WORLD). Setting `RENDER_WORLD` only drops the CPU copy after extraction [7]. Our procedural textures (brick maps, sacks, wood, concrete) are generated once and never read back, so they are candidates. **[0.19]** also avoids spurious `AssetEvent::Modified` re-uploads [4]; we do not mutate assets after startup, so no gain.

### 2.8 Profiling tools

| Tool | What for | How, on this Mac |
|---|---|---|
| `bevy/trace_tracy` | Per-system and per-render-node timeline | Build with `--features bevy/trace_tracy`, run Tracy GUI of the matching version, connect. Biggest-bang tool for finding which system or render pass is slow [8] |
| `bevy/trace_chrome` | Same data to a JSON file | Open in Perfetto or chrome://tracing; no extra install [8] |
| samply | CPU sampling flame graph | Already installed (`~/.cargo/bin/samply`). `samply record <binary copy>` with the dev profile's debug info |
| Xcode Metal frame capture | GPU time per pass, draw-call list, memory | Run with `METAL_CAPTURE_ENABLED=1`, capture from Xcode attached to the process; works with the headless binary because it still uses Metal [unverified for headless] |
| Metal HUD (`MTL_HUD_ENABLED=1`) | Live GPU FPS overlay | Windowed only; the project rule is to stay headless, so use the bench instead |
| `FrameTimeDiagnosticsPlugin`, `EntityCountDiagnosticsPlugin`, `SystemInformationDiagnosticsPlugin` | Frame time, entity count, process memory in logs | Cheap to add to a bench build [9] |
| `footprint <pid>`, `vmmap --summary <pid>` | The memory number macOS pressure uses | Run during a bench |
| GPU timestamps in traces | Per-render-pass GPU cost | Only a few passes are instrumented so far [1] |

## 3. Upgrading: what 0.19 and 0.20 would buy

Bevy 0.20 needs Rust 1.97+ (from the task brief; I could not confirm the exact MSRV on the release pages). Both releases were summarised from the release posts and migration guides; parts of those long pages were read through a summariser, so exact wording is flagged where it matters.

| Release | Performance items | Matters for us? |
|---|---|---|
| **0.19** (2026-06-19) | `many_cubes` with 1.6M cubes: 49.5 ms to 18.8 ms; `bevy_city` 19.3 to 11.8 ms; GPU clustering of lights about 20x on `many_lights`; sparse mesh uniform uploads; visibility ranges on the GPU; parallel mesh collection; batched depth prepass; "Partial bindless": on an Apple M2 Max frame time +15% and 57 MB less RAM in a 698-material scene [4] | Mostly for scenes with tens of thousands of objects. We have a few hundred. The partial-bindless change is the one that names Metal and is plausibly good for us, but our scene has few materials, so expect a small gain [unverified] |
| 0.19 other | Contiguous query access (SIMD-friendly iteration, 5.6 to 4.9 µs per 10,000 entities, 1.9 µs with AVX2, not on Apple) [4]; render graph as systems; occlusion culling stable | Not relevant to the bean loop (our physics uses its own arrays) |
| **0.20** (2026-10-08) | Per-column change ticks ("132x speedup in our GPU mesh extraction code"), 1.3 to 1.7x faster bulk despawn, weak system ordering (`chain_weak`) to run more systems in parallel, better texture compression (BCn/ASTC) in asset processing, retained UI rendering [10] | Mesh extraction and UI would get cheaper. Texture compression needs an asset pipeline we do not have (everything is procedural) |

**Migration size from 0.18.** Large in general (about 75 numbered items for 0.18 to 0.19, then about 75 more for 0.19 to 0.20) [4][10], but what touches us:

- **0.19**: `Hdr` moved crates, `shadows_enabled` renamed, bloom luma now linear (retune intensity 0.08), the text system moved to Parley (our UI uses `TextFont` with the embedded font, so expect edits across `ui/`), resources-as-components (broad `Query<Entity>` may need `Without<IsResource>`), the mesh view bind group layout changed (our `bean_material.wgsl` imports `bevy_pbr` bits, so recheck it) [4]. Medium.
- **0.20**: WGSL with Bevy's old preprocessor must move to **WESL**: `#import` becomes `import`, `#ifdef` becomes `@if`, module paths change (`bevy_pbr::mesh_view_bindings` becomes `bevy_pbr::render::mesh_view_bindings`), the file is renamed `.wesl`. `MeshTag(x)` becomes `MeshTag::new(x)`. `Tonemapping::None` is now a full passthrough (we use AgX, so no effect) [10]. Medium; our one shader is short.

**Verdict.** Do not upgrade for speed. The engine gains are aimed at scenes 100x ours, and we are GPU-fixed-cost bound. Upgrade when we need a feature (UI widgets and scene tooling for the game, BSN scenes for save data) and when the toolchain moves for another reason. Doing both 0.19 and 0.20 together is cheaper than stopping at 0.19.

## 4. Build and profile settings

Current `Cargo.toml`: dev `opt-level = 1`, dependencies `opt-level = 3`, release `lto = "thin"`, `codegen-units = 1`.

| Setting | Verdict | Why |
|---|---|---|
| `[profile.dev.package.coffee_visual] opt-level = 3` | **Do it** (or 2) | Our physics, mesh generation and texture generation are in this crate, so at level 1 they run unoptimised-ish while Bevy runs at 3. The baseline was taken in this configuration, so the gain is measurable with `bench.py --release` first. Cost: slower rebuilds (the crate is about 15,000 lines, so small), harder step-through debugging |
| Move physics to a workspace crate | Later | Keeps opt-level 3 only for the hot code and fast rebuilds for UI. Worth it once the game grows |
| `debug = false` for dependencies in dev | **Do it** | The dev binary is 145 MB with debug info; dropping it for dependencies speeds links. Keep our own crate's line tables so samply still works |
| `lto = "thin"`, `codegen-units = 1` in release | Already there | Fat LTO adds build time for a gain of a few percent [unverified] |
| `panic = "abort"` in release | Fine, small | Smaller binary; but the bench watchdog and tests rely on unwinding, and a game wants to catch a panic and save. Skip for now |
| `dynamic_linking` | Local iteration only | Faster relinking after changes; it must never be in the packaged `.app`. Use as `cargo run --features bevy/dynamic_linking` if iteration speed hurts |
| mold / lld | **Skip** | mold does not support macOS. Apple's current linker is already fast; no `lld`/`mold` is installed here |
| `target-cpu=native` / `apple-m1` | **Skip** | NEON is already baseline on aarch64, so the gain is a few percent of scheduling at best, and it breaks Intel Mac builds [unverified] |
| Trim Bevy default features | Optional | Reduces compile time and binary size, not frame rate. Do it once we know the game's needs (audio, gamepad) |
| `sccache` | Optional | Helps CI and many worktrees (each worktree builds its own 5 GB target); not installed |

## 5. Applying it to this project

### 5.1 Where the frame goes (what we know)

From `bench-results/baseline.json` (headless, dev profile, 20 s, median of 3, GPU about 90% busy at 300 and 3,000 beans):

| Beans (Cool) | Avg fps | 1%-low fps | Frame ms | Physics ms | GPU % |
|---|---|---|---|---|---|
| 300 | 149 | 76 | 6.7 | 0.5 | 91 |
| 3,000 | 164 | 75 | 6.1 | 2.5 | 91 |
| 5,000 | 99 | 47 | 10.1 | 6.9 | 74 |

Reading it: the frame costs about 6 ms with almost no beans, so most GPU work is the room, roaster, shadows and post effects. At 5,000 beans physics grows past 6 ms and the GPU share drops, so **the physics, not rendering, is the limit past 3,000 beans**. The Drop phase is 1.8 ms at 5,000 because beans sleep or leave.

I attempted a few light headless runs of my own (3,000 beans, 8 s, scenery on/off, SMAA/off). The machine was at a load average of 25 to 45 during them, so the results (63 to 136 fps, 1%-low 7 to 28) are noise and I do not report them as findings. This is why the measurement column above says "measure on a quiet machine": the ladder of experiments needs `--wait-quiet`.

### 5.2 Opportunity details

**A. Own-crate optimisation level (rank 1).** What: add `[profile.dev.package.coffee_visual] opt-level = 3`. Why: the physics hot loops (`sim.rs`, `grid.rs`) are in our crate at level 1, where iterator chains and bounds checks are not optimised away. Expected: a meaningful part of `physics_ms` (6.9 ms at 5,000 beans); the `--release` row in `bench.py` gives the upper bound without changing the dev profile. Measure: `scripts/bench.py --beans 3000,5000 --phases cool --repeat 3 --wait-quiet` with and without.

**B. Shadow budget (rank 2).** What: `num_cascades: 3`, `maximum_distance: 8.0`, `first_cascade_far_bound: 1.5`. Why: the room is 6.6 x 6.3 m and the fog is already ending at 48 m, so cascades out to 14 m cover empty space; each dropped cascade removes one pass over every caster plus 16 MB. The room lights cast no shadows, so only the key light matters. Also add `NotShadowCaster` to the small scenery that cannot be seen in shadow (lamp cords and bolts), if there is any such entity. Measure: bench at 300 beans (the fixed cost) and a screenshot compare via `COFFEEVISUAL_SHOTS`.

**C. Draw-call count (rank 3).** What: after the roaster is built from `Spec`s, merge parts that never move (parent chain contains no controllable pivot) into one mesh per `Mat`, in world space, and keep pivots separate. The click picking and test suite refer to part names, so merge only at spawn and keep the `Spec` data as is. Why: without multi-draw on Metal each unique mesh is a draw call per pass; the shadow passes multiply it by up to 4. The scenery is already batched well (the pallet and sack meshes and prints are shared, about 4 pallets and 22 sacks collapse to a handful of draws). Measure first: a Metal frame capture lists the draws, or add a one-off count of `Mesh3d` entities per frame to the diagnostics. If the count is under about 300 total, skip this item.

**D. Anti-aliasing choice (rank 4).** Test `COFFEEVISUAL_AA=msaa|smaa|off` at 1280x720 and 2560x1440 (the real retina size). SMAA and bloom scale with pixels; headless 1280x720 flatters them.

**E. Memory (ranks 5 and 7).** What the process holds, estimated from the code [unverified, to confirm with `footprint` and `vmmap`]:

| Item | Size |
|---|---|
| Brick maps: 3 textures at 1024 x 1024 RGBA8 with mips (about 5.6 MB each) | 17 MB on the GPU, 17 MB more as the CPU copy |
| Sack prints: 4 textures at 1024 x 1024 with mips | 22 MB GPU, 22 MB CPU copy |
| Concrete floor 1024 x 1024 with mips | 5.6 MB each side |
| Wood 512 x 512 | about 1 MB each side |
| Key light shadow maps, 4 x 2048 x 2048 depth | 64 MB (GPU) |
| Headless target, HDR main texture (RGBA16F, double buffered), bloom mips, SMAA buffers, readback | about 50 MB at 720p (4x at 1440p) |
| Dev binary with debug info (mapped, mostly not resident) | 145 MB on disk |
| Metal shader and pipeline caches, wgpu staging | the rest |

The bench rows range from 279 MB to 1,622 MB peak RSS for the same scene at different counts, which cannot be real: 300 beans (1,514 MB) cannot use 5x more than 5,000 beans (279 MB). That points to how macOS counts memory: RSS includes pages the compressor or GPU driver touched, and it is sensitive to what else is running. **The watchdog should read `footprint` (the figure memory pressure and Activity Monitor use) rather than RSS.** Cutting real memory: drop the CPU copies of generated textures (`RenderAssetUsages::RENDER_WORLD`), trim the shadow maps (item B), and build the sack textures at 512 for the far ones if needed. These are tens of MB, not GB; the watchdog trips are mostly the machine being loaded by other agents.

**F. Physics (ranks 1 and 6, later items).** In order of value:

1. Optimise the crate (A).
2. Pipeline the step: run the 64 Hz step on the compute pool one step ahead and draw the interpolated previous state (the interpolation already exists, `pose_at(i, alpha)`). Frames then never wait for it.
3. Fewer sub-steps when calm: the sim does 4 sub-steps x 2 rounds always. When the awake count is low (hopper in Idle, pan just after Drop) 2 sub-steps are enough; a per-step choice based on the awake-bean count and max speed is a small change [unverified gain].
4. SIMD and layout: positions and radii in structure-of-arrays form so the contact loops auto-vectorise with NEON. Higher effort, uncertain gain; only if profiling with samply shows the pair loop dominates.
5. Island sleeping already exists per bean (`SLEEP_SUBSTEPS = 40`). Sleeping whole groups at once buys little extra.

**G. Update systems and UI.** The measured cost of `animate_beans` is 0.02 to 0.04 ms; the UI redraws only when values change; joints write only while moving. Nothing worth changing now. For the game: keep new screens on the same rule (redraw on change), avoid per-frame `Text` rebuilds for the economy readouts, and use `Display::None` rather than despawning hidden panels.

**H. Future game pressure points.**

- *More beans* (10,000+): the physics cap is 8,000; rendering stays one batch. Past 5,000 the work is physics (F). A "bean cloud" mode that simulates only the bottom layer or only the beans near the camera is a game-design lever.
- *More props*: each new unique mesh multiplies by the shadow passes. Reuse meshes and materials (as sacks and pallets do), mark small props `NotShadowCaster`, consider merging static decoration per material.
- *Several machines*: the roaster is about a hundred entities. Duplicating it duplicates every unique mesh unless the machine's meshes are shared by handle (they are, from `build_parts()`) and static parts are merged (C). Instances sharing mesh handles and material batch together when they are adjacent in sort order.
- *UI screens*: Bevy UI is cheap while static; avoid thousands of text nodes (a long ledger table) and virtualise lists.
- *Save data*: no runtime cost, but load and save should be on the `AsyncComputeTaskPool` so it never stalls a frame.

### 5.3 What to skip

- **Occlusion culling, meshlets, mesh shaders**: scene too small and Metal support unclear.
- **SSAO**: 9 ms measured, keep off.
- **TAA**: needs prepasses and motion vectors for a mostly static scene.
- **Bean mesh decimation**: the swarm bean is already 20 x 14 segments; only the hero bean (96 x 64) is dense and there is one of it.
- **Upgrading Bevy for speed alone** (section 3).
- **`target-cpu=native`, mold, `panic = abort`** (section 4).
- **Dynamic resolution / render scale**: I found no built-in dynamic resolution in 0.18; if the retina cost proves too high, the cheaper step is to let `Settings` offer a render-scale option, but only after measurement.

## 6. Plan

1. **Today (about an hour)**: opt-level 3 for our crate and `debug = false` for deps; bench the ladder with `--wait-quiet` and keep the numbers; try `COFFEEVISUAL_AA=msaa`; trim the shadow cascades and bench again. Update `bench-results/baseline.json` only if the gain is real.
2. **This week**: one profiling pass on a quiet machine with samply (CPU) and a Metal frame capture (draw count, pass costs), and the `footprint` change in `bench.py`. This decides whether to merge static parts (C) and pipeline physics (F2).
3. **When the game design settles**: pipeline the physics, merge static roaster parts, and then revisit the Bevy upgrade for features.

## Sources

[src] Bevy 0.18.1 source read locally: `bevy_pbr-0.18.1/src/render/mesh.rs` (`get_batch_data`, `get_index_and_compare_data`), `bevy-0.18.1/docs/cargo_features.md` (`trace_tracy`, `trace_chrome`, `dynamic_linking`).

1. Bevy 0.16 release notes (GPU-driven rendering and platform table, occlusion culling, MeshTag, transform propagation, GPU timestamps): https://bevy.org/news/bevy-0-16/
2. Bevy 0.17 release notes (virtual geometry BVH culling, data-driven materials, Solari): https://bevy.org/news/bevy-0-17/
3. Bevy 0.18 release notes (no new GPU-driven features; atmosphere, Solari): https://bevy.org/news/bevy-0-18/ and the migration guide https://bevy.org/learn/migration-guides/0-17-to-0-18/ . Also the raw notes shipped with the crate: https://docs.rs/crate/bevy/0.18.1/source/release-content/release_notes.md
4. Bevy 0.19 release notes and the 0.18 to 0.19 migration guide: https://bevy.org/news/bevy-0-19/ and https://bevy.org/learn/migration-guides/0-18-to-0-19/
5. Light and shadow types, 0.18: https://docs.rs/bevy/0.18.1/bevy/light/ (`DirectionalLight`, `CascadeShadowConfigBuilder`, `DirectionalLightShadowMap`, `NotShadowCaster`)
6. Bevy tasks and schedules, 0.18: https://docs.rs/bevy/0.18.1/bevy/tasks/ and the Bevy examples at https://github.com/bevyengine/bevy/tree/v0.18.1/examples
7. Render asset usages: https://docs.rs/bevy/0.18.1/bevy/asset/struct.RenderAssetUsages.html
8. Bevy profiling guide: https://github.com/bevyengine/bevy/blob/v0.18.1/docs/profiling.md
9. Diagnostics plugins: https://docs.rs/bevy/0.18.1/bevy/diagnostic/
10. Bevy 0.20 release notes and the 0.19 to 0.20 migration guide: https://bevy.org/news/bevy-0-20/ and https://bevy.org/learn/migration-guides/0-19-to-0-20/

Honesty note: I read the 0.16 to 0.20 posts through a page-reading helper that truncated long pages, so numbers marked with a quote come from the visible part of each post and the rest is paraphrase. Items 5 to 9 are the documentation locations for features I describe from knowledge of the API; the 0.18.1 source and `cargo_features.md` I checked locally. Exact page anchors were not re-verified.
