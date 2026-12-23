# Conventions

## Source text

Code comments, log and error messages, and test names describe behavior directly. They never cite a document, ADR, issue or PR (no `See docs/...`, `Fixes #42`, `issue_42_...`).

Commit messages and PR descriptions may reference issues (e.g. `Fixes #42`).

## Code

Elegant code is a product requirement, on par with a beautiful interface.

- Types carry the domain: a state that makes no sense cannot be constructed.
- The program is modular and layered: domain, agent adapters, messaging, storage and interface are separate modules whose dependencies point one way, towards the domain. Each can be tested without the others.
- Modules are deep: a small interface over substantial behaviour. What is peculiar to one agent CLI stays inside that agent's adapter, and adding an agent touches nothing else.
- Each concept has one name, taken from `GLOSSARY.md`, and one implementation.
- `cargo fmt` and `clippy` are clean, with no blanket `allow`.
- Before merging, reread the whole diff as a newcomer would, and simplify what makes you pause.

## Delivery

Work lands through pull requests. Once a change passes its tests in the container, merge it and push without waiting for a review.

GitHub Actions is unused for now; the container test run is the gate.
