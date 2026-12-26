use flesh_kernel::{Field, PosedPlate, Vec3};

/// What is turned into a mesh.
#[derive(Clone, Copy)]
pub enum Surface<'a> {
    /// The skin of a creature, without its plates and scars.
    Skin(&'a Field),
    /// One plate or rod.
    Plate(&'a PosedPlate),
}

impl Surface<'_> {
    pub fn distance(self, p: Vec3) -> f32 {
        match self {
            Self::Skin(field) => field.whole_skin(p),
            Self::Plate(plate) => plate.distance(p),
        }
    }

    /// How far it surely is to the surface, inside or outside.
    pub(crate) fn clearance(self, p: Vec3) -> f32 {
        let slope = match self {
            Self::Skin(field) => field.distance(p).slope,
            Self::Plate(plate) => plate.slope(),
        };
        self.distance(p).abs() / slope
    }

    /// A sphere around it.
    pub(crate) fn bounds(self) -> (Vec3, f32) {
        match self {
            Self::Skin(field) => field.bounding_sphere(),
            Self::Plate(plate) => (plate.center, plate.radius + plate.thickness),
        }
    }

    pub(crate) fn gradient(self, p: Vec3) -> Vec3 {
        const H: f32 = 4e-4;
        let along = |e: Vec3| self.distance(p + e * H) - self.distance(p - e * H);
        Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)) / (2.0 * H)
    }

    /// Moves a point that is near the surface onto it.
    pub(crate) fn settle(self, mut p: Vec3) -> Vec3 {
        for _ in 0..12 {
            let value = self.distance(p);
            if value.abs() < 1e-5 {
                break;
            }
            let slope = self.gradient(p);
            p -= slope * (value / slope.length_squared().max(0.25));
        }
        p
    }
}
