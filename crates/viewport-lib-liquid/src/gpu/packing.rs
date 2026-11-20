//! An item in the layout the shader reads (`struct Liquid` in surface.wgsl).

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec2};

use crate::item::LiquidItem;
use crate::surface::LiquidSurface;
use crate::waves::MAX_WAVES;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuWave {
    pub dir_k_amp: [f32; 4],
    pub speed_steepness: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct LiquidUniform {
    /// Where the surface's vertices are placed from (a patch's centre at its
    /// rest level), relative to the world origin; w is the time.
    pub centre_rel: [f32; 4],
    /// The same place in world XY; z is the wave count, w one when the eye
    /// is in the liquid.
    pub centre_abs: [f32; 4],
    /// Scale on vertex XY (a patch's half size); z is the flow speed white
    /// water forms at, w the horizon shade.
    pub half_extent: [f32; 4],
    /// Roughness, refraction, shore softness, foam depth.
    pub params: [f32; 4],
    /// Absorption; w is the scene reflection strength.
    pub absorption: [f32; 4],
    /// Scatter colour; w is the caustics' strength.
    pub scatter: [f32; 4],
    /// Foam colour; w is the size of the cover's pieces.
    pub foam: [f32; 4],
    /// Detail scale, strength, drift along X and Y.
    pub detail: [f32; 4],
    /// Emission; w is the bubble rate.
    pub emission: [f32; 4],
    /// Cover colour; w is its coverage.
    pub cover: [f32; 4],
    /// Cover scale, cover roughness, bubble size, cover breakup.
    pub cover_params: [f32; 4],
    /// The ripple field: world XY of its first cell's centre, cell size and
    /// cells a side; no cells when the item has none.
    pub ripples: [f32; 4],
    /// Relief scale and strength; z is how much of a track shows as froth,
    /// less the thicker the liquid; w is the rain.
    pub relief: [f32; 4],
    /// A height field: world XY of its first cell's centre, cell size, and
    /// one when the item has one. An ocean: each cascade's tile size, and
    /// two.
    pub field: [f32; 4],
    /// An ocean's mean square slope in each cascade.
    pub ocean: [f32; 4],
    /// A film's coverage, thickness in micrometres and patch size; w is the
    /// reflectance looking straight down.
    pub film: [f32; 4],
    /// The ground under a sea: world XY of its first cell's centre, cell
    /// size, and one when there is one.
    pub bed: [f32; 4],
    /// A sea's significant wave height, peak period and rest level in world
    /// `z`, for its coast.
    pub coast: [f32; 4],
    pub waves: [GpuWave; MAX_WAVES],
}

/// `item` packed for the shader, with positions relative to `origin`.
pub(crate) fn pack(item: &LiquidItem, origin: DVec3) -> LiquidUniform {
    let look = &item.look;
    let mut u = LiquidUniform::default();
    // Patch grids span [-1, 1] and are scaled to the patch.
    let (place, scale) = match &item.surface {
        LiquidSurface::Patch(patch) => (
            DVec3::new(patch.centre.x, patch.centre.y, item.waves.level as f64),
            patch.half_extent,
        ),
        // A grid over the field, lifted to its heights in the shader.
        LiquidSurface::Field(field) => {
            let (centre, half) = field.bounds();
            (centre.extend(0.0), half)
        }
        // Rings about the eye, in world units, at the sea's level.
        LiquidSurface::Ocean(_) => (
            DVec3::new(origin.x, origin.y, item.waves.level as f64),
            Vec2::ONE,
        ),
    };
    u.centre_rel = [
        (place.x - origin.x) as f32,
        (place.y - origin.y) as f32,
        (place.z - origin.z) as f32,
        item.time,
    ];
    let mut count = 0;
    let waves = item.moving_waves();
    for (slot, w) in u.waves.iter_mut().zip(waves.active()) {
        slot.dir_k_amp = [w.direction.x, w.direction.y, w.wavenumber, w.amplitude];
        slot.speed_steepness = [w.speed, w.steepness, 0.0, 0.0];
        count += 1;
    }
    u.centre_abs = [place.x as f32, place.y as f32, count as f32, 0.0];
    u.half_extent = [scale.x, scale.y, look.rapids, look.horizon_shade];
    u.params = [
        look.roughness,
        look.refraction,
        look.shore_softness,
        look.foam_depth,
    ];
    let a = look.absorption;
    u.absorption = [a[0], a[1], a[2], look.scene_reflection];
    let c = look.scatter_colour;
    u.scatter = [c[0], c[1], c[2], look.caustics];
    let f = look.foam_colour;
    u.foam = [f[0], f[1], f[2], look.cover.piece];
    let detail = item.dynamics.apply_detail(look.detail);
    let wind = item.wind.max(0.0);
    u.detail = [
        detail.scale,
        detail.strength * wind,
        detail.drift.x * wind,
        detail.drift.y * wind,
    ];
    let e = look.emission;
    u.emission = [e[0], e[1], e[2], look.bubbles.rate];
    let cover = look.cover;
    u.cover = [
        cover.colour[0],
        cover.colour[1],
        cover.colour[2],
        cover.coverage,
    ];
    u.cover_params = [
        cover.scale,
        cover.roughness,
        look.bubbles.size,
        cover.breakup,
    ];
    let film = look.film;
    u.film = [
        film.coverage.clamp(0.0, 1.0),
        film.thickness.max(0.0),
        film.scale.max(0.01),
        look.reflectance.clamp(0.0, 1.0),
    ];
    let thin = 1.0 - item.dynamics.viscosity.clamp(0.0, 1.0);
    u.relief = [
        look.relief.scale,
        look.relief.strength,
        thin * thin,
        item.rain.clamp(0.0, 1.0),
    ];
    match &item.surface {
        LiquidSurface::Field(field) => {
            let o = field.origin();
            u.field = [o.x as f32, o.y as f32, field.cell_size(), 1.0];
        }
        LiquidSurface::Ocean(ocean) => {
            let [a, b, c] = ocean.tiles();
            u.field = [a, b, c, 2.0];
            let [a, b, c] = ocean.mean_square_slopes();
            u.ocean = [a, b, c, 0.0];
            u.coast = [
                ocean.significant_height(),
                ocean.peak_period(),
                item.waves.level,
                0.0,
            ];
            if let Some(bed) = &item.bed {
                let o = bed.origin();
                u.bed = [o.x as f32, o.y as f32, bed.cell_size(), 1.0];
            }
        }
        _ => {}
    }
    if let Some(field) = &item.ripples {
        let o = field.origin();
        u.ripples = [
            o.x as f32,
            o.y as f32,
            field.cell_size(),
            field.cells() as f32,
        ];
    }
    u
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::LiquidLook;
    use crate::waves::{Wave, WaveSet};
    use glam::{DVec2, Vec2};

    fn item(waves: WaveSet) -> LiquidItem {
        LiquidItem::patch(DVec2::new(1000.0, -20.0), Vec2::new(5.0, 3.0), waves).at_time(2.5)
    }

    #[test]
    fn layout_matches_the_shader_struct() {
        // Eighteen vec4 fields, then eight waves of two vec4 each.
        assert_eq!(
            std::mem::size_of::<LiquidUniform>(),
            18 * 16 + MAX_WAVES * 32
        );
    }

    #[test]
    fn positions_are_relative_to_the_origin() {
        let u = pack(&item(WaveSet::new(-0.5)), DVec3::new(990.0, -25.0, 1.0));
        assert_eq!(u.centre_rel, [10.0, 5.0, -1.5, 2.5]);
        assert_eq!(&u.centre_abs[..2], &[1000.0, -20.0]);
        assert_eq!(&u.half_extent[..2], &[5.0, 3.0]);
    }

    #[test]
    fn look_is_packed_in_field_order() {
        let look = LiquidLook::WATER;
        let u = pack(&item(WaveSet::new(0.0)).with_look(look), DVec3::ZERO);
        assert_eq!(
            u.params,
            [
                look.roughness,
                look.refraction,
                look.shore_softness,
                look.foam_depth
            ]
        );
        assert_eq!(&u.absorption[..3], &look.absorption);
        assert_eq!(u.absorption[3], look.scene_reflection);
        assert_eq!(&u.scatter[..3], &look.scatter_colour);
        assert_eq!(u.scatter[3], look.caustics);
        assert_eq!(&u.foam[..3], &look.foam_colour);
        assert_eq!(u.detail[..2], [look.detail.scale, look.detail.strength]);
        assert_eq!(u.detail[2..], look.detail.drift.to_array());
    }

    #[test]
    fn kind_is_packed_with_its_dynamics() {
        let mut kind = crate::kind::LiquidKind::water();
        kind.look.emission = crate::glow(1300.0, 6.0);
        kind.look.bubbles.rate = 0.2;
        kind.look.cover.coverage = 0.6;
        kind.look.cover.piece = 0.03;
        kind.dynamics.amplitude = 0.12;
        kind.dynamics.speed = 0.2;
        kind.dynamics.viscosity = 0.85;
        let waves = WaveSet::new(0.0).with_wave(Wave::new(Vec2::X, 4.0, 0.2, 2.0));
        let u = pack(&item(waves).with_kind(kind), DVec3::ZERO);
        let look = kind.look;
        assert_eq!(u.emission[..3], look.emission);
        assert_eq!(u.emission[3], look.bubbles.rate);
        assert_eq!(u.cover[..3], look.cover.colour);
        assert_eq!(u.cover[3], look.cover.coverage);
        assert_eq!(u.foam[3], look.cover.piece);
        assert_eq!(u.half_extent[2..], [look.rapids, look.horizon_shade]);
        assert_eq!(
            u.cover_params,
            [
                look.cover.scale,
                look.cover.roughness,
                look.bubbles.size,
                look.cover.breakup
            ]
        );
        // The waves and ripples as the liquid carries them.
        assert_eq!(u.waves[0].dir_k_amp[3], 0.2 * kind.dynamics.amplitude);
        assert_eq!(u.waves[0].speed_steepness[0], 2.0 * kind.dynamics.speed);
        let detail = kind.dynamics.apply_detail(look.detail);
        assert_eq!(u.detail[1], detail.strength);
    }

    #[test]
    fn waves_are_packed_as_the_cpu_sum_uses_them() {
        let waves = WaveSet::new(0.0)
            .with_wave(
                Wave::new(Vec2::new(3.0, 4.0), std::f32::consts::TAU, 0.2, 1.5).with_steepness(0.4),
            )
            .with_wave(Wave::new(Vec2::X, 0.0, 1.0, 1.0));
        let u = pack(&item(waves), DVec3::ZERO);
        // The zero-wavelength wave is dropped, as the CPU sum drops it.
        assert_eq!(u.centre_abs[2], 1.0);
        assert_eq!(u.waves[0].dir_k_amp, [0.6, 0.8, 1.0, 0.2]);
        assert_eq!(u.waves[0].speed_steepness[..2], [1.5, 0.4]);
        assert_eq!(u.waves[1], GpuWave::default());
    }
}
