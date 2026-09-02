//! An item in the layout the shader reads (`struct Liquid` in surface.wgsl).

use bytemuck::{Pod, Zeroable};
use glam::DVec3;

use crate::item::LiquidItem;
use crate::surface::LiquidSurface;

/// How many waves the shader's uniform holds.
pub(crate) const MAX_WAVES: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuWave {
    pub dir_k_amp: [f32; 4],
    pub speed: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct LiquidUniform {
    /// Where the surface's vertices are placed from (a patch's centre at its
    /// rest level), relative to the world origin; w is the time.
    pub centre_rel: [f32; 4],
    /// The same place in world XY; z is the wave count.
    pub centre_abs: [f32; 4],
    /// Scale on vertex XY (a patch's half size).
    pub half_extent: [f32; 4],
    /// Body colour; w is the roughness.
    pub body: [f32; 4],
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
    };
    u.centre_rel = [
        (place.x - origin.x) as f32,
        (place.y - origin.y) as f32,
        (place.z - origin.z) as f32,
        item.time,
    ];
    let mut count = 0;
    let waves = item.waves.waves.iter().filter(|w| w.wavelength > 0.0);
    for (slot, w) in u.waves.iter_mut().zip(waves) {
        let dir = w.direction.normalize_or_zero();
        let k = std::f32::consts::TAU / w.wavelength;
        slot.dir_k_amp = [dir.x, dir.y, k, w.amplitude];
        slot.speed = [w.speed, 0.0, 0.0, 0.0];
        count += 1;
    }
    u.centre_abs = [place.x as f32, place.y as f32, count as f32, 0.0];
    u.half_extent = [scale.x, scale.y, 0.0, 0.0];
    let [r, g, b] = look.body_colour;
    u.body = [r, g, b, look.roughness];
    u
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waves::WaveSet;
    use glam::{DVec2, Vec2};

    fn item(waves: WaveSet) -> LiquidItem {
        LiquidItem::patch(DVec2::new(1000.0, -20.0), Vec2::new(5.0, 3.0), waves).at_time(2.5)
    }

    #[test]
    fn layout_matches_the_shader_struct() {
        // Four vec4 fields, then eight waves of two vec4 each.
        assert_eq!(
            std::mem::size_of::<LiquidUniform>(),
            4 * 16 + MAX_WAVES * 32
        );
    }

    #[test]
    fn positions_are_relative_to_the_origin() {
        let u = pack(&item(WaveSet::new(-0.5)), DVec3::new(990.0, -25.0, 1.0));
        assert_eq!(u.centre_rel, [10.0, 5.0, -1.5, 2.5]);
        assert_eq!(&u.centre_abs[..2], &[1000.0, -20.0]);
        assert_eq!(&u.half_extent[..2], &[5.0, 3.0]);
    }
}
