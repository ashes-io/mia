//! From catalogues to Rust: a method for each text, with an argument for each of its variables.

use std::{collections::BTreeMap, fmt::Write as _, path::PathBuf};

use fluent_syntax::{
    ast::{Entry, Expression, InlineExpression, Message, Pattern, PatternElement, VariantKey},
    parser,
};

/// The language that says which texts there are, and with which arguments.
const REFERENCE: &str = "en";

/// Which plural form a number takes. `other` is left out, because any selection may have it.
const PLURAL_FORMS: [&str; 5] = ["zero", "one", "two", "few", "many"];

pub struct Catalogue {
    /// Its tag, such as `zh-Hans`.
    pub language: String,
    pub files: Vec<(PathBuf, String)>,
}

/// What a caller has to know of a text.
struct Text {
    /// By name, so that a new wording does not change their order.
    arguments: BTreeMap<String, Kind>,
    outline: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Words,
    /// Written as the language writes it, or decides on the plural form.
    Number,
}

/// The code for these catalogues, or what is wrong in them and where.
pub fn code(catalogues: &[Catalogue]) -> Result<String, String> {
    let is_reference = |it: &&Catalogue| it.language == REFERENCE;
    let reference = catalogues.iter().find(is_reference);
    let mut texts = read(reference.ok_or("there is no catalogue in English")?, None)?;
    for catalogue in catalogues.iter().filter(|it| !is_reference(it)) {
        for (id, text) in read(catalogue, Some(&texts))? {
            let arguments = &mut texts.get_mut(&id).unwrap().arguments;
            for (name, kind) in text.arguments {
                let known = arguments.get_mut(&name).unwrap();
                *known = kind.max(*known);
            }
        }
    }
    let mut code = String::new();
    write(&mut code, catalogues, &texts).unwrap();
    Ok(code)
}

/// The texts of a catalogue. All that is not in `reference` is a mistake.
fn read(
    catalogue: &Catalogue,
    reference: Option<&BTreeMap<String, Text>>,
) -> Result<BTreeMap<String, Text>, String> {
    let mut texts = BTreeMap::new();
    for (path, content) in &catalogue.files {
        let file = path.display();
        let resource = parser::parse(&content[..]).map_err(|(_, errors)| {
            let line = content[..errors[0].pos.start].matches('\n').count() + 1;
            format!("{file}:{line}: {}", errors[0].kind)
        })?;
        for entry in resource.body {
            let message = match entry {
                Entry::Message(message) => message,
                Entry::Term(term) => {
                    return Err(format!("{file}: -{}: {}", term.id.name, RULE));
                }
                _ => continue,
            };
            let id = message.id.name.to_owned();
            let text = Text::read(&message).map_err(|why| format!("{file}: {id}: {why}"))?;
            if let Some(reference) = reference {
                let known = reference.get(&id);
                let known = known.ok_or_else(|| format!("{file}: {id} is not in English"))?;
                let mut names = text.arguments.keys();
                if let Some(name) = names.find(|name| !known.arguments.contains_key(*name)) {
                    return Err(format!("{file}: {id} has no ${name} in English"));
                }
            }
            if texts.insert(id.clone(), text).is_some() {
                return Err(format!("{file}: {id} is there twice"));
            }
        }
    }
    Ok(texts)
}

/// References to other texts would put sentences together from pieces.
const RULE: &str = "a text has words, variables, NUMBER() and selections, and nothing else";

impl Text {
    fn read(message: &Message<&str>) -> Result<Self, String> {
        let mut text = Self {
            arguments: BTreeMap::new(),
            outline: String::new(),
        };
        let words = message
            .value
            .as_ref()
            .filter(|_| message.attributes.is_empty());
        text.pattern(words.ok_or(RULE)?)?;
        text.outline = outline(words.unwrap());
        Ok(text)
    }

    fn pattern(&mut self, pattern: &Pattern<&str>) -> Result<(), String> {
        for element in &pattern.elements {
            if let PatternElement::Placeable { expression } = element {
                self.expression(expression)?;
            }
        }
        Ok(())
    }

    fn expression(&mut self, expression: &Expression<&str>) -> Result<(), String> {
        let (selector, variants) = match expression {
            Expression::Inline(inline) => return self.inline(inline, Kind::Words),
            Expression::Select { selector, variants } => (selector, variants),
        };
        let is_number = variants.iter().any(|variant| match variant.key {
            VariantKey::NumberLiteral { .. } => true,
            VariantKey::Identifier { name } => PLURAL_FORMS.contains(&name),
        });
        self.inline(selector, if is_number { Kind::Number } else { Kind::Words })?;
        variants
            .iter()
            .try_for_each(|variant| self.pattern(&variant.value))
    }

    fn inline(&mut self, inline: &InlineExpression<&str>, kind: Kind) -> Result<(), String> {
        match inline {
            InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => {}
            InlineExpression::VariableReference { id } => {
                let known = self.arguments.entry(id.name.into()).or_insert(kind);
                *known = kind.max(*known);
            }
            InlineExpression::FunctionReference { id, arguments } if id.name == "NUMBER" => {
                for argument in &arguments.positional {
                    self.inline(argument, Kind::Number)?;
                }
            }
            InlineExpression::Placeable { expression } => self.expression(expression)?,
            _ => return Err(RULE.into()),
        }
        Ok(())
    }
}

/// The text as a reader of the code wants to see it.
fn outline(pattern: &Pattern<&str>) -> String {
    let part = |element: &PatternElement<&str>| match element {
        PatternElement::TextElement { value } => (*value).to_owned(),
        PatternElement::Placeable { expression } => match expression {
            Expression::Select { variants, .. } => {
                let usual = variants.iter().find(|variant| variant.default);
                usual.map_or(String::new(), |variant| outline(&variant.value))
            }
            Expression::Inline(InlineExpression::VariableReference { id }) => {
                format!("{{{}}}", id.name)
            }
            Expression::Inline(InlineExpression::StringLiteral { value }) => (*value).to_owned(),
            Expression::Inline(_) => "…".into(),
        },
    };
    pattern.elements.iter().map(part).collect()
}

fn write(
    code: &mut String,
    catalogues: &[Catalogue],
    texts: &BTreeMap<String, Text>,
) -> std::fmt::Result {
    let count = catalogues.len();
    writeln!(
        code,
        "type Entry = (&'static str, LazyLock<Catalogue>);\n\npub static CATALOGUES: [Entry; {count}] = ["
    )?;
    for Catalogue { language, files } in catalogues {
        writeln!(code, "{},", entry(language, files))?;
    }
    writeln!(code, "];")?;
    if let Some(english) = catalogues.iter().find(|it| it.language == REFERENCE) {
        let entry = entry("en-XA", &english.files);
        writeln!(
            code,
            "#[cfg(feature = \"pseudo\")]\npub static PSEUDO: Entry = {entry};"
        )?;
    }
    let names: Vec<_> = texts.keys().collect();
    writeln!(
        code,
        "\nstatic NAMES: &[&str] = &{names:?};\n\nimpl Language {{"
    )?;
    for (nth, Catalogue { language, .. }) in catalogues.iter().enumerate() {
        let name = language.replace('-', "_").to_uppercase();
        writeln!(code, "pub const {name}: Self = Self({nth});")?;
    }
    for (id, Text { arguments, outline }) in texts {
        let method = id.replace('-', "_");
        // In quotation marks, because a text can be a mere space.
        let outline = format!("{outline:?}");
        writeln!(code, "#[doc = {outline:?}]")?;
        if arguments.is_empty() {
            writeln!(
                code,
                "pub fn {method}(self) -> &'static str {{ self.text({id:?}) }}"
            )?;
            continue;
        }
        write!(code, "pub fn {method}(self")?;
        for (name, kind) in arguments {
            let kind = match kind {
                Kind::Words => "&str",
                Kind::Number => "impl Into<FluentNumber>",
            };
            write!(code, ", {}: {kind}", name.replace('-', "_"))?;
        }
        write!(code, ") -> String {{ self.say({id:?}, [")?;
        for (name, kind) in arguments {
            let value = name.replace('-', "_");
            match kind {
                Kind::Words => write!(code, "({name:?}, {value}.into()), ")?,
                Kind::Number => write!(code, "({name:?}, FluentValue::Number({value}.into())), ")?,
            }
        }
        writeln!(code, "]) }}")?;
    }
    writeln!(code, "}}")
}

/// A catalogue under its tag, which is read once it is needed.
fn entry(tag: &str, files: &[(PathBuf, String)]) -> String {
    let paths = files.iter().map(|(path, _)| path.to_str());
    let files: String = paths
        .map(|path| format!("include_str!({:?}), ", path.expect("the path is UTF-8")))
        .collect();
    format!("({tag:?}, LazyLock::new(|| Catalogue::read({tag:?}, &[{files}])))")
}
