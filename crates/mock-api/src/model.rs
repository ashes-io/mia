use serde::Deserialize;

/// A model on the server's list. Whatever is not said about it, or has no place in a protocol's
/// list, is missing there.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub(crate) id: String,
    pub(crate) name: Option<String>,
    pub(crate) context: Option<u64>,
    pub(crate) output: Option<u64>,
    pub(crate) images: Option<bool>,
    pub(crate) efforts: Option<Vec<String>>,
}

impl Model {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            ..Self::default()
        }
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// How many tokens it can read.
    pub fn context(mut self, tokens: u64) -> Self {
        self.context = Some(tokens);
        self
    }

    /// How many tokens it can write.
    pub fn output(mut self, tokens: u64) -> Self {
        self.output = Some(tokens);
        self
    }

    /// Whether it can look at images.
    pub fn images(mut self, images: bool) -> Self {
        self.images = Some(images);
        self
    }

    /// The levels of reasoning effort it knows. With none, it does not reason.
    pub fn efforts(mut self, levels: &[&str]) -> Self {
        self.efforts = Some(levels.iter().map(ToString::to_string).collect());
        self
    }

    pub(crate) fn reasons(&self) -> Option<bool> {
        self.efforts.as_ref().map(|levels| !levels.is_empty())
    }
}
