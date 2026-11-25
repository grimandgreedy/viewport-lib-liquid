# Changelog

## Unreleased

First release.

- `LiquidItem` and the `Liquid` plugin: bodies of liquid drawn after the opaque scene, seen through, reflecting the scene and the sky, and meeting the shore with foam and a soft edge. Seen from below through Snell's window, with total internal reflection past it. Drawn on the LDR path as well.
- Surfaces: `Patch` with Gerstner waves (`WaveSet`), `HeightField` for heights and flow the host writes, and the open sea from `Ocean` (`OceanSpectrum`, `OceanField`), out to the horizon with whitecaps, breaking on a shore and washing up a beach given the ground under it (`LiquidItem::with_bed`), over only the ground the sea can reach.
- `LiquidItem::wind`: how much wind the surface is open to, so sheltered liquid lies still.
- `LiquidLook` (optics, reflectance, foam, cover, a thin `Film`, bubbles, relief, glow) and `Dynamics`, together a `LiquidKind`, with `LiquidKind::water`.
- `RippleSim` for ripples and wakes on a fixed step, and rain on the surface (`LiquidItem::with_rain`, `RippleSim::set_rain`).
- CPU queries: `surface_at`, `depth_at`, `flow_at`, and buoyancy through `Hull` and `LiquidItem::push_on`.
