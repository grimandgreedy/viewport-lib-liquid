# viewport-lib-liquid

Bodies of liquid for [viewport-lib](https://github.com/grimandgreedy/viewport-lib), built as an `ItemTypePlugin`: lakes, pools, oceans, drawn as a surface over a volume that the host can query.

https://github.com/user-attachments/assets/9830f523-e781-44ff-aaef-cddaf12c2833


```rust
instance.install_plugin(Liquid, &device, &queue)?;
// Each frame:
let item = LiquidItem::patch(centre, half_extent, waves).at_time(t);
frame.scene.items_mut::<LiquidItem>().push(item);
```

## What it draws

- **Lakes and pools**: a `Patch` moved by travelling waves, with fine ripples and sharp crests.
- **The open sea**: an FFT `Ocean` out to the horizon with whitecaps. Given the ground under it (`with_bed`), its waves break in the shallows and wash up the beach.
- **Host-written surfaces**: a `HeightField`, for a tide or a solver's output.
- **Ripples and wakes**: a `RippleSim` stepped with whatever moves through the water.
- **Rain**: a ring for each drop that lands.
- **The look**: refraction and absorption with depth, scene and sky reflections, shore foam, white water, and Snell's window from below.

It draws on the HDR and LDR paths. Multisampled scenes are not supported.

## Floating things

`surface_at`, `depth_at`, `flow_at` and `push_on` answer on the CPU for the same surface that is drawn, so a floating `Hull` is pushed by the waves on screen.

## What it does not do

- Simulate fluids: real solvers are more in, and their output comes in as a height field.
- Apply physics forces: the host or its physics engine does.
- The haze and tint of the water around an eye under the surface, which is a scatter volume's job: this already exists as a viewport-lib plugin and just needs tuning for this.

## Building

```bash
cargo run --release -p liquid-examples --bin minimal
cargo run --release -p liquid-examples --bin showcase
```

## Licence

viewport-lib-liquid is licensed under the GNU General Public License v3.0; see [LICENSE](LICENSE). A commercial licence is available through [viewport-lib](https://github.com/grimandgreedy/viewport-lib#licence).
