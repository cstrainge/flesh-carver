//! How large the real creature is. It is always sculpted at the same size, and its file says
//! how many times larger the real one is, so that every tool feels the same on a giant as on
//! an ant.

use flesh_creature::Unit;
use flesh_kernel::Field;

use crate::{
    Studio,
    desk::{Action, Desk},
    ground::reach,
    settings::{About, Group, Press, Setting},
};

impl Studio {
    /// How tall the creature is at rest, in the space that it is sculpted in.
    pub fn sculpted_height(&self) -> f32 {
        self.measure_height()()
    }

    /// The same, to find out on the side.
    pub(crate) fn measure_height(&self) -> impl FnOnce() -> f32 + Send + 'static {
        let armature = self.armature.clone();
        move || {
            let rest: Field = armature.compile().expect("the armature is valid");
            reach(&rest, 1.0) + reach(&rest, -1.0)
        }
    }

    /// How many times larger the real creature is.
    pub fn scale(&self) -> f32 {
        let document = self.document.as_ref();
        document.map_or(1.0, |document| document.scale() as f32)
    }

    /// Makes the real creature this tall at rest, in meters, with everything on it. Returns
    /// whether that was possible. It is one step to undo.
    pub fn set_height(&mut self, meters: f64) -> bool {
        let scale = meters / f64::from(self.sculpted_height());
        self.drop_joint();
        let is_done = self.edit_sliders(|document| document.set_scale(scale));
        self.drop_joint();
        is_done
    }

    /// What the artist picked to see sizes in, if they did.
    pub fn unit(&self) -> Option<Unit> {
        self.document.as_ref()?.unit()
    }

    pub fn set_unit(&mut self, unit: Option<Unit>) -> bool {
        self.drop_joint();
        let is_done = self.edit_sliders(|document| document.set_unit(unit));
        self.drop_joint();
        is_done
    }
}

pub fn group(desk: &Desk<'_>) -> Option<Group> {
    let height = desk.height?;
    let shown = desk.unit.unwrap_or(Unit::fitting(height));
    let unit = |label: &str, more: &str, unit: Option<Unit>| {
        Press::new(label, more, Action::Unit(unit)).picked(desk.unit == unit)
    };
    let auto = unit("Auto", "Millimeters, or meters for giants", None);
    let units = Unit::ALL.map(|other| unit(other.name(), "", Some(other)));
    Some(Group {
        title: "Size".to_owned(),
        about: About::Creature,
        settings: vec![
            Setting::Text {
                label: "Height",
                more: "How tall the real creature is. Type any size, such as 80 m, 12 mm or \
                       6 ft 2 in. All of it grows or shrinks along, and your tools feel the same."
                    .to_owned(),
                value: shown.show(height),
                act: Box::new(Action::Height),
            },
            Setting::Choice {
                label: "Show sizes in",
                options: std::iter::once(auto).chain(units).collect(),
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flesh_creature::Document;

    const POST: &str = "\
creature post {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 80cm, 0)]
      radius = 100mm
    }
  }
}
";

    fn post(name: &str) -> Studio {
        let folder = std::env::temp_dir().join(format!("size-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("post.flesh");
        std::fs::write(&path, POST).unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        studio
    }

    #[test]
    fn a_creature_gets_as_tall_as_asked_and_is_sculpted_as_before() {
        let mut studio = post("tall");
        let sphere = studio.flesh().bounding_sphere();
        assert!((studio.sculpted_height() - 1.0).abs() < 1e-3);
        for height in [80.0, 0.012] {
            assert!(studio.set_height(height));
            let real = studio.sculpted_height() * studio.scale();
            assert!((f64::from(real) / height - 1.0).abs() < 1e-3, "{real}");
            assert_eq!(studio.flesh().bounding_sphere(), sphere);
        }
        studio.undo();
        assert!((studio.scale() / 80.0 - 1.0).abs() < 1e-3);
        studio.undo();
        assert_eq!(studio.scale(), 1.0);
        assert!(!studio.set_height(0.0));
    }
}
