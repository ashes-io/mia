//! What the build makes of the catalogues, and which mistakes it finds.

#[path = "../build/texts.rs"]
mod texts;

use texts::{Catalogue, code};

/// The code for one file in English and one in German.
fn build(english: &str, german: &str) -> Result<String, String> {
    let catalogue = |language: &str, content: &str| Catalogue {
        language: language.into(),
        files: vec![(format!("{language}/file.ftl").into(), content.into())],
    };
    code(&[catalogue("de", german), catalogue("en", english)])
}

#[test]
fn a_text_becomes_a_method_with_typed_arguments() {
    let code = build(
        "cancel = Cancel\nwaits = { $count ->\n    [one] { $who } waits\n   *[other] { $count } wait\n }\nfull = { NUMBER($share) }%",
        "cancel = Abbrechen",
    )
    .unwrap();
    for method in [
        "fn cancel(self) -> &'static str",
        "fn waits(self, count: impl Into<FluentNumber>, who: &str) -> String",
        "fn full(self, share: impl Into<FluentNumber>) -> String",
    ] {
        assert!(code.contains(method), "{method} is not in {code}");
    }
}

#[test]
fn a_number_is_one_if_any_language_needs_its_plural_form() {
    let german = "tries = { $count ->\n    [one] ein Versuch\n   *[other] { $count } Versuche\n }";
    let code = build("tries = Tries: { $count }", german).unwrap();
    assert!(code.contains("fn tries(self, count: impl Into<FluentNumber>)"));
}

#[test]
fn a_mistake_ends_the_build() {
    for (english, german, mistake) in [
        (
            "close = Close",
            "clsoe = Zu",
            "de/file.ftl: clsoe is not in English",
        ),
        (
            "close = Close { $name }",
            "close = { $nmae } schließen",
            "de/file.ftl: close has no $nmae in English",
        ),
        ("a = A\na = B", "", "en/file.ftl: a is there twice"),
    ] {
        assert_eq!(build(english, german).unwrap_err(), mistake);
    }
    let broken = build("fine = Fine\nbroken = { $", "").unwrap_err();
    assert!(broken.starts_with("en/file.ftl:2: "), "{broken}");
    for pieces in ["a = A\nb = { a } B", "-a = A", "a = A\n    .b = B"] {
        let refused = build(pieces, "").unwrap_err();
        assert!(refused.contains("nothing else"), "{refused}");
    }
}
