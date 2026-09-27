//! Ocean: the open sea south of the land, from a spectrum the wind sets, out
//! to the horizon, breaking on the beach along the coast. Buoys ride it
//! through the item's queries, so they sit on the waves that are drawn, and a
//! moored ship floats on the push the sea puts on its hull.

use std::sync::Arc;

use eframe::egui;
use glam::{DVec2, DVec3, Mat4, Quat, Vec2, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{Colour, FrameData, Material, NodeId, primitives};
use viewport_lib_liquid::{
    HeightField, LiquidItem, LiquidKind, Ocean as Sea, OceanField, OceanSpectrum, WaveSet,
};

use super::look_ui;
use crate::model::Model;
use crate::ship::Ship;
use crate::stage::{self, BEACH_FOOT, OCEAN_CENTRE, OCEAN_LEVEL};

/// Where the buoys are moored, about the sea's middle.
const BUOYS: [[f32; 2]; 5] = [
    [0.0, 0.0],
    [9.0, -14.0],
    [-16.0, -6.0],
    [22.0, 10.0],
    [-8.0, 24.0],
];

/// Where the ship is moored, about the sea's middle, and which way its bow
/// points, in radians from +X.
const SHIP_AT: [f32; 2] = [-4.0, -22.0];
const SHIP_HEADING: f32 = 0.25;

const SEED: u64 = 17;

/// The ground along the south shore, for the sea to break on and
/// run up: the beach from a little above the highest swash down to where the
/// sea is too deep to feel it.
fn shore() -> HeightField {
    let (cell, cols, rows) = (1.0, 801u32, 91u32);
    let origin = DVec2::new(-400.0, f64::from(BEACH_FOOT) - 2.0);
    let heights = (0..rows)
        .flat_map(|y| (0..cols).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = origin + DVec2::new(x as f64, y as f64) * cell as f64;
            stage::ground_height(p.x as f32, p.y as f32)
        })
        .collect();
    HeightField::new(origin, cell, cols, rows, heights)
}

/// Clear water, with nothing standing round the horizon to darken what it
/// reflects there: the open sea's horizon is bright.
fn sea_water() -> LiquidKind {
    let mut kind = LiquidKind::water();
    kind.look.horizon_shade = 0.0;
    kind
}

pub struct Ocean {
    sea: Sea,
    field: Arc<OceanField>,
    pub spectrum: OceanSpectrum,
    pub kind: LiquidKind,
    /// The wind's direction, in degrees from +X.
    pub heading: f32,
    buoys: Vec<NodeId>,
    /// The ground under the sea along the south shore.
    bed: Arc<HeightField>,
    /// `None` when its asset could not be read.
    ship: Option<Ship>,
    /// The scene time the ship was last stepped to.
    ship_time: Option<f32>,
}

impl Ocean {
    pub fn build(
        instance: &mut ViewportInstance,
        device: &viewport_lib::gpu::Device,
        ship: Option<&Model>,
    ) -> Self {
        let anchor = Vec2::from(OCEAN_CENTRE) + Vec2::from(SHIP_AT);
        let ship = ship.and_then(|model| {
            Ship::new(
                instance,
                model,
                DVec3::new(anchor.x as f64, anchor.y as f64, OCEAN_LEVEL as f64),
                SHIP_HEADING,
            )
        });
        let res = instance.resources_mut();
        let float = res
            .upload_mesh_data(device, &primitives::cylinder(0.6, 1.2, 24))
            .expect("buoy mesh");
        let paint = res
            .upload_material(Material::pbr(Colour::srgb_rgb(0.85, 0.3, 0.08), 0.0, 0.5))
            .expect("buoy material");
        let scene = instance.scene_mut();
        let buoys = BUOYS
            .iter()
            .map(|_| scene.add(Some(float), Mat4::IDENTITY, paint))
            .collect();
        let spectrum = OceanSpectrum {
            wind_speed: 11.0,
            choppiness: 1.1,
            ..Default::default()
        };
        let mut sea = Sea::new(spectrum, SEED);
        let field = sea.at(0.0);
        Self {
            bed: Arc::new(shore()),
            sea,
            field,
            spectrum,
            kind: sea_water(),
            heading: 0.0,
            buoys,
            ship,
            ship_time: None,
        }
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        let scene = instance.scene_mut();
        for node in &self.buoys {
            scene.set_visible(*node, visible);
        }
        if let Some(ship) = &self.ship {
            ship.set_visible(instance, visible);
        }
    }

    fn item(&self, time: f32) -> LiquidItem {
        LiquidItem::new(Arc::clone(&self.field).into(), WaveSet::new(OCEAN_LEVEL))
            .with_kind(self.kind)
            .with_bed(Arc::clone(&self.bed))
            .at_time(time)
    }

    pub fn update(&mut self, instance: &mut ViewportInstance, time: f32) {
        let angle = self.heading.to_radians();
        self.spectrum.wind_direction = Vec2::new(angle.cos(), angle.sin());
        if *self.sea.spectrum() != self.spectrum {
            self.sea = Sea::new(self.spectrum, SEED);
        }
        self.field = self.sea.at(time);
        let item = self.item(time);
        let scene = instance.scene_mut();
        for (node, at) in self.buoys.iter().zip(BUOYS) {
            let xy = Vec2::from(OCEAN_CENTRE) + Vec2::from(at);
            let Some(s) = item.surface_at(xy) else {
                continue;
            };
            // Upright with the sea's tilt, a third of it under water.
            let tilt = Quat::from_rotation_arc(Vec3::Z, s.normal);
            let model = Mat4::from_rotation_translation(
                tilt,
                xy.extend(s.height) + tilt * Vec3::new(0.0, 0.0, 0.2),
            );
            scene.set_local_transform(*node, model);
        }
        if let Some(ship) = &mut self.ship {
            // A step back in time is the clock being reset: start again.
            let dt = match self.ship_time {
                Some(last) if time >= last => time - last,
                _ => {
                    ship.reset();
                    0.0
                }
            };
            if dt > 0.0 {
                ship.step(&item, dt);
            }
            self.ship_time = Some(time);
            ship.place(instance);
        }
    }

    pub fn submit(&self, frame: &mut FrameData, time: f32) {
        frame.scene.items_mut::<LiquidItem>().push(self.item(time));
    }

    pub fn configure(&mut self, key: &str, value: &str) -> Result<(), String> {
        match (key, value) {
            ("wind", v) => self.spectrum.wind_speed = look_ui::number(key, v)?.clamp(0.0, 30.0),
            ("heading", v) => self.heading = look_ui::number(key, v)?,
            ("chop", v) => self.spectrum.choppiness = look_ui::number(key, v)?.clamp(0.0, 2.0),
            ("height", v) => self.spectrum.height = look_ui::number(key, v)?.clamp(0.0, 3.0),
            _ => {
                return look_ui::configure(&mut self.kind.look, key, value)
                    .unwrap_or_else(|| Err(format!("ocean has no option {key}={value}")));
            }
        }
        Ok(())
    }

    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Ocean");
        ui.label("The open sea, from a spectrum the wind sets, out to the horizon. The wind raises the waves; crests are pulled sharp, and break white where the surface squeezes together. The buoys ride it through the item's queries, and the ship floats on the push the sea puts on its hull, moored so it stays in view.");
        ui.separator();
        ui.add(egui::Slider::new(&mut self.spectrum.wind_speed, 0.0..=20.0).text("wind m/s"));
        ui.add(egui::Slider::new(&mut self.heading, -180.0..=180.0).text("wind heading"));
        ui.add(egui::Slider::new(&mut self.spectrum.choppiness, 0.0..=1.6).text("choppiness"));
        ui.add(egui::Slider::new(&mut self.spectrum.height, 0.0..=2.0).text("height"));
    }
}
