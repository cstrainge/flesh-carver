//! Opening creatures without a window.

use std::{
    collections::BTreeSet,
    path::Path,
    sync::{Mutex, PoisonError},
};

use flesh_creature::Document;
use flesh_viewport::Studio;

use crate::Failure;

/// What to change about a creature.
#[derive(Clone, Default)]
pub struct Changes {
    pub sliders: Vec<(String, f64)>,
    pub fat: Option<f32>,
}

/// Opens a creature's file and moves its sliders. What cannot be used in it is told, or
/// is a failure if it is `strict`.
pub fn open(path: &Path, changes: &Changes, strict: bool) -> Result<Document, Failure> {
    let mut document = Document::open(path)?;
    for (name, to) in &changes.sliders {
        if !document.set_slider(name, *to) {
            let names = document.sliders().join(", ");
            let names = if names.is_empty() { "none" } else { &names };
            return Err(format!("it has no slider {name:?}. Its sliders: {names}").into());
        }
        let settings = document.slider_settings().into_iter();
        let slider = settings.rev().find(|slider| slider.name == *name);
        if let Some(slider) = slider
            && (slider.value - to).abs() > 1e-3 * to.abs().max(1.0)
        {
            let [low, high] = slider.range;
            return Err(format!("slider {name} goes from {low} to {high}, not to {to}").into());
        }
    }
    let body = document.build();
    let notices = body.notices.iter().chain(document.carving_notices());
    let notices: Vec<_> = notices.map(ToString::to_string).collect();
    if strict && !notices.is_empty() {
        return Err(notices.join("\n").into());
    }
    // Many variants of one creature have the same to tell.
    static TOLD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    for notice in notices {
        if !told.contains(&notice) {
            eprintln!("{notice}");
            told.insert(notice);
        }
    }
    drop(told);
    body.armature.ok_or("it has no body yet")?.compile()?;
    Ok(document)
}

/// The same, ready to work on, with all of its sculpting.
pub fn studio(path: &Path, changes: &Changes, strict: bool) -> Result<Studio, Failure> {
    ready(open(path, changes, strict)?, changes)
}

/// Puts an open creature on the table, with all of its sculpting.
pub fn ready(document: Document, changes: &Changes) -> Result<Studio, Failure> {
    let mut studio = Studio::open(document).ok_or("it has no body yet")?;
    if let Some(fat) = changes.fat
        && !studio.set_fat(fat)
    {
        return Err("something in it keeps its fat from changing".into());
    }
    studio.finish_clay();
    studio.finish_hide();
    studio.finish_hair();
    Ok(studio)
}
