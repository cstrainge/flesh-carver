use crate::carving::section;
use crate::layers::Creature;
use crate::{Notice, Source};
use flesh_syntax::ast::{self, File, Item};
use flesh_syntax::{Kind, Tree, parse};
use std::path::Path;
use std::{error::Error, fmt, fs, io};

/// Parsed files, and the creatures and traits in them.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub(crate) files: Vec<(String, Tree)>,
}

/// Why a creature could not be loaded at all.
#[derive(Debug)]
pub enum LoadError {
    Read {
        file: String,
        error: io::Error,
    },
    /// The file has syntax errors.
    Syntax(Vec<Notice>),
    /// No file in the library declares this name.
    NotFound(String),
    /// This creature inherits from itself.
    Loop(String),
    /// The file declares no creature.
    NoCreature(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Read { file, error } => write!(f, "cannot read {file}: {error}"),
            LoadError::Syntax(errors) => {
                let lines: Vec<_> = errors.iter().map(Notice::to_string).collect();
                write!(f, "{}", lines.join("\n"))
            }
            LoadError::NotFound(name) => write!(f, "there is no creature called `{name}`"),
            LoadError::Loop(name) => write!(f, "`{name}` inherits from itself"),
            LoadError::NoCreature(file) => write!(f, "{file} has no creature in it"),
        }
    }
}

impl Error for LoadError {}

impl Library {
    /// Adds a file's text. `file` is the name to use in messages. Its scars and its pose, in
    /// the `carving` block, are left out: they are about that creature alone.
    pub fn add(&mut self, file: impl Into<String>, source: &str) -> Result<(), LoadError> {
        let file = file.into();
        let rest = section::split(source).map(|(rest, _)| rest);
        let mut parsed = parse(rest.as_deref().unwrap_or(source));
        if !parsed.errors.is_empty() {
            // On the lines where they are in the file.
            if let Some(blanked) = section::blanked(source) {
                parsed = parse(&blanked);
            }
            let notice = |e: flesh_syntax::ParseError| Notice {
                file: file.clone(),
                position: e.position,
                message: e.message,
            };
            return Err(LoadError::Syntax(
                parsed.errors.into_iter().map(notice).collect(),
            ));
        }
        self.files.push((file, parsed.tree));
        Ok(())
    }

    /// Reads a file and everything it inherits, and returns the name of the
    /// first creature in it.
    ///
    /// A base that no loaded file declares is looked for next to the file that
    /// names it, so `base_biped` comes from `base_biped.flesh`.
    pub fn open(&mut self, path: &Path) -> Result<String, LoadError> {
        let first = self.files.len();
        self.read(path)?;
        self.open_bases(path, first)
    }

    /// The same, but the first file holds this text and not what is on disk.
    pub(crate) fn open_text(&mut self, path: &Path, source: &str) -> Result<String, LoadError> {
        let first = self.files.len();
        self.add(path.display().to_string(), source)?;
        self.open_bases(path, first)
    }

    /// Reads what the file at `path` inherits, which is number `first`.
    fn open_bases(&mut self, path: &Path, first: usize) -> Result<String, LoadError> {
        let folder = path.parent().unwrap_or(Path::new(""));
        let mut next = first;
        while next < self.files.len() {
            let bases: Vec<String> = creatures(&self.files[next].1)
                .flat_map(ast::Creature::bases)
                .map(str::to_owned)
                .collect();
            for base in bases {
                let file = folder.join(format!("{base}.flesh"));
                if self.find(&base).is_none() && file.is_file() {
                    self.read(&file)?;
                }
            }
            next += 1;
        }
        let mut items = File::new(&self.files[first].1).items();
        let name = items.find_map(|item| match item {
            Item::Creature(c) => c.name(),
            _ => None,
        });
        name.map(str::to_owned)
            .ok_or_else(|| LoadError::NoCreature(path.display().to_string()))
    }

    fn read(&mut self, path: &Path) -> Result<(), LoadError> {
        let file = path.display().to_string();
        match fs::read_to_string(path) {
            Ok(source) => self.add(file, &source),
            Err(error) => Err(LoadError::Read { file, error }),
        }
    }

    /// Layers a creature over everything it inherits. A base that cannot be
    /// found is left out with a notice.
    pub fn creature(&self, name: &str) -> Result<Creature<'_>, LoadError> {
        let (source, view) = self
            .find(name)
            .ok_or_else(|| LoadError::NotFound(name.into()))?;
        let mut creature = Creature::default();
        self.layer(
            source,
            view,
            &mut creature,
            &mut Vec::new(),
            &mut Vec::new(),
        )?;
        Ok(creature)
    }

    /// Applies `view` to `creature`, after its bases from left to right and
    /// before the adjustments of its traits.
    ///
    /// `path` holds the creatures being expanded, to catch loops. `done` holds
    /// those already applied: one that is inherited twice still counts once.
    fn layer<'a>(
        &'a self,
        source: Source<'a>,
        view: ast::Creature<'a>,
        creature: &mut Creature<'a>,
        path: &mut Vec<&'a str>,
        done: &mut Vec<&'a str>,
    ) -> Result<(), LoadError> {
        let name = view.name().unwrap_or_default();
        if path.contains(&name) {
            return Err(LoadError::Loop(name.to_owned()));
        }
        if done.contains(&name) {
            return Ok(());
        }
        path.push(name);
        let mut traits = Vec::new();
        for base in view.bases() {
            match self.find(base) {
                Some((source, view)) => {
                    let is_new = !done.contains(&base);
                    self.layer(source, view, creature, path, done)?;
                    if is_new && source.node.kind() == Kind::Trait {
                        traits.push((source, view));
                    }
                }
                None => creature.notices.push(source.notice(format!(
                    "`{base}` was not found, so `{name}` is built without it"
                ))),
            }
        }
        path.pop();
        done.push(name);
        creature.set(source, view);
        // The creature that lists a trait gets its adjustments once its own body
        // is in place. Otherwise they would act only on inherited parts.
        if source.node.kind() != Kind::Trait {
            creature.adjust(source, view);
        }
        for (source, view) in traits {
            creature.adjust(source, view);
        }
        Ok(())
    }

    fn find(&self, name: &str) -> Option<(Source<'_>, ast::Creature<'_>)> {
        self.files.iter().find_map(|(file, tree)| {
            let view = creatures(tree).find(|c| c.name() == Some(name))?;
            Some((
                Source {
                    file,
                    node: view.node(),
                },
                view,
            ))
        })
    }
}

/// Every creature and trait in a file.
pub(crate) fn creatures(tree: &Tree) -> impl Iterator<Item = ast::Creature<'_>> {
    File::new(tree).items().filter_map(|item| match item {
        Item::Creature(c) | Item::Trait(c) => Some(c),
        Item::Scatter(_) => None,
    })
}
