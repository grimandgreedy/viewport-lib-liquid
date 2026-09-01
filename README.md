# viewport-lib-liquid

Bodies of liquid for [viewport-lib](../../viewport-lib), drawn as a surface over a volume. A body knows its surface (its waves), how it looks, and how deep any point is below it, so floating objects use the same surface that is on screen.

Today the crate holds the CPU wave model (`WaveSet::surface_at`, `depth_at`). The item type that draws a body is not built yet.

It does not simulate fluids: solvers belong in a physics engine, and their output comes in as a height field. It does not draw the underwater view (fog and tint under the surface), which is a scatter volume's job, and it does not apply physics forces, which is the host's or its physics engine's.

## Building

```bash
cargo build --release
cargo test --release
```

The workspace reaches viewport-lib by path, from `../../viewport-lib`.
