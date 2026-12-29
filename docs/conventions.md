# Conventions

## Source text

Code comments, log and error messages, and test names describe behavior directly. They never cite a document, ADR, issue or PR (no `See docs/...`, `Fixes #42`, `issue_42_...`).

Commit messages and PR descriptions may reference issues (e.g. `Fixes #42`).

## Code

Elegant code is a product requirement, on par with a beautiful interface.

- Types carry the domain: a state that makes no sense cannot be constructed.
- The program is modular and layered: domain, agent adapters, messaging, storage and interface are separate modules whose dependencies point one way, towards the domain. Each can be tested without the others.
- Modules are deep: a small interface over substantial behaviour. What is peculiar to one agent CLI stays inside that agent's adapter, and adding an agent touches nothing else.
- Solutions are general. Mia learns what an agent is doing from signals the agent declares: protocol events, hooks, exit codes, reported capabilities. Text on a screen or in a reply is shown, never recognised by pattern to infer state; where no signal exists, the state is `Unknown` and the interface says so.
- Agents are told apart by the capabilities their adapter declares, so code outside the adapters has no branch on which agent it is.
- No text for the user stands in the code. It has a name there, and its words in the catalogue of each language.
- Each concept has one name, taken from `GLOSSARY.md`, and one implementation.
- `cargo fmt` and `clippy` are clean, with no blanket `allow`.
- Before merging, reread the whole diff as a newcomer would, and simplify what makes you pause.

## Delivery

Work lands through pull requests. Once a change passes its tests in the container, merge it and push without waiting for a review.

A pull request that changes something on screen shows it: pictures of before and after in its description, in light and dark and with the states that matter. A ticket about something on screen gets pictures of how it is, and of the result when it closes. They lie on the branch `pictures`, never on `main`, and contain made-up content only.

The container test run (`scripts/check`) is the development test gate; GitHub Actions builds and publishes multi-platform Linux, Arch Linux and Windows x86-64 releases on `v*` tags.

Finished features are followed by polish rounds over the whole product. Each round uses the built app as a user would, in both modes, themes and languages, and rereads the code; it looks for rough visuals, awkward interaction, slow paths, unclear wording, untested failures and code that could be simpler. What it finds is fixed and merged before the next round starts. Polishing ends with a round that finds nothing worth fixing.
