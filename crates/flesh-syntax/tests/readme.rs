//! Keeps the README short and its links whole. It sits in this crate because it builds fastest.

use std::{
    fs,
    path::{Path, PathBuf},
};

const MOST_LINES: usize = 110;
const MOST_WORDS: usize = 750;

/// Where our own files are on the web: pictures at the first, pages and folders at the others.
const OURS: [&str; 3] = [
    "https://raw.githubusercontent.com/cstrainge/flesh-carver/main/",
    "https://github.com/cstrainge/flesh-carver/blob/main/",
    "https://github.com/cstrainge/flesh-carver/tree/main/",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn the_readme_is_no_bag_of_holding() {
    let text = fs::read_to_string(root().join("README.md")).unwrap();
    let (lines, words) = (text.lines().count(), text.split_whitespace().count());
    assert!(
        lines <= MOST_LINES && words <= MOST_WORDS,
        "README.md has {lines} lines and {words} words. At most {MOST_LINES} and {MOST_WORDS} fit.\n\
         New features don't go in the README. What a tool does goes on its card in\n\
         crates/flesh-viewport/help, and everything else in docs/manual. The README only changes\n\
         when the reason to care about Flesh Carver does, and a new feature needs a yes from\n\
         whoever guards it. Don't raise these numbers."
    );
}

#[test]
fn links_and_pictures_are_there() {
    let readme = root().join("README.md");
    let mut pages = vec![readme.clone()];
    for folder in ["docs", "docs/manual"] {
        let files = fs::read_dir(root().join(folder)).unwrap();
        let files = files.map(|file| file.unwrap().path());
        pages.extend(files.filter(|file| file.extension().is_some_and(|end| end == "md")));
    }
    let mut lost = Vec::new();
    for page in pages {
        let text = fs::read_to_string(&page).unwrap();
        let in_markdown = text
            .split("](")
            .skip(1)
            .filter_map(|rest| rest.split_once(')'));
        let in_html = text
            .split("src=\"")
            .skip(1)
            .filter_map(|rest| rest.split_once('"'));
        for (link, _) in in_markdown.chain(in_html) {
            let file = link.split('#').next().unwrap();
            let ours = OURS.iter().find_map(|start| file.strip_prefix(start));
            let target = match ours {
                Some(path) => root().join(path),
                None if file.is_empty() || link.contains("://") => continue,
                // crates.io looks for these in another folder than GitHub does.
                None if page == readme => {
                    lost.push(format!(
                        "README.md needs the whole address of {link}, starting with one of\n{}",
                        OURS.join("\n")
                    ));
                    continue;
                }
                None => page.parent().unwrap().join(file),
            };
            if !target.exists() {
                lost.push(format!("{} links to {link}", page.display()));
            }
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}
