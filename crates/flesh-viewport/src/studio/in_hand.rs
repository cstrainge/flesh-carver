//! The one thing in the hand: a part of the creature that is being dragged, or a dial.
//!
//! For something new to drag, make a struct of what the drag has to know and add it to
//! `holdable!` and to `put_down`. Then, from its own file:
//!
//! - `self.take_hold(grab)` puts it in the hand, or back there after a move.
//! - `self.in_hand.get::<EyeGrab>()`, `get_mut` and `has` look at it.
//! - `self.in_hand.take::<EyeGrab>()` takes it out, to let go of it or to move it.
//!
//! These were fields once, such as `eye_grab`, so older branches may still use those. A joint is
//! not among them: `Studio::grab` can be in use along with a part, which pulls at joints too.

use super::{
    Studio, bows::BowGrab, expressions::TugGrab, eyes::EyeGrab, faces::FaceGrab, fan::FanGrab,
    group::GroupGrab, joint_gizmo::JointGrab, limbs::LimbGrab, limits::TurnGrab, mouths::JawGrab,
    muscle_groups::MusclesGrab, plates::PlateGrab, segments::SegmentGrab, select::SelectGrab,
    solid_gizmo::SolidGrab, straps::StrapGrab, strings::StringGrab, webs::WebGrab,
};

/// Whatever is in the hand. Each tool asks for its own kind and gets nothing if it is another.
#[derive(Default)]
pub(super) struct InHand(Option<Held>);

/// Something that can be in the hand.
pub(super) trait Holdable: Into<Held> {
    fn of(held: Held) -> Option<Self>;
    fn of_ref(held: &Held) -> Option<&Self>;
    fn of_mut(held: &mut Held) -> Option<&mut Self>;
}

macro_rules! holdable {
    ($($kind:ident($grab:ty),)*) => {
        pub(super) enum Held {
            $($kind($grab),)*
        }

        $(
            impl From<$grab> for Held {
                fn from(grab: $grab) -> Self {
                    Self::$kind(grab)
                }
            }

            impl Holdable for $grab {
                fn of(held: Held) -> Option<Self> {
                    match held {
                        Held::$kind(grab) => Some(grab),
                        _ => None,
                    }
                }

                fn of_ref(held: &Held) -> Option<&Self> {
                    match held {
                        Held::$kind(grab) => Some(grab),
                        _ => None,
                    }
                }

                fn of_mut(held: &mut Held) -> Option<&mut Self> {
                    match held {
                        Held::$kind(grab) => Some(grab),
                        _ => None,
                    }
                }
            }
        )*
    };
}

holdable! {
    Bow(BowGrab),
    Eye(EyeGrab),
    Face(FaceGrab),
    Fan(FanGrab),
    Group(GroupGrab),
    Jaw(JawGrab),
    Joint(JointGrab),
    Limb(LimbGrab),
    Muscles(MusclesGrab),
    Plate(PlateGrab),
    Segment(SegmentGrab),
    Select(SelectGrab),
    Solid(SolidGrab),
    Strap(StrapGrab),
    String(StringGrab),
    Tug(TugGrab),
    Turn(TurnGrab),
    Web(WebGrab),
}

impl InHand {
    pub fn has<T: Holdable>(&self) -> bool {
        self.get::<T>().is_some()
    }

    pub fn get<T: Holdable>(&self) -> Option<&T> {
        T::of_ref(self.0.as_ref()?)
    }

    pub fn get_mut<T: Holdable>(&mut self) -> Option<&mut T> {
        T::of_mut(self.0.as_mut()?)
    }

    /// Takes it out of the hand. Something of another kind stays there.
    pub fn take<T: Holdable>(&mut self) -> Option<T> {
        T::of(self.0.take_if(|held| T::of_ref(held).is_some())?)
    }
}

impl Studio {
    /// Takes something in the hand, or puts it back there after a move. Anything of another kind
    /// is let go of first, so that what was done with it stays a step to undo.
    pub(super) fn take_hold<T: Holdable>(&mut self, grab: T) {
        if !self.in_hand.has::<T>() && self.in_hand.0.is_some() {
            self.put_down();
        }
        self.in_hand.0 = Some(grab.into());
    }

    /// Lets go of whatever is in the hand, the way its own tool does.
    fn put_down(&mut self) {
        match self.in_hand.0 {
            None => {}
            Some(Held::Bow(_)) => drop(self.bow_release()),
            Some(Held::Eye(_)) => self.eye_release(),
            Some(Held::Face(_)) => self.face_release(),
            Some(Held::Fan(_)) => drop(self.fan_release()),
            Some(Held::Group(_)) => drop(self.group_release()),
            Some(Held::Jaw(_)) => self.jaw_release(),
            Some(Held::Joint(_)) => drop(self.joint_grip_release()),
            Some(Held::Limb(_) | Held::Solid(_)) => drop(self.limb_release()),
            Some(Held::Muscles(_)) => drop(self.muscles_release()),
            Some(Held::Plate(_)) => self.plate_release(),
            Some(Held::Segment(_)) => drop(self.segment_release()),
            Some(Held::Select(_)) => self.select_release(),
            Some(Held::Strap(_)) => drop(self.strap_release()),
            Some(Held::String(_)) => self.finish_string_dial(),
            Some(Held::Tug(_)) => self.tug_release(),
            Some(Held::Turn(_)) => drop(self.turn_release()),
            Some(Held::Web(_)) => self.web_release(),
        }
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;
    use crate::OrbitCamera;

    #[test]
    fn what_was_in_hand_before_can_still_be_undone() {
        let folder = std::env::temp_dir().join(format!("flesh-in-hand-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let document = Document::create(&folder.join("beast.flesh")).unwrap();
        let mut studio = Studio::open(document).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        assert!(studio.eye_press(&camera, camera.ray(0.0, 0.0)));
        studio.eye_release();
        let name = studio.armature.eyes()[0].name.clone();
        let look = |studio: &Studio| (studio.armature.eyes()[0].iris, studio.opening(&name));
        let first = look(&studio);

        // The eye's own dial is still in hand when the one for its lids is taken.
        studio.set_eye_colors([[1.0, 0.0, 0.0]; 2]);
        let red = look(&studio);
        assert_ne!(first, red);
        studio.turn_face(&name, 0.5 * first.1);
        assert!(!studio.in_hand.has::<EyeGrab>() && studio.in_hand.has::<FaceGrab>());
        studio.face_release();
        assert_ne!(look(&studio), red);
        studio.undo();
        assert_eq!(look(&studio), red);
        studio.undo();
        assert_eq!(look(&studio), first);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
