//! What a brush does to the clay under it, written down as formulas.
//!
//! A brush that comes from a plugin says with a recipe what each of its dabs does. The recipe
//! goes into the creature's file with the stroke, so that the creature stays the same without
//! the plugin. It has no loops and a limited length, so a stranger's file cannot hang anything.
//!
//! Each line gives a name to a formula. The last value of `rise` is how far the skin moves out,
//! and `side`, `ahead` and `up` of `from` say where the clay is brought from:
//!
//! ```text
//! near = fade(away)
//! rise = press * 0.3 * near * (0.5 + 0.5 * cos(side * 30))
//! ```
//!
//! All lengths are in widths of the brush.

use std::{collections::HashMap, fmt, sync::Arc};

use crate::{PAGE, clay::fade, noise};

/// The most steps that a recipe can have.
const MOST_STEPS: usize = 400;
/// The most characters of its text.
const MOST_TEXT: usize = 8000;
/// How deep brackets can go.
const DEEPEST: usize = 40;

/// Something that is different at each place in the clay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Here {
    /// Where the place is from the middle of the dab: across the stroke, along it and out of
    /// the skin.
    Side,
    Ahead,
    Up,
    /// How far it is from there in all.
    Away,
    /// How far it is above the skin with all its clay. Below zero it is inside.
    Depth,
    /// The same for the body without clay.
    Body,
    /// How high the clay is.
    Clay,
    /// How high it was before the stroke.
    Before,
    /// How much deeper the skin lies there than around it. Below zero it stands out.
    Hollow,
    /// How far it is above the plane that the skin around the dab is nearest to.
    Level,
    /// How far it is above the nearest muscle.
    Muscle,
    /// How far the bones under the skin would push it out if they showed.
    Bony,
    /// How far the skin would fold there when the limb bends.
    Folds,
    /// Where it is on the creature, in its own lengths.
    X,
    Y,
    Z,
}

impl Here {
    pub const ALL: [(&'static str, Self); 16] = [
        ("side", Self::Side),
        ("ahead", Self::Ahead),
        ("up", Self::Up),
        ("away", Self::Away),
        ("depth", Self::Depth),
        ("body", Self::Body),
        ("clay", Self::Clay),
        ("before", Self::Before),
        ("hollow", Self::Hollow),
        ("level", Self::Level),
        ("muscle", Self::Muscle),
        ("bony", Self::Bony),
        ("folds", Self::Folds),
        ("x", Self::X),
        ("y", Self::Y),
        ("z", Self::Z),
    ];
}

/// What a recipe knows about the whole dab, before the numbers that the brush adds: how hard the
/// pen presses, how strong the brush is, which dab of the stroke it is, how fine the clay is, how
/// steep it is piled up and how far a wound across the limb gapes.
pub const GIVEN: [&str; 6] = ["press", "strength", "count", "grain", "steep", "gape"];

/// Numbers of a dab that the clay goes by too: how wide it is, as a part of the brush, and how far
/// it is turned to the left of the way that the stroke goes, in degrees.
pub const SIZE: &str = "size";
pub const TURN: &str = "turn";

/// What comes out of a recipe: how far the skin moves out, how much of the way it goes to being
/// as even as what is around it, where the clay is brought from, and how much of a mask is painted.
pub const OUT: [&str; 6] = [
    "rise",
    "evens",
    "from_side",
    "from_ahead",
    "from_up",
    "cover",
];
pub(crate) const COVER: usize = 5;

/// What a recipe can say about the whole brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manner {
    /// How narrow the narrowest thing is that it makes. The clay is made as fine as that needs.
    pub detail: f32,
    /// How far from the middle it still does something, up and down.
    pub thick: f32,
    /// How far off it looks for what to be as even as.
    pub blur: f32,
    /// How far apart its dabs are.
    pub spacing: f32,
    /// Whether it leaves thin limbs alone that it only crosses.
    pub spares: bool,
}

impl Default for Manner {
    fn default() -> Self {
        Self {
            detail: 1.0,
            thick: 1.0,
            blur: 0.3,
            spacing: 0.15,
            spares: true,
        }
    }
}

const MANNERS: [&str; 5] = ["detail", "thick", "blur", "spacing", "spares"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Number(f32),
    Given(u16),
    Here(Here),
    One(One, u16),
    Two(Two, u16, u16),
    /// `a` where `c` is above zero, and `b` elsewhere.
    Pick(u16, u16, u16),
    Noise([u16; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum One {
    Minus,
    Abs,
    Sqrt,
    Exp,
    Log,
    Sin,
    Cos,
    Tanh,
    Floor,
    Sign,
    Fade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Two {
    Add,
    Take,
    Times,
    Over,
    Pow,
    Min,
    Max,
    Less,
}

const ONES: [(&str, One); 10] = [
    ("abs", One::Abs),
    ("sqrt", One::Sqrt),
    ("exp", One::Exp),
    ("log", One::Log),
    ("sin", One::Sin),
    ("cos", One::Cos),
    ("tanh", One::Tanh),
    ("floor", One::Floor),
    ("sign", One::Sign),
    ("fade", One::Fade),
];
const TWOS: [(&str, Two); 3] = [("min", Two::Min), ("max", Two::Max), ("pow", Two::Pow)];

impl One {
    #[inline(always)]
    fn of(self, a: f32) -> f32 {
        match self {
            Self::Minus => -a,
            Self::Abs => a.abs(),
            Self::Sqrt => a.max(0.0).sqrt(),
            Self::Exp => a.min(60.0).exp(),
            Self::Log => a.max(1e-20).ln(),
            Self::Sin => a.sin(),
            Self::Cos => a.cos(),
            Self::Tanh => a.tanh(),
            Self::Floor => a.floor(),
            Self::Sign => {
                if a == 0.0 {
                    0.0
                } else {
                    a.signum()
                }
            }
            Self::Fade => fade(a.max(0.0)),
        }
    }
}

impl Two {
    #[inline(always)]
    fn of(self, a: f32, b: f32) -> f32 {
        match self {
            Self::Add => a + b,
            Self::Take => a - b,
            Self::Times => a * b,
            Self::Over => {
                if b == 0.0 {
                    0.0
                } else {
                    a / b
                }
            }
            Self::Pow => a.max(0.0).powf(b),
            Self::Min => a.min(b),
            Self::Max => a.max(b),
            Self::Less => f32::from(a < b),
        }
    }
}

/// What is wrong with a recipe, and in which line, counted from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeError {
    pub line: usize,
    pub why: String,
}

impl fmt::Display for RecipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {} of the brush's formula: {}", self.line, self.why)
    }
}

impl std::error::Error for RecipeError {}

/// The formulas of a brush, ready to be used on clay.
#[derive(Clone, Debug)]
pub struct Recipe {
    name: Arc<str>,
    manner: Manner,
    text: Arc<str>,
    /// The names of the numbers that each dab brings, after [`GIVEN`].
    names: Vec<Arc<str>>,
    steps: Vec<Step>,
    /// Whether a step is the same for the whole dab.
    is_even: Vec<bool>,
    out: [Option<u16>; OUT.len()],
}

impl PartialEq for Recipe {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.names == other.names && self.name == other.name
    }
}

impl Recipe {
    /// `name` is that of the brush, and `names` are those of the numbers that each dab brings.
    pub fn new(name: &str, text: &str, names: &[&str]) -> Result<Self, RecipeError> {
        let wrong = |line, why: String| RecipeError { line, why };
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
            || name.is_empty()
        {
            return Err(wrong(1, format!("`{name}` cannot be the name of a brush")));
        }
        if text.len() > MOST_TEXT {
            return Err(wrong(
                1,
                format!("it is longer than {MOST_TEXT} characters"),
            ));
        }
        let mut maker = Maker::default();
        for (i, name) in GIVEN.iter().chain(names).enumerate() {
            if !is_name(name) || maker.is_taken(name) {
                return Err(wrong(
                    1,
                    format!("`{name}` means something already, so a number cannot be called that"),
                ));
            }
            let step = maker
                .put(Step::Given(i as u16))
                .map_err(|why| wrong(1, why))?;
            maker.named.insert((*name).to_owned(), step);
        }
        let mut lines = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let line = line.split("//").next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            maker.line(line).map_err(|why| wrong(i + 1, why))?;
            lines.push(line.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        let out = OUT.map(|name| maker.named.get(name).copied());
        if out.iter().all(Option::is_none) {
            let why = "nothing says what happens to the skin, such as `rise = 0.1 * fade(away)`";
            return Err(wrong(lines.len().max(1), why.to_owned()));
        }
        let manner = maker.manner().map_err(|why| wrong(1, why))?;
        let mut recipe = Self {
            name: name.into(),
            manner,
            text: lines.join("\n").into(),
            names: names.iter().map(|name| (*name).into()).collect(),
            steps: maker.steps,
            is_even: maker.is_even,
            out,
        };
        recipe.drop_unused();
        Ok(recipe)
    }

    /// Whether the body has to be known more precisely for it, like for
    /// [our own that even out](crate::Brush::evens).
    pub fn is_exact(&self) -> bool {
        self.evens() || self.looks_at(Here::Level)
    }

    /// The name of the brush.
    pub fn name(&self) -> &Arc<str> {
        &self.name
    }

    pub fn manner(&self) -> Manner {
        self.manner
    }

    /// The formulas without comments, one in each line.
    pub fn text(&self) -> &Arc<str> {
        &self.text
    }

    pub fn names(&self) -> &[Arc<str>] {
        &self.names
    }

    /// Whether it looks at this at all. Some of it takes a while to find out.
    pub fn looks_at(&self, here: Here) -> bool {
        self.steps.contains(&Step::Here(here))
    }

    /// The same for one of [`GIVEN`].
    pub fn asks_for(&self, given: &str) -> bool {
        let place = GIVEN.iter().position(|own| *own == given);
        place.is_some_and(|i| self.steps.contains(&Step::Given(i as u16)))
    }

    /// Whether it moves the skin out or in, or brings clay from somewhere else.
    pub fn shapes(&self) -> bool {
        self.out[0].is_some() || self.drags()
    }

    /// Whether it makes the skin more even.
    pub fn evens(&self) -> bool {
        self.out[1].is_some()
    }

    /// Whether it brings clay from somewhere else.
    pub fn drags(&self) -> bool {
        self.out[2..COVER].iter().any(Option::is_some)
    }

    /// Whether it paints a mask, where the dab that covers the most at a place counts.
    pub fn paints(&self) -> bool {
        self.out[COVER].is_some()
    }

    /// Whether that is all it does. Then clay of each fineness gets carried by itself, and
    /// nothing fine is lost on the way.
    pub fn only_drags(&self) -> bool {
        self.drags() && !self.paints() && self.out[..2].iter().all(Option::is_none)
    }

    /// How far it brings clay from at most, in widths.
    pub fn furthest(&self, mixed: &Mixed) -> f32 {
        let within = [-1.0, 1.0];
        let bounds = self.bounds(mixed, |here| match here {
            Here::Side | Here::Ahead | Here::Up => Some(within),
            Here::Away => Some([0.0, 1.0]),
            _ => None,
        });
        let ways = self.out[2..COVER].iter().flatten().map(|i| {
            let [low, high] = bounds[*i as usize];
            low.abs().max(high.abs()).min(1.0)
        });
        ways.map(|way| way * way).sum::<f32>().sqrt()
    }

    /// Leaves out the steps that nothing goes on from.
    fn drop_unused(&mut self) {
        let mut is_used = vec![false; self.steps.len()];
        for out in self.out.iter().flatten() {
            is_used[*out as usize] = true;
        }
        for i in (0..self.steps.len()).rev() {
            if is_used[i] {
                self.steps[i].each(|from| is_used[*from as usize] = true);
            }
        }
        let mut places = vec![0u16; self.steps.len()];
        let mut count = 0;
        for (place, is_used) in places.iter_mut().zip(&is_used) {
            *place = count;
            count += u16::from(*is_used);
        }
        let mut kept = is_used.iter();
        self.steps.retain(|_| *kept.next().expect("one for each"));
        let mut kept = is_used.iter();
        self.is_even.retain(|_| *kept.next().expect("one for each"));
        for step in &mut self.steps {
            step.each(|from| *from = places[*from as usize]);
        }
        for out in self.out.iter_mut().flatten() {
            *out = places[*out as usize];
        }
    }

    /// Works out what is the same for the whole dab. `given` has a number for each of [`GIVEN`]
    /// and then for each of the [`names`](Self::names).
    pub fn mix(&self, given: &[f32]) -> Mixed {
        let mut even = vec![0.0f32; self.steps.len()];
        for (i, step) in self.steps.iter().enumerate() {
            if !self.is_even[i] {
                continue;
            }
            let at = |i: u16| even[i as usize];
            let value = match *step {
                Step::Number(number) => number,
                Step::Given(i) => given.get(i as usize).copied().unwrap_or(0.0),
                Step::Here(_) => 0.0,
                Step::One(one, a) => one.of(at(a)),
                Step::Two(two, a, b) => two.of(at(a), at(b)),
                Step::Pick(c, a, b) => at(if at(c) > 0.0 { a } else { b }),
                Step::Noise([x, y, z]) => rough(at(x), at(y), at(z)),
            };
            even[i] = if value.is_finite() { value } else { 0.0 };
        }
        let is_used = self.used_by(&self.out, &even);
        let used = self
            .steps
            .iter()
            .zip(is_used)
            .filter(|(_, is_used)| *is_used);
        let looks = used.filter_map(|(step, _)| match step {
            Step::Here(here) => Some(*here),
            _ => None,
        });
        Mixed {
            looks: looks.collect(),
            even,
        }
    }

    /// Follows the recipe at every place of a page at once. `here` fills in what it looks at.
    /// Gives what comes [out](OUT), as far as the recipe says so.
    pub fn run(
        &self,
        mixed: &Mixed,
        wants: [bool; OUT.len()],
        mut here: impl FnMut(Here, &mut [f32; PAGE]),
    ) -> [Option<Box<[f32; PAGE]>>; OUT.len()] {
        let out = std::array::from_fn::<_, { OUT.len() }, _>(|i| self.out[i].filter(|_| wants[i]));
        let is_used = self.used_by(&out, &mixed.even);
        SCRATCH.with_borrow_mut(|pages| {
            if pages.len() < self.steps.len() {
                pages.resize(self.steps.len(), [0.0; PAGE]);
            }
            for (i, step) in self.steps.iter().enumerate() {
                if self.is_even[i] || !is_used[i] {
                    continue;
                }
                let (done, rest) = pages.split_at_mut(i);
                let page = &mut rest[0];
                let at = |i: u16| match self.is_even[i as usize] {
                    true => Values::Even(mixed.even[i as usize]),
                    false => Values::Each(&done[i as usize]),
                };
                match *step {
                    Step::Number(_) | Step::Given(_) => {}
                    Step::Here(what) => here(what, page),
                    Step::One(one, a) => one.over(page, at(a)),
                    Step::Two(two, a, b) => two.over(page, at(a), at(b)),
                    Step::Pick(c, a, b) => {
                        let ways = [a, b].map(at);
                        if let Values::Even(c) = at(c) {
                            match if c > 0.0 { ways[0] } else { ways[1] } {
                                Values::Even(value) => page.fill(value),
                                Values::Each(values) => *page = *values,
                            }
                            continue;
                        }
                        let (c, [a, b]) = (at(c), ways);
                        for (i, value) in page.iter_mut().enumerate() {
                            *value = if c.at(i) > 0.0 { a.at(i) } else { b.at(i) };
                        }
                    }
                    Step::Noise(at_each) => {
                        let [x, y, z] = at_each.map(at);
                        for (i, value) in page.iter_mut().enumerate() {
                            *value = rough(x.at(i), y.at(i), z.at(i));
                        }
                    }
                }
            }
            out.map(|out| {
                let i = out? as usize;
                let mut page = match self.is_even[i] {
                    true => Box::new([mixed.even[i]; PAGE]),
                    false => Box::new(pages[i]),
                };
                for value in page.iter_mut() {
                    // Whatever went wrong, the clay stays sound.
                    *value = if value.is_finite() {
                        value.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                }
                Some(page)
            })
        })
    }

    /// The steps that what comes out goes back to in this dab.
    fn used_by(&self, out: &[Option<u16>], even: &[f32]) -> Vec<bool> {
        let mut is_used = vec![false; self.steps.len()];
        for i in out.iter().flatten() {
            is_used[*i as usize] = true;
        }
        for (i, step) in self.steps.iter().enumerate().rev() {
            if !is_used[i] {
                continue;
            }
            match *step {
                // Only one of the two is ever looked at.
                Step::Pick(c, a, b) if self.is_even[c as usize] => {
                    is_used[c as usize] = true;
                    is_used[if even[c as usize] > 0.0 { a } else { b } as usize] = true;
                }
                mut step => step.each(|from| is_used[*from as usize] = true),
            }
        }
        is_used
    }

    /// Whether all of this comes out as zero for sure where what it looks at is within some
    /// bounds. `None` stands for anything at all.
    pub fn is_nothing(
        &self,
        mixed: &Mixed,
        wants: [bool; OUT.len()],
        here: impl Fn(Here) -> Option<[f32; 2]>,
    ) -> bool {
        let bounds = self.bounds(mixed, here);
        let mut out = self
            .out
            .iter()
            .zip(wants)
            .filter_map(|(out, wants)| out.filter(|_| wants));
        out.all(|i| bounds[i as usize] == [0.0; 2])
    }

    /// The least and the most that each step can come to.
    fn bounds(&self, mixed: &Mixed, here: impl Fn(Here) -> Option<[f32; 2]>) -> Vec<[f32; 2]> {
        let mut bounds: Vec<[f32; 2]> = Vec::with_capacity(self.steps.len());
        for (i, step) in self.steps.iter().enumerate() {
            if self.is_even[i] {
                bounds.push([mixed.even[i]; 2]);
                continue;
            }
            let at = |i: u16| bounds[i as usize];
            let bound = match *step {
                Step::Number(_) | Step::Given(_) => ANY,
                Step::Here(what) => here(what).unwrap_or(ANY),
                Step::One(one, a) => one.within(at(a)),
                Step::Two(two, a, b) => two.within(at(a), at(b)),
                Step::Pick(c, a, b) => match at(c) {
                    [low, _] if low > 0.0 => at(a),
                    [_, high] if high <= 0.0 => at(b),
                    _ => [at(a)[0].min(at(b)[0]), at(a)[1].max(at(b)[1])],
                },
                Step::Noise(_) => [-1.1, 1.1],
            };
            let is_sound = !bound[0].is_nan() && !bound[1].is_nan();
            bounds.push(if is_sound { bound } else { ANY });
        }
        bounds
    }
}

const ANY: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];

thread_local! {
    /// Room for what the steps come to, which would take longer to get than to fill.
    static SCRATCH: std::cell::RefCell<Vec<[f32; PAGE]>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What a step came to: the same everywhere, or something else at each place.
#[derive(Clone, Copy)]
enum Values<'a> {
    Even(f32),
    Each(&'a [f32; PAGE]),
}

impl Values<'_> {
    #[inline(always)]
    fn at(self, i: usize) -> f32 {
        match self {
            Self::Even(value) => value,
            Self::Each(values) => values[i],
        }
    }
}

/// What a recipe is like for one dab.
#[derive(Clone, Debug)]
pub struct Mixed {
    even: Vec<f32>,
    looks: Vec<Here>,
}

impl Mixed {
    /// Whether this dab looks at it.
    pub fn looks_at(&self, here: Here) -> bool {
        self.looks.contains(&here)
    }
}

impl Step {
    fn each(&mut self, mut does: impl FnMut(&mut u16)) {
        match self {
            Self::Number(_) | Self::Given(_) | Self::Here(_) => {}
            Self::One(_, a) => does(a),
            Self::Two(_, a, b) => {
                does(a);
                does(b);
            }
            Self::Pick(a, b, c) => [a, b, c].into_iter().for_each(does),
            Self::Noise(all) => all.iter_mut().for_each(does),
        }
    }
}

/// One loop for each kind, so that the compiler can do many places at a time.
macro_rules! loops {
    ($what:expr, [$($kind:path),*], $with:tt) => {
        match $what { $($kind => each($kind, $with),)* }
    };
}

impl One {
    fn over(self, page: &mut [f32; PAGE], a: Values<'_>) {
        #[inline(always)]
        fn each(one: One, (page, a): (&mut [f32; PAGE], &[f32; PAGE])) {
            for (value, a) in page.iter_mut().zip(a) {
                *value = one.of(*a);
            }
        }
        let Values::Each(a) = a else {
            return;
        };
        loops!(
            self,
            [
                Self::Minus,
                Self::Abs,
                Self::Sqrt,
                Self::Exp,
                Self::Log,
                Self::Sin,
                Self::Cos,
                Self::Tanh,
                Self::Floor,
                Self::Sign,
                Self::Fade
            ],
            (page, a)
        );
    }

    /// All that can come out of what is within some bounds.
    fn within(self, [low, high]: [f32; 2]) -> [f32; 2] {
        let nearest = if low <= 0.0 && high >= 0.0 {
            0.0
        } else {
            low.abs().min(high.abs())
        };
        match self {
            Self::Minus => [-high, -low],
            Self::Abs => [nearest, low.abs().max(high.abs())],
            Self::Sin | Self::Cos => [-1.0, 1.0],
            Self::Fade => [self.of(high), self.of(low)],
            _ => [self.of(low), self.of(high)],
        }
    }
}

impl Two {
    fn over(self, page: &mut [f32; PAGE], a: Values<'_>, b: Values<'_>) {
        #[inline(always)]
        fn both(two: Two, page: &mut [f32; PAGE], a: Values<'_>, b: Values<'_>) {
            match (a, b) {
                (Values::Each(a), Values::Each(b)) => {
                    for ((value, a), b) in page.iter_mut().zip(a).zip(b) {
                        *value = two.of(*a, *b);
                    }
                }
                (Values::Each(a), Values::Even(b)) => {
                    for (value, a) in page.iter_mut().zip(a) {
                        *value = two.of(*a, b);
                    }
                }
                (Values::Even(a), Values::Each(b)) => {
                    for (value, b) in page.iter_mut().zip(b) {
                        *value = two.of(a, *b);
                    }
                }
                (Values::Even(_), Values::Even(_)) => {}
            }
        }
        #[inline(always)]
        fn each(two: Two, (page, a, b): (&mut [f32; PAGE], Values<'_>, Values<'_>)) {
            both(two, page, a, b);
        }
        loops!(
            self,
            [
                Self::Add,
                Self::Take,
                Self::Times,
                Self::Over,
                Self::Pow,
                Self::Min,
                Self::Max,
                Self::Less
            ],
            (page, a, b)
        );
    }

    /// The same for two.
    fn within(self, a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
        let of = |x: f32, y: f32| match self {
            // Nothing stays nothing, however much there is of it.
            Self::Times if x == 0.0 || y == 0.0 => 0.0,
            _ => self.of(x, y),
        };
        match self {
            Self::Add | Self::Min | Self::Max => [of(a[0], b[0]), of(a[1], b[1])],
            Self::Take => [a[0] - b[1], a[1] - b[0]],
            Self::Less => [0.0, 1.0],
            Self::Over if a == [0.0; 2] => a,
            Self::Over if b[0] <= 0.0 && b[1] >= 0.0 => ANY,
            Self::Pow => [
                if a[0] <= 0.0 { f32::NEG_INFINITY } else { 0.0 },
                f32::INFINITY,
            ],
            Self::Times | Self::Over => {
                let all = [
                    of(a[0], b[0]),
                    of(a[0], b[1]),
                    of(a[1], b[0]),
                    of(a[1], b[1]),
                ];
                if all.iter().any(|value| value.is_nan()) {
                    return ANY;
                }
                let least = all.iter().copied().fold(f32::INFINITY, f32::min);
                [least, all.iter().copied().fold(f32::NEG_INFINITY, f32::max)]
            }
        }
    }
}

/// Smooth noise from -1 to 1 that is the same on every computer.
fn rough(x: f32, y: f32, z: f32) -> f32 {
    noise::perlin([x, y, z], 0)
}

fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Turns the text into steps.
#[derive(Default)]
struct Maker {
    steps: Vec<Step>,
    is_even: Vec<bool>,
    named: HashMap<String, u16>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f32),
    Name(String),
    Sign(char),
}

type Read<T> = Result<T, String>;

impl Maker {
    /// Whether a name means something already that must stay as it is.
    fn is_taken(&self, name: &str) -> bool {
        const MORE: [&str; 5] = ["clamp", "mix", "smooth", "pick", "noise"];
        OUT.contains(&name)
            || MORE.contains(&name)
            || self.named.contains_key(name)
            || Here::ALL.iter().any(|(own, _)| *own == name)
            || ONES.iter().any(|(own, _)| *own == name)
            || TWOS.iter().any(|(own, _)| *own == name)
    }

    fn manner(&self) -> Read<Manner> {
        let number = |name: &str, usual: f32, [low, high]: [f32; 2]| match self.named.get(name) {
            None => Ok(usual),
            Some(step) => match self.steps[*step as usize] {
                Step::Number(number) if (low..=high).contains(&number) => Ok(number),
                _ => Err(format!("`{name}` has to be a number from {low} to {high}")),
            },
        };
        let usual = Manner::default();
        Ok(Manner {
            detail: number("detail", usual.detail, [0.02, 1.0])?,
            thick: number("thick", usual.thick, [0.05, 1.0])?,
            blur: number("blur", usual.blur, [0.05, 0.5])?,
            spacing: number("spacing", usual.spacing, [0.05, 4.0])?,
            spares: number("spares", 1.0, [0.0, 1.0])? > 0.0,
        })
    }

    fn put(&mut self, step: Step) -> Read<u16> {
        // The same thing twice is only worked out once.
        if let Some(i) = self.steps.iter().position(|other| *other == step) {
            return Ok(i as u16);
        }
        if self.steps.len() >= MOST_STEPS {
            return Err(format!("it takes more than {MOST_STEPS} steps"));
        }
        let mut is_even = !matches!(step, Step::Here(_));
        let mut from = step;
        from.each(|from| is_even &= self.is_even[*from as usize]);
        self.steps.push(step);
        self.is_even.push(is_even);
        Ok(self.steps.len() as u16 - 1)
    }

    fn line(&mut self, line: &str) -> Read<()> {
        let (name, formula) = line
            .split_once('=')
            .ok_or("a line looks like `name = formula`")?;
        let name = name.trim();
        if !is_name(name) {
            return Err(format!("`{name}` is not a name"));
        }
        if self.is_taken(name) && !OUT.contains(&name) && !MANNERS.contains(&name) {
            return Err(format!("`{name}` has a meaning already"));
        }
        let tokens = tokens(formula)?;
        let mut left = &tokens[..];
        let step = self.sum(&mut left, 0)?;
        if let Some(token) = left.first() {
            return Err(format!("{} does not belong there", token.shown()));
        }
        self.named.insert(name.to_owned(), step);
        Ok(())
    }

    fn sum(&mut self, left: &mut &[Token], deep: usize) -> Read<u16> {
        if deep > DEEPEST {
            return Err("there are too many brackets in each other".to_owned());
        }
        let mut a = self.product(left, deep)?;
        while let Some(sign) = take_sign(left, &['+', '-']) {
            let b = self.product(left, deep)?;
            let two = if sign == '+' { Two::Add } else { Two::Take };
            a = self.put(Step::Two(two, a, b))?;
        }
        Ok(a)
    }

    fn product(&mut self, left: &mut &[Token], deep: usize) -> Read<u16> {
        let mut a = self.single(left, deep)?;
        while let Some(sign) = take_sign(left, &['*', '/']) {
            let b = self.single(left, deep)?;
            let two = if sign == '*' { Two::Times } else { Two::Over };
            a = self.put(Step::Two(two, a, b))?;
        }
        Ok(a)
    }

    fn single(&mut self, left: &mut &[Token], deep: usize) -> Read<u16> {
        if deep > DEEPEST {
            return Err("there are too many brackets in each other".to_owned());
        }
        if take_sign(left, &['-']).is_some() {
            let a = self.single(left, deep + 1)?;
            return self.put(Step::One(One::Minus, a));
        }
        let (first, rest) = left
            .split_first()
            .ok_or("something is missing at the end")?;
        *left = rest;
        match first {
            Token::Number(number) => self.put(Step::Number(*number)),
            Token::Sign('(') => {
                let a = self.sum(left, deep + 1)?;
                take_sign(left, &[')']).ok_or("a `)` is missing")?;
                Ok(a)
            }
            Token::Name(name) if take_sign(left, &['(']).is_some() => {
                let mut with = Vec::new();
                loop {
                    with.push(self.sum(left, deep + 1)?);
                    match take_sign(left, &[',', ')']) {
                        Some(',') => {}
                        Some(_) => break,
                        None => return Err(format!("a `)` is missing after `{name}(`")),
                    }
                }
                self.call(name, &with)
            }
            Token::Name(name) => {
                if let Some(step) = self.named.get(name) {
                    return Ok(*step);
                }
                let here = Here::ALL.iter().find(|(own, _)| own == name);
                let (_, here) = here.ok_or_else(|| format!("there is no `{name}`"))?;
                self.put(Step::Here(*here))
            }
            token => Err(format!("{} does not belong there", token.shown())),
        }
    }

    fn call(&mut self, name: &str, with: &[u16]) -> Read<u16> {
        if let Some((_, one)) = ONES.iter().find(|(own, _)| *own == name) {
            let [a] = count(name, with)?;
            return self.put(Step::One(*one, a));
        }
        if let Some((_, two)) = TWOS.iter().find(|(own, _)| *own == name) {
            let [a, b] = count(name, with)?;
            return self.put(Step::Two(*two, a, b));
        }
        match name {
            "clamp" => {
                let [x, low, high] = count(name, with)?;
                let x = self.put(Step::Two(Two::Max, x, low))?;
                self.put(Step::Two(Two::Min, x, high))
            }
            // From `a` at 0 to `b` at 1.
            "mix" => {
                let [a, b, share] = count(name, with)?;
                let way = self.put(Step::Two(Two::Take, b, a))?;
                let way = self.put(Step::Two(Two::Times, way, share))?;
                self.put(Step::Two(Two::Add, a, way))
            }
            // From 0 where `x` is `low` to 1 where it is `high`, without a kink.
            "smooth" => {
                let [low, high, x] = count(name, with)?;
                let way = self.put(Step::Two(Two::Take, high, low))?;
                let off = self.put(Step::Two(Two::Take, high, x))?;
                let off = self.put(Step::Two(Two::Over, off, way))?;
                self.put(Step::One(One::Fade, off))
            }
            // `a` where `x` is above zero, and `b` elsewhere.
            "pick" => {
                let [x, a, b] = count(name, with)?;
                self.put(Step::Pick(x, a, b))
            }
            "noise" => Ok(self.put(Step::Noise(count(name, with)?))?),
            _ => Err(format!("there is no `{name}(...)`")),
        }
    }
}

fn count<const N: usize>(name: &str, with: &[u16]) -> Read<[u16; N]> {
    let given = with.len();
    with.try_into()
        .map_err(|_| format!("`{name}` takes {N} numbers and got {given}"))
}

fn take_sign(left: &mut &[Token], signs: &[char]) -> Option<char> {
    let Some((Token::Sign(sign), rest)) = left.split_first() else {
        return None;
    };
    signs.contains(sign).then(|| {
        *left = rest;
        *sign
    })
}

impl Token {
    fn shown(&self) -> String {
        match self {
            Self::Number(number) => format!("`{number}`"),
            Self::Name(name) => format!("`{name}`"),
            Self::Sign(sign) => format!("`{sign}`"),
        }
    }
}

fn tokens(text: &str) -> Read<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut left = text.trim_start();
    while let Some(first) = left.chars().next() {
        let is_number = |c: char| c.is_ascii_digit() || c == '.';
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let end = |is: fn(char) -> bool| left.find(|c| !is(c)).unwrap_or(left.len());
        let long = if is_number(first) {
            let mut long = end(|c| c.is_ascii_digit() || c == '.');
            // As TypeScript writes very small ones.
            if let Some(power) = left[long..].strip_prefix('e') {
                let digits = power.strip_prefix(['-', '+']).unwrap_or(power);
                let count = digits.chars().take_while(char::is_ascii_digit).count();
                if count > 0 {
                    long += 1 + (power.len() - digits.len()) + count;
                }
            }
            let number = left[..long].parse::<f32>().ok().filter(|x| x.is_finite());
            let number = number.ok_or_else(|| format!("`{}` is not a number", &left[..long]))?;
            tokens.push(Token::Number(number));
            long
        } else if is_word(first) {
            let long = end(|c| c.is_ascii_alphanumeric() || c == '_');
            tokens.push(Token::Name(left[..long].to_owned()));
            long
        } else if "+-*/(),".contains(first) {
            tokens.push(Token::Sign(first));
            1
        } else {
            return Err(format!("`{first}` means nothing here"));
        };
        left = left[long..].trim_start();
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str, here: impl Fn(Here) -> f32) -> f32 {
        let recipe = Recipe::new("test", text, &["size"]).unwrap();
        let mixed = recipe.mix(&[0.5, 1.0, 0.0, 0.1, 0.01, 7.0, 0.25]);
        let [rise, ..] = recipe.run(&mixed, [true; OUT.len()], |what, page| {
            page.fill(here(what))
        });
        rise.unwrap()[17]
    }

    #[test]
    fn formulas_mean_what_they_say() {
        let half = |_| 0.5;
        assert_eq!(value("rise = 0.1 + 0.2 * 2", half), 0.5);
        assert_eq!(value("rise = (0.1 + 0.2) * 2 - -0.1", half), 0.70000005);
        assert_eq!(value("rise = 1 - 0.5 - 0.25", half), 0.25);
        assert_eq!(
            value("a = side * press\n\n// a comment\nrise = a + size", half),
            0.5
        );
        assert_eq!(value("rise = fade(away)", half), 0.5625);
        assert_eq!(value("rise = pick(up - 0.6, 1, -0.5)", half), -0.5);
        assert_eq!(value("rise = clamp(side * 9, 0, 0.75)", half), 0.75);
        assert_eq!(value("rise = mix(0.2, 0.4, side)", half), 0.3);
        assert_eq!(value("rise = smooth(0, 0.5, side)", half), 1.0);
        assert_eq!(value("rise = 1e-1 * side", half), 0.05);
        assert_eq!(value("rise = 0.1\nrise = rise * 2", half), 0.2);
    }

    #[test]
    fn whatever_goes_wrong_the_clay_stays_sound() {
        let none = |_| 0.0;
        assert_eq!(value("rise = side / side", none), 0.0);
        assert_eq!(value("rise = exp(exp(up + 9)) * 1e30 - side", none), 0.0);
        assert_eq!(value("rise = 1000 + side", none), 1.0);
        assert_eq!(value("rise = sqrt(side - 1)", none), 0.0);
    }

    #[test]
    fn mistakes_are_named_with_their_line() {
        let why = |text: &str| Recipe::new("test", text, &[]).unwrap_err();
        assert_eq!(why("a = 1\nrise = a * bogus").line, 2);
        assert!(why("rise = a").why.contains("there is no `a`"));
        assert!(
            why("rise = fade(1, 2)")
                .why
                .contains("takes 1 numbers and got 2")
        );
        assert!(why("rise = (1").why.contains("missing"));
        assert!(why("side = 1").why.contains("has a meaning"));
        assert!(why("a = side").why.contains("nothing says"));
        assert!(
            why(&format!("rise = {}1", "(".repeat(9000)))
                .why
                .contains("longer")
        );
        assert!(
            why(&format!("rise = {}1", "(".repeat(900)))
                .why
                .contains("brackets")
        );
        assert!(
            why(&format!("rise = {}1", "-".repeat(900)))
                .why
                .contains("brackets")
        );
        assert!(Recipe::new("test", "rise = 1", &["side"]).is_err());
        assert!(
            why("detail = side\nrise = 1")
                .why
                .contains("has to be a number")
        );
    }

    /// What it says is nothing has to be nothing, wherever one looks.
    #[test]
    fn nothing_is_nothing() {
        let texts = [
            "rise = fade(away) * depth",
            "rise = fade((abs(side) - 0.2) / 0.3) * (depth + sin(up * 9))",
            "rise = pick(up - 0.3, 0, fade(-ahead * 3)) / (1 + depth * depth)",
            "rise = max(0, 0.1 - away) * exp(-clay) - min(0, up + 0.5) * noise(x, y, z)",
        ];
        let mut skipped = 0;
        for text in texts {
            let recipe = Recipe::new("test", text, &[]).unwrap();
            let mixed = recipe.mix(&[1.0; 6]);
            for k in 0..4000 {
                let random = |i: usize| noise::hash(k, i as u32, 7) * 3.0 - 1.5;
                let wide = |here: Here| 0.4 * noise::hash(k, here as u32, 9);
                let is_known = |here| !matches!(here, Here::Depth | Here::Clay | Here::X);
                let bounds = |here: Here| {
                    let low = random(here as usize);
                    is_known(here).then(|| [low, low + wide(here)])
                };
                if !recipe.is_nothing(&mixed, [true; OUT.len()], bounds) {
                    continue;
                }
                skipped += 1;
                let [rise, ..] = recipe.run(&mixed, [true; OUT.len()], |here, page| {
                    for (i, value) in page.iter_mut().enumerate() {
                        let share = noise::hash(i as u32, here as u32, k);
                        *value =
                            bounds(here).map_or(share, |[low, high]| low + share * (high - low));
                    }
                });
                assert!(rise.unwrap().iter().all(|rise| *rise == 0.0), "{text} {k}");
            }
        }
        assert!(skipped > 2000, "{skipped}");
    }

    #[test]
    fn only_what_matters_is_worked_out() {
        let text = "spare = noise(x, y, z)\nrise = away * 2 * 3";
        let recipe = Recipe::new("test", text, &[]).unwrap();
        assert!(!recipe.looks_at(Here::X) && recipe.looks_at(Here::Away));
        assert!(!recipe.drags() && recipe.shapes() && !recipe.evens());
    }

    /// Against the same in Rust: `cargo test --release -p flesh-kernel recipe -- --ignored --nocapture`.
    #[test]
    #[ignore = "it only takes time"]
    fn speed() {
        let text = "lift = 1.25 * (0.05 + 0.3 * strength)\n\
            near = 0.35 * fade((abs(side) - 0.2) / 0.65) * fade((abs(ahead) - 0.3) / 0.6)\n\
            near = near2\n";
        let text = text.replace("near = near2\n", "")
            + "thin = near * fade((away - 0.7) / 0.3) * fade((abs(up) - 0.2) / 0.4)\n\
               missing = max(depth - up + lift * fade(ahead), 0)\n\
               rise = thin * missing * missing / (missing + 0.3 * lift)";
        let recipe = Recipe::new("test", &text, &[]).unwrap();
        let line: [f32; PAGE] = std::array::from_fn(|i| i as f32 / PAGE as f32);
        let mixed = recipe.mix(&[1.0, 0.8, 0.0, 0.1, 0.01, 7.0]);
        let count = 20_000;
        let start = std::time::Instant::now();
        let mut sum = 0.0;
        for _ in 0..count {
            let [rise, ..] = recipe.run(&mixed, [true; OUT.len()], |_, page| {
                *page = std::hint::black_box(line)
            });
            sum += rise.unwrap()[7];
        }
        let recipe_time = start.elapsed().as_secs_f64() / f64::from(count) * 1e6;
        let start = std::time::Instant::now();
        for _ in 0..count {
            let line = std::hint::black_box(&line);
            let page: [f32; PAGE] = std::array::from_fn(|i| {
                let (side, ahead, away, up, depth) = (line[i], line[i], line[i], line[i], line[i]);
                let lift = 1.25 * (0.05 + 0.3 * std::hint::black_box(0.8));
                let near = 0.35
                    * fade(((side.abs() - 0.2) / 0.65).max(0.0))
                    * fade(((ahead.abs() - 0.3) / 0.6).max(0.0))
                    * fade(((away - 0.7) / 0.3).max(0.0))
                    * fade(((up.abs() - 0.2) / 0.4).max(0.0));
                let missing = (depth - up + lift * fade(ahead)).max(0.0);
                near * missing * missing / (missing + 0.3 * lift)
            });
            sum += std::hint::black_box(page)[7];
        }
        let own_time = start.elapsed().as_secs_f64() / f64::from(count) * 1e6;
        println!(
            "a page takes {recipe_time:.2} us as a recipe and {own_time:.2} us in Rust ({sum})"
        );
    }
}
