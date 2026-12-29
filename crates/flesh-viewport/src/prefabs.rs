//! What there is to start from and to add: bodies, parts, and what the artist made. All of it
//! is a list for the window to show.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use flesh_creature::{Clay, pieces};

use crate::{desk::Action, shelf};

/// Where in the grid something is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tab {
    Bodies,
    Parts,
    /// Bodies and parts that the artist kept.
    Yours,
    /// Creatures that were worked on before.
    Recent,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::Bodies, Self::Parts, Self::Yours, Self::Recent];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bodies => "Bodies",
            Self::Parts => "Parts",
            Self::Yours => "Yours",
            Self::Recent => "Open recent",
        }
    }
}

/// What a click does with the creature in front of the artist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Does {
    /// Puts it away for a new one like this.
    Starts,
    /// Puts it away for this one.
    Opens,
    /// Takes this in hand, to pull it out of the body.
    Adds,
}

impl Does {
    /// To stand on it, so that it is clear before the click.
    pub fn label(self) -> &'static str {
        match self {
            Self::Starts => "Start from it",
            Self::Opens => "Open",
            Self::Adds => "Add to this one",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Picture {
    /// A PNG.
    Ready(Arc<[u8]>),
    /// It is on its way.
    Soon,
    /// There is none, and there will not be one.
    Missing,
}

/// One thing in the grid.
#[derive(Clone, Debug)]
pub struct Prefab {
    pub name: String,
    pub tab: Tab,
    pub does: Does,
    pub picture: Picture,
    /// Why a click cannot do anything, if it cannot.
    pub problem: Option<String>,
    /// For the click.
    pub action: Action,
    /// Its file, if it has one that the artist could look for.
    pub path: Option<PathBuf>,
}

impl Prefab {
    /// Whether it is one of those that somebody is looking for.
    pub fn is_like(&self, words: &str) -> bool {
        let name = self.name.to_lowercase();
        let mut words = words.split_whitespace();
        words.all(|word| name.contains(&word.to_lowercase()))
    }
}

/// Where the bodies go that the artist keeps, whether or not it is there yet.
pub fn own_bodies() -> PathBuf {
    shelf::shelf().join("Bodies")
}

/// The file of the body with this name.
pub fn body(name: &str) -> Option<PathBuf> {
    let own = own_bodies();
    let folders = pieces::folders_of("bodies", Some(own.clone()));
    pieces::files(folders, Some(&own)).remove(name)
}

/// Everything there is right now. `has_body` is whether there is a creature to add to.
pub fn all(has_body: bool) -> Vec<Prefab> {
    let made = |name: &str, action| Prefab {
        name: name.to_owned(),
        tab: Tab::Bodies,
        does: Does::Starts,
        picture: Picture::Missing,
        problem: None,
        action,
        path: None,
    };
    let mut all = vec![
        made("Ball of clay", Action::New(Clay::Ball)),
        made("Bare torso", Action::New(Clay::Torso)),
        made("Sample arm", Action::Demo),
    ];
    let own = own_bodies();
    let bodies = pieces::folders_of("bodies", Some(own.clone()));
    let bodies = pieces::files(bodies, Some(&own)).into_iter();
    all.extend(bodies.map(|(name, path)| Prefab {
        tab: tab(&path, &own, Tab::Bodies),
        does: Does::Starts,
        picture: beside(&path),
        problem: shelf::problem(&path),
        action: Action::StartFrom(name.clone()),
        name: nice(&name),
        path: Some(path),
    }));
    let own = pieces::own_folder().unwrap_or_default();
    let parts = pieces::files(pieces::folders(), Some(&own)).into_iter();
    all.extend(parts.map(|(name, path)| {
        let text = std::fs::read_to_string(&path).map_err(|error| error.to_string());
        let broken = text.and_then(|text| pieces::read(&name, &text)).err();
        let alone = (!has_body).then(|| "Start with a body, then add this to it.".to_owned());
        Prefab {
            tab: tab(&path, &own, Tab::Parts),
            does: Does::Adds,
            picture: beside(&path),
            problem: broken.or(alone),
            action: Action::Piece(name.clone()),
            name: nice(&name),
            path: Some(path),
        }
    }));
    all.extend(shelf::creatures().into_iter().map(|path| Prefab {
        name: shelf::name(&path),
        tab: Tab::Recent,
        does: Does::Opens,
        picture: beside(&path),
        problem: shelf::problem(&path),
        action: Action::Open(path.clone()),
        path: Some(path),
    }));
    all
}

/// The artist's own are together, whatever they are.
fn tab(path: &Path, own: &Path, otherwise: Tab) -> Tab {
    if path.starts_with(own) {
        Tab::Yours
    } else {
        otherwise
    }
}

/// The picture with the name of a file, next to it.
fn beside(path: &Path) -> Picture {
    match std::fs::read(path.with_extension("png")) {
        Ok(png) => Picture::Ready(png.into()),
        Err(_) => Picture::Missing,
    }
}

/// The name of a file as a person would write it.
fn nice(name: &str) -> String {
    let name = name.replace('_', " ");
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_ball_comes_first_and_parts_need_a_body() {
        let all = super::all(false);
        assert_eq!(all[0].action, Action::New(Clay::Ball));
        let parts = || all.iter().filter(|prefab| prefab.does == Does::Adds);
        let claw = parts().find(|part| part.name == "Claw").unwrap();
        assert_eq!(
            (claw.tab, &claw.action),
            (Tab::Parts, &Action::Piece("claw".into()))
        );
        assert!(parts().all(|part| part.problem.is_some()));
        let with_body = super::all(true);
        let claw = with_body.iter().find(|prefab| prefab.name == "Claw");
        assert_eq!(claw.unwrap().problem, None);
        assert!(claw.unwrap().is_like("cL"));
    }
}
