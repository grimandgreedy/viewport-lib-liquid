# viewport-lib-liquid

Bodies of water/liquid for [viewport-lib](https://github.com/grimandgreedy/viewport-lib): built as an `ItemTypePlugin`, drawn as a surface over a volume.

https://github.com/user-attachments/assets/9830f523-e781-44ff-aaef-cddaf12c2833

## Get started

```rust
instance.install_plugin(Liquid, &device, &queue)?;
// Each frame:
let item = LiquidItem::patch(centre, half_extent, waves).at_time(t);
frame.scene.items_mut::<LiquidItem>().push(item);
```

## Overview

Install the `Liquid` plugin on setup. Submit a `LiquidItem` for every body of liquid each frame.

A `LiquidItem` holds:

- **A surface** (`LiquidSurface`), which says where the liquid is:
  - `Patch`: a rectangle, for a lake or a pool.
  - `Ocean`: the open sea out to the horizon, worked out each frame by an FFT.
  - `Field`: a `HeightField` the host writes, for a tide or a solver's output.
- **Waves** (`WaveSet`) that move the surface about its rest level.
- **A look** (`LiquidLook`): refraction, absorption with depth, scene and sky reflections, foam at the shore and white water.
- Optionally, **ripples and wakes** from a `RippleSim`, and **rain**, which leaves a ring where each drop lands.

### Ripples and wakes

A `RippleSim` holds the ripples over a square of water that follows a point the host picks, such as the camera. Each frame the host steps it to the scene time with whatever is moving through the water, each as a `Disturber`: a ball with a position, a radius and a velocity. Where they go the sim pushes the water aside, so a bobbing ball sends out rings and a moving one leaves a wake, and it marks a track behind them that draws as a fading trail of foam. A boat is a few disturbers in a row along its hull.

```rust
// Each frame:
sim.step_to(t, &Dynamics::WATER, &boat_disturbers);
let lake = LiquidItem::patch(centre, half_extent, waves)
    .with_ripples(sim.field())
    .at_time(t);
```

### Queries

The item answers on the CPU for the surface it draws, waves and ripples included, at the item's time:

- `surface_at(xy)`: the height and normal of the surface.
- `depth_at(point)`: how far a point is below the surface, negative above it.
- `flow_at(xy)`: the velocity the liquid flows with.
- `push_on(hull, body)`: the force and turn the liquid puts on a floating `Hull` moving as `body`. Apply it in the host's physics and the body rides the waves on screen.

> [!NOTE]
> This is not a fluid solver. The waves, ripples and surf are effects built to look right, and they do most of the time. For a real simulation, run a solver and pass its output in as a `HeightField`.

## Examples

```bash
cargo run --release -p liquid-examples --bin minimal
cargo run --release -p liquid-examples --bin showcase
```

## Versions

| viewport-lib-liquid | viewport-lib |
| --- | --- |
| 0.1.0 | 0.24 |

## Licence

viewport-lib-liquid is licensed under the GNU General Public License v3.0; see [LICENSE](LICENSE). A commercial licence is available through [viewport-lib](https://github.com/grimandgreedy/viewport-lib#licence).
