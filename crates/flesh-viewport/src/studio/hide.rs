//! Dressing the creature in scales, bark and the like.

use std::{
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
};

use flesh_kernel::{Field, Grain, Hide, Mask, Pelt, Scar, Vec3};

use super::{Body, Change, Studio};
use crate::Dial;

/// The pelt that the creature wears, and the next one. Laying one can take seconds, so
/// that goes on beside everything else, and until it is done the old one stays on.
#[derive(Default)]
pub(crate) struct Wardrobe {
    worn: Option<Worn>,
    next: Option<Receiver<Worn>>,
}

/// A pelt, and what it was made for.
struct Worn {
    pelt: Option<Arc<Pelt>>,
    hides: Vec<Hide>,
    /// The paint of the masks that they lie on.
    paint: Vec<Vec<Scar>>,
    rest: Field,
}

impl Worn {
    fn new(rest: Field, hides: Vec<Hide>, paint: Vec<Vec<Scar>>) -> Self {
        Self {
            pelt: lay(&rest, &hides, &paint),
            hides,
            paint,
            rest,
        }
    }

    fn is_for(&self, rest: &Field, hides: &[Hide], paint: &[Vec<Scar>]) -> bool {
        self.hides == hides && self.paint == paint && rest.is_still(&self.rest)
    }
}

/// Lays a pelt, after painting the masks that it needs.
fn lay(rest: &Field, hides: &[Hide], paint: &[Vec<Scar>]) -> Option<Arc<Pelt>> {
    let mut masks: Vec<Mask> = Vec::new();
    for name in hides.iter().filter_map(|hide| hide.mask.as_ref()) {
        if masks.iter().all(|mask| mask.name() != name) {
            let mut mask = Mask::new(name.clone(), rest);
            mask.follow(rest, paint);
            masks.push(mask);
        }
    }
    Pelt::lay_on(rest, hides, &masks).map(Arc::new)
}

impl Studio {
    /// The strokes of the masks that hides lie on.
    fn patches(&self) -> Vec<Vec<Scar>> {
        let hides = self.armature.hides().iter();
        let masks: Vec<&Arc<str>> = hides.filter_map(|hide| hide.mask.as_ref()).collect();
        if masks.is_empty() {
            return Vec::new();
        }
        let on_one = |scar: &&Scar| scar.mask().is_some_and(|mask| masks.contains(&mask));
        let strokes = self.strokes.iter();
        let strokes = strokes.map(|stroke| stroke.iter().filter(on_one).cloned().collect());
        strokes
            .filter(|stroke: &Vec<Scar>| !stroke.is_empty())
            .collect()
    }

    /// Puts the pelt on flesh that has just been made, and starts on another if it is out
    /// of date.
    pub(super) fn wear_hide(&mut self) {
        self.seen.take();
        let hides = self.armature.hides();
        if hides.is_empty() {
            self.wardrobe = Wardrobe::default();
            return;
        }
        let worn = self.wardrobe.worn.as_ref();
        self.flesh
            .set_hide(worn.and_then(|worn| worn.pelt.as_deref()));
        if self.wardrobe.next.is_some() {
            return;
        }
        let rest = self.armature.compile().expect("the armature is valid");
        // A stroke in hand changes with every move. It counts once it is done.
        if self.sculpting.is_some() && worn.is_some() {
            return;
        }
        let paint = self.patches();
        if worn.is_some_and(|worn| worn.is_for(&rest, hides, &paint)) {
            return;
        }
        let hides = hides.to_vec();
        let (done, next) = channel();
        thread::spawn(move || {
            // Nobody listens anymore if the creature was put away.
            let _ = done.send(Worn::new(rest, hides, paint));
        });
        self.wardrobe.next = Some(next);
    }

    /// Whether another pelt is being laid.
    pub fn is_laying(&self) -> bool {
        self.wardrobe.next.is_some()
    }

    /// Puts on the pelt that was being laid if it is done. Returns whether it was.
    pub fn change_hide(&mut self) -> bool {
        let next = self.wardrobe.next.as_ref();
        let Some(worn) = next.and_then(|next| next.try_recv().ok()) else {
            return false;
        };
        self.dress(worn);
        true
    }

    /// Waits until the creature wears what it should.
    pub fn finish_hide(&mut self) {
        while let Some(next) = &self.wardrobe.next {
            let Ok(worn) = next.recv() else {
                self.wardrobe.next = None;
                return;
            };
            self.dress(worn);
        }
    }

    fn dress(&mut self, worn: Worn) {
        self.wardrobe.next = None;
        self.wardrobe.worn = Some(worn);
        // The body may have changed again since.
        self.wear_hide();
    }

    /// The pelt for the creature as it is now.
    pub(super) fn right_pelt(&self, rest: &Field) -> Option<Arc<Pelt>> {
        let hides = self.armature.hides();
        let paint = self.patches();
        match &self.wardrobe.worn {
            Some(worn) if worn.is_for(rest, hides, &paint) => worn.pelt.clone(),
            _ => lay(rest, hides, &paint),
        }
    }
}

/// Shapes to start from. They leave the size and the colors alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HideLook {
    Pebbles,
    Tiles,
    Shingles,
    Studs,
    Cobbles,
    Bark,
}

impl HideLook {
    pub const ALL: [Self; 6] = [
        Self::Pebbles,
        Self::Tiles,
        Self::Shingles,
        Self::Studs,
        Self::Cobbles,
        Self::Bark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pebbles => "Pebbles",
            Self::Tiles => "Tiles",
            Self::Shingles => "Shingles",
            Self::Studs => "Studs",
            Self::Cobbles => "Cobbles",
            Self::Bark => "Bark",
        }
    }

    fn dress(self, grain: &mut Grain) {
        let [
            long,
            square,
            uneven,
            stagger,
            gap,
            relief,
            rough,
            dome,
            ridge,
            lean,
        ] = match self {
            Self::Pebbles => [1.0, 0.1, 0.5, 0.5, 0.4, 0.2, 0.2, 0.8, 0.0, 0.0],
            Self::Tiles => [1.0, 0.9, 0.1, 0.0, 0.25, 0.08, 0.2, 0.2, 0.0, 0.0],
            Self::Shingles => [1.1, 0.2, 0.1, 0.5, 0.3, 0.2, 0.1, 0.3, 0.2, 0.9],
            Self::Studs => [1.0, 0.7, 0.15, 0.0, 0.6, 0.25, 0.4, 0.7, 1.5, 0.0],
            Self::Cobbles => [1.2, 0.5, 1.0, 0.5, 0.3, 0.12, 0.7, 0.4, 0.0, 0.0],
            Self::Bark => [3.5, 0.6, 0.8, 0.5, 0.7, 0.3, 1.0, 0.5, 0.5, 0.0],
        };
        *grain = Grain {
            long,
            square,
            uneven,
            stagger,
            gap,
            relief,
            rough,
            dome,
            ridge,
            lean,
            ..*grain
        };
    }
}

/// Which part of the skin the dials and colors are for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HideZone {
    #[default]
    All,
    Top,
    Sides,
    Under,
}

impl HideZone {
    pub const ALL: [Self; 4] = [Self::All, Self::Top, Self::Sides, Self::Under];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All over",
            Self::Top => "Top",
            Self::Sides => "Sides",
            Self::Under => "Underside",
        }
    }

    fn of(self, zones: &mut [Grain; 3]) -> &mut [Grain] {
        match self {
            Self::All => zones,
            Self::Top => &mut zones[..1],
            Self::Sides => &mut zones[1..2],
            Self::Under => &mut zones[2..],
        }
    }

    /// The one to show for it.
    fn shown(self, hide: &Hide) -> Grain {
        match self {
            Self::Top => hide.zones[0],
            Self::All | Self::Sides => hide.zones[1],
            Self::Under => hide.zones[2],
        }
    }
}

/// What the Skin tool is set to.
#[derive(Default)]
pub(crate) struct Dressing {
    /// The limb to dress. All of the creature if there is none.
    limb: Option<Arc<str>>,
    /// The mask to dress only a patch of it.
    mask: Option<Arc<str>>,
    zone: HideZone,
    /// The body before the change in hand, the name of the hide if it is not new, and the
    /// hide.
    grab: Option<(Body, Option<Arc<str>>, Hide)>,
}

/// What can be dialed, how far, and where it is.
type GrainDial = (&'static str, [f32; 2], fn(&mut Grain) -> &mut f32);
const DIALS: [GrainDial; 14] = [
    ("Size", [0.004, 0.15], |grain| &mut grain.size),
    ("Long", [0.4, 4.0], |grain| &mut grain.long),
    ("Height", [0.0, 0.4], |grain| &mut grain.relief),
    ("Gaps", [0.0, 1.0], |grain| &mut grain.gap),
    ("Round", [0.0, 1.0], |grain| &mut grain.dome),
    ("Corners", [0.0, 1.0], |grain| &mut grain.square),
    ("Ridge", [0.0, 2.0], |grain| &mut grain.ridge),
    ("Overlap", [0.0, 1.0], |grain| &mut grain.lean),
    ("Uneven", [0.0, 1.0], |grain| &mut grain.uneven),
    ("Cracks", [0.0, 1.0], |grain| &mut grain.rough),
    ("Dirt", [0.0, 1.0], |grain| &mut grain.dirt),
    ("Spots", [0.0, 1.0], |grain| &mut grain.marks),
    ("Speckle", [0.0, 1.0], |grain| &mut grain.speckle),
    ("Missing", [0.0, 0.9], |grain| &mut grain.missing),
];

impl Studio {
    /// Picks the limb under a ray to dress it alone, or all of the creature again if there
    /// is nothing or it was picked before.
    pub fn dress_press(&mut self, origin: Vec3, ray: Vec3) {
        let limb = self.seen().raycast(origin, ray).and_then(|hit| {
            let weights = self.flesh.weights(hit, 0.0);
            let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
            Some(Arc::from(limb_of(&part.name)))
        });
        let is_again = limb == self.dressing.limb;
        self.dressing.limb = limb.filter(|_| !is_again);
    }

    /// The limb that is being dressed, if it is not all of the creature.
    pub fn dressed_limb(&self) -> Option<&str> {
        self.dressing.limb.as_deref()
    }

    /// The number of the mask whose patches are being dressed, if it is not everywhere.
    pub fn hide_mask(&self) -> Option<usize> {
        let mask = self.dressing.mask.as_ref()?;
        self.masks().iter().position(|label| label.name == *mask)
    }

    pub fn set_hide_mask(&mut self, mask: Option<usize>) {
        let label = mask.and_then(|mask| self.masks().get(mask));
        self.dressing.mask = label.map(|label| label.name.clone());
    }

    /// Takes the hides on a mask along when it gets another name.
    pub(super) fn rename_patches(&mut self, old: &Arc<str>, new: &Arc<str>) {
        let hides = self.armature.hides().iter();
        let on_it: Vec<Hide> = hides
            .filter(|hide| hide.mask.as_ref() == Some(old))
            .cloned()
            .collect();
        for mut hide in on_it {
            let before = self.body();
            hide.mask = Some(new.clone());
            let name = hide.name.clone();
            if self.show_hide(&before, Some(&name), &hide).is_some() {
                if let Some(document) = &mut self.document {
                    document.release();
                }
                self.keep(before);
            }
        }
        if self.dressing.mask.as_ref() == Some(old) {
            self.dressing.mask = Some(new.clone());
        }
    }

    pub fn hide_zone(&self) -> HideZone {
        self.dressing.zone
    }

    pub fn set_hide_zone(&mut self, zone: HideZone) {
        self.dressing.zone = zone;
    }

    /// What the limb in hand wears, or all of the creature.
    pub fn hide_in_hand(&self) -> Option<&Hide> {
        let mask = self.hide_mask().and(self.dressing.mask.as_ref());
        let hides = || {
            let hides = self.armature.hides().iter();
            hides.filter(|hide| hide.mask.as_ref() == mask)
        };
        let of_all = || hides().find(|hide| hide.on.is_empty());
        let Some(limb) = &self.dressing.limb else {
            return of_all();
        };
        hides().find(|hide| hide.on.contains(limb)).or_else(of_all)
    }

    /// Puts on another look, as one step to undo.
    pub fn wear_look(&mut self, look: HideLook) {
        let zone = self.dressing.zone;
        self.tailor(|hide| {
            zone.of(&mut hide.zones)
                .iter_mut()
                .for_each(|g| look.dress(g))
        });
        self.hide_release();
    }

    pub fn hide_dials(&self) -> Vec<Dial> {
        let Some(hide) = self.hide_in_hand() else {
            return Vec::new();
        };
        let mut grain = self.dressing.zone.shown(hide);
        let dials = DIALS.iter().map(|(label, range, field)| Dial {
            label: (*label).to_owned(),
            value: *field(&mut grain),
            range: *range,
        });
        dials.collect()
    }

    pub fn set_hide_dial(&mut self, index: usize, value: f32) {
        let zone = self.dressing.zone;
        let Some((_, _, field)) = DIALS.get(index) else {
            return;
        };
        self.tailor(|hide| {
            for grain in zone.of(&mut hide.zones) {
                *field(grain) = value;
            }
        });
    }

    /// The color of the skin in hand and that of its spots.
    pub fn hide_colors(&self) -> Option<[Vec3; 2]> {
        let grain = self.dressing.zone.shown(self.hide_in_hand()?);
        Some([grain.color, grain.mark])
    }

    /// Changes both, as part of what [`hide_release`](Self::hide_release) ends.
    pub fn set_hide_colors(&mut self, [color, mark]: [Vec3; 2]) {
        let zone = self.dressing.zone;
        self.tailor(|hide| {
            for grain in zone.of(&mut hide.zones) {
                (grain.color, grain.mark) = (color, mark);
            }
        });
    }

    /// Takes off what the limb in hand wears, or what all of the creature does. Returns
    /// false if the creature's file inherits it.
    pub fn undress(&mut self) -> bool {
        self.hide_release();
        let limb = self.dressing.limb.clone();
        let mask = self.hide_mask().and(self.dressing.mask.clone());
        let is_own = |hide: &&Hide| {
            let is_there = match &limb {
                Some(limb) => hide.on.contains(limb),
                None => hide.on.is_empty(),
            };
            is_there && hide.mask == mask
        };
        let own = self.armature.hides().iter().find(is_own);
        let Some(name) = own.map(|hide| hide.name.clone()) else {
            return true;
        };
        let before = self.body();
        if let Some(document) = &mut self.document {
            if !document.delete_hide(&name) {
                document.cancel();
                return false;
            }
            document.release();
        }
        self.armature.remove_hide(&name);
        self.keep(before);
        self.repose();
        true
    }

    fn keep(&mut self, before: Body) {
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
    }

    /// Ends a change of the hide in hand, as one step to undo.
    pub fn hide_release(&mut self) {
        let Some((before, ..)) = self.dressing.grab.take() else {
            return;
        };
        if before.armature.hides() == self.armature.hides() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return;
        }
        if let Some(document) = &mut self.document {
            document.release();
        }
        self.keep(before);
    }

    /// Changes the hide in hand. A limb that wears what all do gets one of its own.
    fn tailor(&mut self, change: impl FnOnce(&mut Hide)) {
        if self.dressing.grab.is_none() {
            let mut hide = self.hide_in_hand().cloned();
            let mut name = hide.as_ref().map(|hide| hide.name.clone());
            if let Some(limb) = &self.dressing.limb
                && hide.as_ref().is_none_or(|hide| hide.on.is_empty())
            {
                let twin = self.twin_limb(limb);
                let on = std::iter::once(limb.clone()).chain(twin).collect();
                hide = Some(Hide {
                    on,
                    ..hide.unwrap_or_default()
                });
                name = None;
            }
            let mut hide = hide.unwrap_or_default();
            if name.is_none() {
                hide.mask = self.hide_mask().and(self.dressing.mask.clone());
            }
            self.dressing.grab = Some((self.body(), name, hide));
        }
        let Some((before, name, mut hide)) = self.dressing.grab.take() else {
            return;
        };
        change(&mut hide);
        let shown = self.show_hide(&before, name.as_ref(), &hide);
        self.dressing.grab = Some((before, name, hide));
        if shown.is_some() {
            self.repose();
        }
    }

    /// The limb on the other side, if the mirror is on.
    fn twin_limb(&self, limb: &Arc<str>) -> Option<Arc<str>> {
        let parts = self.flesh.parts().iter();
        let mut bones = parts.filter(|part| !part.is_muscle && limb_of(&part.name) == &**limb);
        let twin = self.other(&bones.next()?.name)?;
        Some(limb_of(&twin).into()).filter(|twin| twin != limb)
    }

    fn show_hide(&mut self, before: &Body, name: Option<&Arc<str>>, hide: &Hide) -> Option<()> {
        if let Some(document) = &mut self.document {
            document.cancel();
            match name {
                Some(_) => document.set_hide(hide).then_some(())?,
                None => document.add_hide(hide).map(|_| ())?,
            }
            self.armature = document.build().armature?;
            return Some(());
        }
        self.armature = before.armature.clone();
        match name.and_then(|name| self.armature.hide_mut(name)) {
            Some(old) => *old = hide.clone(),
            None => {
                let count = self.armature.hides().len();
                self.armature.add_hide(Hide {
                    name: format!("hide{count}").into(),
                    ..hide.clone()
                });
            }
        }
        Some(())
    }
}

/// The limb that a part belongs to: `leg` for `leg.2`.
fn limb_of(part: &str) -> &str {
    part.split_once(['.', '/']).map_or(part, |(limb, _)| limb)
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;
    use crate::OrbitCamera;

    #[test]
    fn limbs_wear_what_the_creature_does_until_they_are_dressed_alone() {
        let folder = std::env::temp_dir().join(format!("flesh-hides-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let text = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let naked = text(&studio);

        studio.set_hide_zone(HideZone::All);
        studio.wear_look(HideLook::Shingles);
        for size in [0.06, 0.05] {
            studio.set_hide_dial(0, size);
        }
        studio.hide_release();
        studio.finish_hide();
        assert!(!studio.is_laying());
        let worn = studio.flesh().hide().unwrap().tiles().len();
        assert!(worn > 50, "{worn} pieces");
        assert!(studio.hide_in_hand().unwrap().on.is_empty());

        // The limb that is clicked, and only there on top.
        let (middle, radius) = studio.flesh().bounding_sphere();
        let mut camera = OrbitCamera::framing((middle, radius));
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let at = camera.locate(middle);
        studio.dress_press(camera.eye(), camera.ray(at[0], at[1]));
        let limb = studio.dressed_limb().unwrap().to_owned();
        studio.set_hide_zone(HideZone::Top);
        studio.wear_look(HideLook::Studs);
        assert_eq!(studio.armature.hides().len(), 2);
        let own = studio.hide_in_hand().unwrap().clone();
        assert!(own.on.iter().any(|name| **name == *limb));
        assert_eq!(own.zones[1], studio.armature.hides()[0].zones[1]);
        assert_ne!(own.zones[0], own.zones[1]);
        studio.set_hide_colors([Vec3::X * 0.5, Vec3::ZERO]);
        studio.hide_release();

        // It is all in the file.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.hides().len(), 2);
        let color = again.armature.hides()[1].zones[0].color;
        assert!((color - Vec3::X * 0.5).length() < 0.01, "{color}");

        // Clicked again, it is about all of the creature once more.
        studio.dress_press(camera.eye(), camera.ray(at[0], at[1]));
        assert!(studio.dressed_limb().is_none());
        assert!(studio.undress());
        assert_eq!(studio.armature.hides().len(), 1);
        for _ in 0..5 {
            studio.undo();
        }
        assert_eq!(text(&studio), naked);
        assert!(studio.flesh().hide().is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_patch_grows_where_its_mask_is_painted() {
        let folder = std::env::temp_dir().join(format!("flesh-patches-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        let (middle, radius) = studio.flesh().bounding_sphere();
        let mut camera = OrbitCamera::framing((middle, radius));
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let at = camera.locate(middle);
        let ray = camera.ray(at[0], at[1]);
        let paint = |studio: &mut Studio| {
            assert!(studio.mask_press(&camera, ray, false));
            studio.sculpt_release();
        };
        paint(&mut studio);
        studio.set_hide_mask(Some(0));
        assert!(studio.hide_in_hand().is_none());
        studio.wear_look(HideLook::Pebbles);
        studio.set_hide_dial(0, 0.004);
        studio.hide_release();
        studio.finish_hide();
        let hit = studio.flesh().raycast(camera.eye(), ray).unwrap();
        let count = |studio: &Studio| studio.flesh().hide().map_or(0, |hide| hide.tiles().len());
        let first = count(&studio);
        assert!(first > 5, "{first} pieces");
        let reach = 2.0 * studio.mask_width();
        let tiles = studio.flesh().hide().unwrap().tiles();
        assert!(tiles.iter().all(|tile| tile.at.distance(hit) < reach));

        // More paint, more pieces.
        let mut brush = studio.mask_brush();
        brush.width *= 1.6;
        studio.set_mask_brush(brush);
        paint(&mut studio);
        studio.finish_hide();
        assert!(count(&studio) > first, "{} pieces", count(&studio));

        // The patch goes along with the name of its mask, also in the file.
        assert!(studio.rename_mask(0, "old scales-2"));
        studio.finish_hide();
        let second = count(&studio);
        assert!(second > first && studio.hide_mask() == Some(0));
        studio.save().unwrap();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        again.finish_clay();
        again.finish_hide();
        let hides = again.armature.hides();
        assert_eq!(hides[0].mask.as_deref(), Some("old_scales-2"));
        assert_eq!(count(&again), second);
        assert!(studio.undress());
        assert!(studio.armature.hides().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
