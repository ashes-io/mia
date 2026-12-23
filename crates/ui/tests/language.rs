//! Alone in its file, because the component library keeps one language for the whole process.

use gpui_kit::{TestAppContext, component};
use mia_ui::{ActiveLanguage as _, Language, choose_language};

#[gpui_kit::test]
async fn the_component_library_speaks_the_chosen_language(cx: &mut TestAppContext) {
    cx.update(mia_ui::init);
    for (language, locale) in [(Language::Chinese, "zh-CN"), (Language::English, "en")] {
        cx.update(|cx| {
            choose_language(Some(language), cx);
            assert_eq!(cx.language(), language);
            assert_eq!(&*component::locale(), locale);
        });
    }
}
