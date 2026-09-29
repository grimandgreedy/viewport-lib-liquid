# viewport-lib-liquid

Bodies of liquid for [viewport-lib](../../viewport-lib), drawn as a surface over a volume. A body knows its surface (waves, ripples, flow), how it looks (refraction, absorption with depth, reflections, foam), and how deep any point is below it, so floating objects use the same surface that is on screen.

Today the crate draws lakes and pools moved by their waves, ripples and wakes over them, height fields the host writes, and the open sea out to the horizon, breaking on a beach. The scene behind is seen through the surface, bent and fading with depth, the scene and the sky are reflected in it, and it meets the shore with foam and a soft edge. It answers depth and buoyancy queries against the same surface on the CPU.

```rust
instance.install_plugin(Liquid, &device, &queue)?;
// Each frame:
let item = LiquidItem::patch(centre, half_extent, waves).at_time(t);
frame.scene.items_mut::<LiquidItem>().push(item);
```

It does not simulate fluids: solvers belong in a physics engine, and their output comes in as a height field. It does not draw the underwater view (fog and tint under the surface), which is a scatter volume's job, and it does not apply physics forces, which is the host's or its physics engine's.

## Building

```bash
cargo build --release
cargo test --release
cargo run --release -p liquid-minimal
cargo run --release -p liquid-showcase
```

`cargo run --release -p liquid-showcase -- --dump lake` saves the Lake mode's frames as PNG files instead of opening a window; `--help` lists the options and the modes.

The workspace reaches viewport-lib by path, from `../../viewport-lib`.
