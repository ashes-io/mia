//! Reads the catalogues and says what is in them.

use std::{collections::HashMap, sync::LazyLock};

use fluent_bundle::{
    FluentArgs, FluentResource, FluentValue, concurrent::FluentBundle, types::FluentNumber,
};
use unic_langid::LanguageIdentifier;

use super::{
    Language,
    region::{self, Formats},
    spacing,
};

include!(concat!(env!("OUT_DIR"), "/texts.rs"));

/// What mia can say in one language.
pub struct Catalogue {
    bundle: FluentBundle<FluentResource>,
    is_spaced: bool,
    /// The texts without variables.
    fixed: HashMap<&'static str, String>,
    formats: Formats,
}

impl Catalogue {
    fn read(tag: &str, files: &[&str]) -> Self {
        let language = tag.parse::<LanguageIdentifier>();
        let mut language = language.expect("a catalogue is named after its language");
        language.region = Some(*region::HERE);
        let formats = Formats::new(&language);
        let mut bundle = FluentBundle::new_concurrent(vec![language]);
        bundle.set_formatter(Some(region::numbers));
        bundle.add_builtins().expect("nothing is there yet");
        let is_spaced = bundle.locales[0].language.as_str() == "zh";
        if is_spaced {
            bundle.set_transform(Some(spacing::within));
        }
        #[cfg(feature = "pseudo")]
        if tag == "en-XA" {
            bundle.set_transform(Some(crate::pseudo::stretch));
        }
        for file in files {
            let file = FluentResource::try_new((*file).into());
            let added = bundle.add_resource(file.expect("the build has read it"));
            added.expect("the build has seen each text only once");
        }
        let mut catalogue = Self {
            bundle,
            is_spaced,
            fixed: HashMap::new(),
            formats,
        };
        let nothing = FluentArgs::new();
        let fixed = NAMES
            .iter()
            .filter_map(|name| Some((*name, catalogue.say(name, &nothing)?)));
        catalogue.fixed = fixed.collect();
        #[cfg(feature = "pseudo")]
        if tag == "en-XA" {
            catalogue
                .fixed
                .insert("locale-of-the-components", "ja".into());
        }
        catalogue
    }

    /// `None` if this language lacks the text, or if it needs more variables than these.
    fn say(&self, name: &str, variables: &FluentArgs) -> Option<String> {
        let words = self.bundle.get_message(name)?.value()?;
        let mut mistakes = Vec::new();
        let said = (self.bundle).format_pattern(words, Some(variables), &mut mistakes);
        mistakes.is_empty().then(|| self.put_together(&said))
    }

    /// A sentence without the marks around what stands for its variables.
    fn put_together(&self, said: &str) -> String {
        match self.is_spaced {
            true => spacing::around(said),
            false => said.replace(spacing::MARKS, ""),
        }
    }
}

impl Language {
    /// The tag of this language, and what mia says in it.
    pub(crate) fn entry(self) -> &'static Entry {
        #[cfg(feature = "pseudo")]
        if self == Self::PSEUDO {
            return &PSEUDO;
        }
        &CATALOGUES[self.0]
    }

    fn catalogue(self) -> &'static Catalogue {
        &self.entry().1
    }

    pub(crate) fn put_together(self, said: &str) -> String {
        self.catalogue().put_together(said)
    }

    /// What a formatter has written, with spaces where this language has them.
    pub(crate) fn spaced(self, written: &str) -> String {
        match self.catalogue().is_spaced {
            true => spacing::within(written).into_owned(),
            false => written.to_owned(),
        }
    }

    pub(crate) fn formats(self) -> &'static Formats {
        &self.catalogue().formats
    }

    /// A text without variables.
    fn text(self, name: &str) -> &'static str {
        let own = self.catalogue().fixed.get(name);
        let words = own.or_else(|| Self::EN.catalogue().fixed.get(name));
        words.expect("the build has found it in English")
    }

    fn say<const N: usize>(self, name: &str, variables: [(&str, FluentValue); N]) -> String {
        let variables = FluentArgs::from_iter(variables);
        let own = self.catalogue().say(name, &variables);
        let words = own.or_else(|| Self::EN.catalogue().say(name, &variables));
        words.expect("the build has found it in English")
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use super::*;

    #[test]
    fn every_language_has_every_text() {
        for (tag, catalogue) in &CATALOGUES {
            let has = |name: &&&str| catalogue.bundle.has_message(name);
            let lacking: Vec<_> = NAMES.iter().filter(|name| !has(name)).collect();
            assert!(lacking.is_empty(), "{tag} lacks {lacking:?}");
        }
    }

    #[test]
    fn every_text_is_used() {
        fn read(path: PathBuf) -> String {
            match fs::read_dir(&path) {
                Ok(folder) => folder.map(|it| read(it.unwrap().path())).collect(),
                Err(_) => fs::read_to_string(&path).unwrap_or_default(),
            }
        }
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let crates = fs::read_dir(crates).unwrap();
        let code: String = crates
            .map(|it| read(it.unwrap().path().join("src")))
            .collect();
        let is_unused = |name: &&&str| {
            let method = name.replace('-', "_");
            // Called, or passed on as a function.
            ![format!(".{method}("), format!("::{method}")]
                .iter()
                .any(|it| code.contains(it))
        };
        let unused: Vec<_> = NAMES.iter().filter(is_unused).collect();
        assert!(unused.is_empty(), "nothing says {unused:?}");
    }
}
