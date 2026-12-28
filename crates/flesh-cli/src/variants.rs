//! Tables of variants: a name for each, and where its sliders stand.

use std::{fs, io, path::Path};

use serde_json::Value;

/// One creature out of many that come from the same file.
#[derive(Debug, PartialEq)]
pub struct Variant {
    pub name: String,
    pub sliders: Vec<(String, f64)>,
}

/// Reads a table from a file, or from the standard input if the path is `-`.
pub fn read(path: &Path) -> Result<Vec<Variant>, String> {
    let text = if path == Path::new("-") {
        io::read_to_string(io::stdin())
    } else {
        fs::read_to_string(path)
    };
    let text = text.map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    parse(&text).map_err(|problem| format!("{}: {problem}", path.display()))
}

fn parse(text: &str) -> Result<Vec<Variant>, String> {
    // Spreadsheets like to put this in front.
    let text = text.trim_start_matches('\u{feff}');
    let variants = if text.trim_start().starts_with('[') {
        from_json(text)?
    } else {
        from_csv(text)?
    };
    if variants.is_empty() {
        return Err("there are no variants in it".into());
    }
    for variant in &variants {
        let name = &variant.name;
        let fits = |c: char| c.is_alphanumeric() || "_-. ".contains(c);
        if !name.chars().all(fits) || !name.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            return Err(format!("{name:?} cannot be the name of a file"));
        }
    }
    Ok(variants)
}

fn from_json(text: &str) -> Result<Vec<Variant>, String> {
    let rows: Vec<serde_json::Map<String, Value>> =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    let variant = |(i, row): (usize, serde_json::Map<String, Value>)| {
        let name = row.get("name").and_then(Value::as_str);
        let name = name.ok_or(format!("variant {} has no \"name\"", i + 1))?;
        let sliders = row.iter().filter(|(slider, _)| *slider != "name");
        let sliders = sliders.map(|(slider, at)| {
            let at = at.as_f64();
            let at = at.ok_or(format!("{slider} of {name} is not a number"))?;
            Ok((slider.clone(), at))
        });
        Ok(Variant {
            name: name.to_owned(),
            sliders: sliders.collect::<Result<_, String>>()?,
        })
    };
    rows.into_iter().enumerate().map(variant).collect()
}

fn from_csv(text: &str) -> Result<Vec<Variant>, String> {
    let mut lines = (1..)
        .zip(text.lines())
        .filter(|(_, line)| !line.trim().is_empty());
    let cells = |line: &str| -> Vec<String> {
        let cells = line.split(',').map(str::trim);
        cells
            .map(|cell| cell.trim_matches('"').trim().to_owned())
            .collect()
    };
    let titles = lines
        .next()
        .map(|(_, line)| cells(line))
        .unwrap_or_default();
    let named = titles.iter().position(|title| title == "name");
    let named = named.ok_or("the first line needs titles: name, then sliders")?;
    if titles.iter().any(String::is_empty) {
        return Err("a column has no title".into());
    }
    let variant = |(number, line): (usize, &str)| {
        let row = cells(line);
        if row.len() != titles.len() {
            let [has, needs] = [row.len(), titles.len()];
            return Err(format!(
                "line {number} has {has} columns instead of {needs}"
            ));
        }
        let mut sliders = Vec::new();
        for (slider, at) in titles.iter().zip(&row) {
            // An empty one stays where the creature has it.
            if slider == "name" || at.is_empty() {
                continue;
            }
            let at = at.parse::<f64>().ok().filter(|at| at.is_finite());
            let at = at.ok_or(format!("line {number}: {slider} is not a number"))?;
            sliders.push((slider.clone(), at));
        }
        let name = row[named].clone();
        Ok(Variant { name, sliders })
    };
    lines.map(variant).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_formats_say_the_same() {
        let csv = "\u{feff}name,hunch,\"build\"\r\na1,0.5,-1\r\n\r\na2,,2\r\n";
        let json = r#"[{"name": "a1", "hunch": 0.5, "build": -1}, {"name": "a2", "build": 2}]"#;
        let mut from_json = parse(json).unwrap();
        for variant in &mut from_json {
            variant.sliders.sort_by(|a, b| b.0.cmp(&a.0));
        }
        assert_eq!(parse(csv).unwrap(), from_json);
        assert_eq!(from_json[1].sliders, [("build".to_owned(), 2.0)]);
    }

    #[test]
    fn mistakes_say_where_they_are() {
        for (text, told) in [
            ("", "titles"),
            ("name,hunch\n", "no variants"),
            ("hunch\n1\n", "titles"),
            ("name,hunch\na,1\nb,much\n", "line 3"),
            ("name,hunch\na\n", "line 2"),
            ("name\n../a\n", "../a"),
            ("name\n\"\"\n", "cannot be the name"),
            (r#"[{"hunch": 1}]"#, "variant 1"),
            (r#"[{"name": "a", "hunch": "1"}]"#, "hunch of a"),
        ] {
            let problem = parse(text).unwrap_err();
            assert!(problem.contains(told), "{text:?} says {problem:?}");
        }
    }
}
