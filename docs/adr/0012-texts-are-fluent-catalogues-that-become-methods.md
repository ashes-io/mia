# Texts are Fluent catalogues that become methods

Every text of mia stands in a catalogue: a folder of [Fluent](https://projectfluent.org) files for each language, which is part of the program. A build script reads them and makes a method of `Language` from every text, `needs-you = …` becoming `l.needs_you(count)`. So the compiler finds a text that does not exist, a missing argument, and a number where words belong. The build itself refuses broken syntax and a text or variable that English does not have. Tests find what a language lacks and what nobody says.

All of it is a crate of its own that knows nothing of the window, because the tray, the messages of the desktop and the command line speak to the user, too.

A text is a whole sentence. It may have variables, plural forms and selections, but no references to other texts, because those bring back sentences made of pieces.

What the region of the user decides, numbers, dates, times and lists, comes from CLDR through ICU4X. The texts get it ready to be read.

## Considered options

- **Pairs in the code**, `pick("English", "中文")`, as it was: none could be missing, but a third language would have touched 75 files, and every text with a number or a name in it was a `match` on the language.
- **`fl!` of `i18n-embed-fl`** checks names and arguments while compiling, too. It does not know whether an argument is a number, or that a text is unused, and brings a loader with global state.
- **`fluent-typed`** generates methods as we do. It cannot set how numbers are written or change the words on their way out, which the spaces in Chinese and the pseudo language need, and it is young and little used. What we need of it is a build script of two hundred lines.
- **gettext** has no selection besides plural forms, and the English sentence is its key, so correcting that sentence loses its translations. **`rust-i18n`**, which the component library uses, checks nothing.
- **ICU MessageFormat 2** would be the standard. ICU4X has only the beginning of a parser for it.

## Consequences

- Fluent's crates change rarely, and their own number format is plain. mia sets its own.
- A crate cannot add methods to a type of another one. The window has its own type around `Language`, so that its views can say things like `l.refused(&reason)`, which choose among several texts.
- The test for unused texts looks for the names of the methods in the code. A text that is named like a method of something else, such as `close`, can hide from it.
- The variables of a method are in alphabetical order. That survives a new wording, but renaming a variable can change the order: two of the same kind are then to be checked at each call.
- ICU4X is under the Unicode licence (`Unicode-3.0`), which is as free as MIT and asks only that its notice goes along. Parts of it were in mia before.
- Translators can use the tools that know Fluent, such as Pontoon and Weblate.
