//! Dressing the creature in scales, bark and the like.

use std::{
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use flesh_creature::MaskLabel;
use flesh_kernel::{Field, Grain, Hide, Mask, Pelt, Scar, Tip, Vec3};

use super::{Body, Change, Studio};
use crate::{Anatomy, Dial, MaskBrush, OrbitCamera};

/// The pelt that the creature wears, and the next one. Laying one can take seconds, so
/// that goes on beside everything else, and until it is done the old one stays on.
#[derive(Default)]
pub(crate) struct Wardrobe {
    worn: Option<Worn>,
    next: Option<Receiver<Worn>>,
    /// When the clay last became another one, if the pelt has to follow that yet.
    clay_changed: Option<Instant>,
}

/// How long the clay has to stay the same before a pelt is laid in it. Putting one on takes too
/// long to do it while someone drags a color.
const SETTLED: Duration = Duration::from_millis(300);

/// A pelt, and what it was made for.
struct Worn {
    pelt: Option<Arc<Pelt>>,
    hides: Vec<Hide>,
    rest: Field,
    /// The masks that parts of it are only worn under.
    masks: Vec<Mask>,
    /// What these leave of it.
    painted: Option<Arc<Pelt>>,
}

impl Worn {
    fn new(rest: Field, hides: Vec<Hide>) -> Self {
        let pelt = Pelt::lay(&rest, &hides).map(Arc::new);
        let names = pelt.iter().flat_map(|pelt| pelt.masks());
        let mut masks: Vec<Mask> = Vec::new();
        for name in names {
            if masks.iter().all(|mask| mask.name() != name) {
                masks.push(Mask::new(name.clone(), &rest));
            }
        }
        let mut worn = Self {
            painted: pelt.clone(),
            pelt,
            hides,
            rest,
            masks,
        };
        worn.paint();
        worn
    }

    /// Goes by the paint in these strokes from now on.
    fn follow(&mut self, strokes: &[Vec<Scar>]) {
        let holds = |mask: &Mask| mask.clay(None).is_some_and(|clay| clay.holds(strokes));
        if self.masks.iter().all(holds) {
            return;
        }
        for mask in &mut self.masks {
            mask.follow(&self.rest, strokes);
        }
        self.paint();
    }

    fn paint(&mut self) {
        if let Some(pelt) = self.pelt.as_ref().filter(|_| !self.masks.is_empty()) {
            self.painted = Some(Arc::new(pelt.painted(&self.masks)));
        }
    }

    fn is_for(&self, rest: &Field, hides: &[Hide]) -> bool {
        self.hides == hides && rest.is_still(&self.rest)
    }
}

impl Studio {
    /// Puts the pelt on flesh that has just been made, and starts on another if it is out
    /// of date.
    pub(super) fn wear_hide(&mut self) {
        self.seen.take();
        self.wardrobe.clay_changed = None;
        self.flesh.set_shades(self.shades);
        if self.depth < Anatomy::Skin {
            self.flesh.set_hide(None);
            return;
        }
        let hides = self.armature.hides();
        if hides.is_empty() {
            self.wardrobe = Wardrobe::default();
            return;
        }
        if let Some(worn) = &mut self.wardrobe.worn
            && self.sculpting.is_none()
        {
            worn.follow(&self.strokes);
        }
        let worn = self.wardrobe.worn.as_ref();
        let painted = worn.and_then(|worn| worn.painted.clone());
        self.put_on_pelt(painted.as_deref());
        let worn = self.wardrobe.worn.as_ref();
        if self.wardrobe.next.is_some() {
            return;
        }
        let rest = self.armature.compile().expect("the armature is valid");
        let hides = self.hides_in_clay();
        if worn.is_some_and(|worn| worn.is_for(&rest, &hides)) {
            return;
        }
        let (done, next) = channel();
        let strokes = self.strokes.clone();
        thread::spawn(move || {
            let mut worn = Worn::new(rest, hides);
            worn.follow(&strokes);
            // Nobody listens anymore if the creature was put away.
            let _ = done.send(worn);
        });
        self.wardrobe.next = Some(next);
    }

    /// Whether another pelt is being laid.
    pub fn is_laying(&self) -> bool {
        self.wardrobe.next.is_some() || self.wardrobe.clay_changed.is_some()
    }

    /// Puts on the pelt that was being laid if it is done. Returns whether it was.
    pub fn change_hide(&mut self) -> bool {
        let changed = self.wardrobe.clay_changed;
        if changed.is_some_and(|at| at.elapsed() > SETTLED) {
            self.wear_hide();
        }
        let next = self.wardrobe.next.as_ref();
        let Some(worn) = next.and_then(|next| next.try_recv().ok()) else {
            return false;
        };
        self.dress(worn);
        true
    }

    /// Waits until the creature wears what it should.
    pub fn finish_hide(&mut self) {
        if self.wardrobe.clay_changed.is_some() {
            self.wear_hide();
        }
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

    /// Shows the creature in the clay that it is of now. A pelt that nobody has painted follows
    /// a little later.
    pub(super) fn wear_shades(&mut self) {
        let shades = self.shades;
        self.put_on_both(|flesh| flesh.set_shades(shades));
        let hides = self.hides_in_clay();
        let worn = self.wardrobe.worn.as_ref();
        let is_right = self.wardrobe.next.is_none()
            && worn.map_or(hides.is_empty(), |worn| worn.hides == hides);
        self.wardrobe.clay_changed = (!is_right).then(Instant::now);
    }

    fn hides_in_clay(&self) -> Vec<Hide> {
        let hides = self.armature.hides().iter();
        hides.map(|hide| hide.in_clay(&self.shades)).collect()
    }

    /// The pelt for the creature as it is now.
    pub(super) fn right_pelt(&self, rest: &Field) -> Option<Arc<Pelt>> {
        let hides = self.hides_in_clay();
        let worn = self.wardrobe.worn.as_ref();
        if let Some(worn) = worn.filter(|worn| worn.is_for(rest, &hides)) {
            return worn.painted.clone();
        }
        let mut worn = Worn::new(rest.clone(), hides);
        worn.follow(&self.strokes);
        worn.painted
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
    zone: HideZone,
    /// The body before the change in hand, the name of the hide if it is not new, and the
    /// hide.
    grab: Option<(Body, Option<Arc<str>>, Hide)>,
}

/// What can be dialed, how far, and where it is.
type GrainDial = (&'static str, [f32; 2], fn(&mut Grain) -> &mut f32);
const DIALS: [GrainDial; 16] = [
    ("Size", [0.004, 0.15], |grain| &mut grain.size),
    ("Long", [0.4, 4.0], |grain| &mut grain.long),
    ("Height", [0.0, 0.4], |grain| &mut grain.relief),
    ("Gaps", [0.0, 1.0], |grain| &mut grain.gap),
    ("Round", [0.0, 1.0], |grain| &mut grain.dome),
    ("Corners", [0.0, 1.0], |grain| &mut grain.square),
    ("Ridge", [0.0, 8.0], |grain| &mut grain.ridge),
    ("Thin ridge", [0.0, 1.0], |grain| &mut grain.keel),
    ("Overlap", [0.0, 1.0], |grain| &mut grain.lean),
    ("Uneven", [0.0, 1.0], |grain| &mut grain.uneven),
    ("Line up", [0.0, 1.0], |grain| &mut grain.rails),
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
            let weights = self.flesh().weights(hit, 0.0);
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

    pub fn hide_zone(&self) -> HideZone {
        self.dressing.zone
    }

    pub fn set_hide_zone(&mut self, zone: HideZone) {
        self.dressing.zone = zone;
    }

    /// What the limb in hand wears, or all of the creature.
    pub fn hide_in_hand(&self) -> Option<&Hide> {
        let hides = || self.armature.hides().iter();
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

    /// Whether what is in hand is only worn where it is painted.
    pub fn is_hide_painted(&self) -> bool {
        self.hide_in_hand()
            .is_some_and(|hide| !hide.painted.is_empty())
    }

    /// Wears what is in hand everywhere or only where it is painted, as one step to undo.
    pub fn paint_hide(&mut self, is_painted: bool) {
        self.hide_release();
        if is_painted == self.is_hide_painted() {
            return;
        }
        let name = is_painted.then(|| self.free_name("scales", None));
        self.tailor(|hide| hide.painted = name.into_iter().collect());
        self.hide_release();
    }

    /// Starts to paint what is in hand on the skin, or to wipe it off. Go on as with
    /// [sculpting](Self::sculpt_drag). Returns false if there is nothing to paint on.
    pub fn hide_press(&mut self, camera: &OrbitCamera, ray: Vec3, wipes: bool) -> bool {
        let painted = self.hide_in_hand().and_then(|hide| hide.painted.first());
        let Some(name) = painted.cloned() else {
            return false;
        };
        // Pieces lie on skin only.
        let hit = self.seen().raycast(camera.eye(), ray);
        if hit.is_none_or(|hit| self.flesh().is_hard_at(hit)) {
            return false;
        }
        let known = self.masks().iter().position(|label| label.name == name);
        match known {
            Some(mask) => self.pick_mask(mask),
            None => self.add_label(MaskLabel {
                exports: false,
                ..MaskLabel::new(name)
            }),
        }
        // Scales go by how much paint there is, and a stamp would tear them up.
        let brush = self.mask_brush();
        self.set_mask_brush(MaskBrush {
            tip: Tip::default(),
            ..brush
        });
        let hits = self.mask_press(camera, ray, wipes);
        self.set_mask_brush(brush);
        hits
    }

    /// Whether a mask says where scales or the like are.
    pub fn is_hide_mask(&self, mask: usize) -> bool {
        let label = self.masks().get(mask);
        let mut hides = self.armature.hides().iter();
        label.is_some_and(|label| hides.any(|hide| hide.painted.contains(&label.name)))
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
        let is_own = |hide: &&Hide| match &limb {
            Some(limb) => hide.on.contains(limb),
            None => hide.on.is_empty(),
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
        self.did(Change::Shape(before));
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
            self.dressing.grab = Some((self.body(), name, hide.unwrap_or_default()));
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
        let parts = self.flesh().parts().iter();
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
pub(super) fn limb_of(part: &str) -> &str {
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

        // Nobody has painted it, so it is of whatever clay the creature is of.
        let color = |studio: &Studio| studio.flesh().hide().unwrap().tiles()[0].look.color;
        let red = color(&studio);
        assert!(studio.set_clay(Vec3::new(0.02, 0.06, 0.02)));
        assert!(!studio.set_clay(Vec3::new(0.02, 0.06, 0.02)));
        assert!(studio.is_laying() && color(&studio) == red);
        studio.finish_hide();
        assert!(!studio.is_laying());
        let green = color(&studio);
        assert!(green.y > green.x && red.x > red.y, "{red} {green}");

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
    fn scales_are_only_where_they_are_painted() {
        let folder = std::env::temp_dir().join(format!("flesh-patches-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let naked = studio.document.as_ref().unwrap().text();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);

        studio.wear_look(HideLook::Shingles);
        studio.set_hide_dial(0, 0.01);
        studio.hide_release();
        studio.finish_hide();
        let count = |studio: &Studio| studio.flesh().hide().map_or(0, |hide| hide.tiles().len());
        let all = count(&studio);
        studio.paint_hide(true);
        studio.finish_hide();
        assert!(studio.is_hide_painted());
        assert_eq!(count(&studio), 0);

        let brush = studio.mask_brush();
        studio.set_mask_brush(crate::MaskBrush {
            width: 0.15,
            ..brush
        });
        let at = |x: f32| camera.locate(Vec3::X * x);
        let ray = |x: f32| camera.ray(at(x)[0], at(x)[1]);
        let stroke = |studio: &mut Studio, wipes: bool| {
            assert!(studio.hide_press(&camera, ray(0.04), wipes));
            for i in 1..=10 {
                studio.sculpt_drag(camera.eye(), ray(0.04 + 0.002 * i as f32));
            }
            studio.sculpt_release();
            studio.show_masks(false);
        };
        stroke(&mut studio, false);
        let patch = count(&studio);
        assert!(patch > 5 && 2 * patch < all, "{patch} of {all}");
        let tiles = studio.flesh().hide().unwrap().tiles();
        let left = tiles.iter().filter(|tile| tile.at.x < 0.0).count();
        assert!(3 * left > patch, "{left} of {patch} are in the mirror");
        let label = studio.masks()[0].clone();
        assert_eq!((&*label.name, label.exports), ("scales", false));
        assert!(!studio.rename_mask(0, "mist"));

        // The file and what gets exported say the same.
        studio.save().unwrap();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        again.finish_hide();
        assert_eq!(count(&again), patch);
        let rest = again.resting_flesh();
        assert_eq!(rest.hide().unwrap().tiles().len(), patch);

        stroke(&mut studio, true);
        assert!(count(&studio) < patch);
        studio.undo();
        assert_eq!(count(&studio), patch);
        studio.undo();
        assert_eq!(count(&studio), 0);
        studio.redo();
        assert_eq!(count(&studio), patch);

        // Everywhere again, and then all the way back.
        studio.paint_hide(false);
        studio.finish_hide();
        assert_eq!(count(&studio), all);
        for _ in 0..8 {
            studio.undo();
        }
        studio.finish_hide();
        assert_eq!(studio.document.as_ref().unwrap().text(), naked);
        assert!(studio.flesh().hide().is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
