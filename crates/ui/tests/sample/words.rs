use mia_ui::Language;

/// What is made up here is there in English and in Chinese. All other languages get the English.
pub trait Either {
    fn either(self, english: &'static str, chinese: &'static str) -> &'static str;
}

impl Either for Language {
    fn either(self, english: &'static str, chinese: &'static str) -> &'static str {
        match self.tag().starts_with("zh") {
            true => chinese,
            false => english,
        }
    }
}
