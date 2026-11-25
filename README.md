# viewport-lib-liquid

Bodies of liquid for [viewport-lib](../../viewport-lib): lakes, pools and the open sea, drawn as a surface over a volume. A body knows its surface (waves, ripples, flow), how it looks (refraction, absorption with depth, reflections, foam), and how deep any point is below it, so floating objects use the same surface that is on screen.

```rust
instance.install_plugin(Liquid, &device, &queue)?;
// Each frame:
let item = LiquidItem::patch(centre, half_extent, waves).at_time(t);
frame.scene.items_mut::<LiquidItem>().push(item);
```

## What it draws

- Surfaces: a `Patch` (a lake or pool, moved by its waves), a `HeightField` the host writes (a tide, a solver's output), or the open sea from an `Ocean`: a wind-driven spectrum worked out by FFT in three cascades, drawn on rings about the eye out to the horizon, with crests pulled sharp and whitecaps where they break. Given the ground under it (`LiquidItem::with_bed`), a sea's waves break as they come into the shallows, in sections with white water on their faces, and run up the beach as a thin swash that drains back.
- The look of the liquid, as parameters (`LiquidLook`) and how it moves (`Dynamics`). The scene behind is seen through the surface, bent and fading with depth; the scene and the sky are reflected in it; it meets the shore with foam and a soft edge; fast water turns white. Seen from under it, the sky shows only through Snell's window, and past it the surface mirrors what is under the water.
- Sheltered water lies still: `LiquidItem::with_wind(0.0)` stops the drifting ripples.
- Ripples and wakes from a `RippleSim` the host steps with whatever moves through the water, and rain landing on the surface.
- Queries on the CPU against the drawn surface: `surface_at`, `depth_at`, `flow_at`, and `push_on` for the force and turn the liquid puts on a floating `Hull`.

Surfaces draw on the HDR path and on the LDR path. On the LDR path they draw after the see-through content, so see-through items in front of a surface are drawn over. A multisampled scene is not supported, and is reported.

## What it does not do

- Simulate fluids: solvers belong in a physics engine, and their output comes in as a height field.
- Apply physics forces: the host or its physics engine does.
- The haze and tint of the water around an eye under the surface, which is a scatter volume's job.
- Rain falling, wet surfaces and puddles, which belong to viewport-lib-weather.

## Building

```bash
cargo build --release
cargo test --release
cargo run --release -p liquid-examples --bin minimal
cargo run --release -p liquid-examples --bin showcase
```

The `minimal` example is the smallest host: one file that installs the liquid, submits a pool of water each frame and floats a crate on it with `push_on`. Start there.

The GPU tests draw on a real device and skip when there is none.

Features: `gpu` (the item type and its shaders, on by default; off, the crate holds only the data types and the CPU queries), and `wgpu27` or `wgpu30` (match viewport-lib's).

The showcase has a mode per feature: lake, ripples, floating, ocean and rain. `cargo run --release -p liquid-examples --bin showcase -- --dump lake` saves a mode's frames as PNG files instead of opening a window; `--help` lists the options, the views and the modes.

The workspace reaches viewport-lib by path, from `../../viewport-lib`.
