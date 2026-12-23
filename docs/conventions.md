# Conventions

## Source text

Code comments, log and error messages, and test names describe behavior directly. They never cite a document, ADR, issue or PR (no `See docs/...`, `Fixes #42`, `issue_42_...`).

Commit messages and PR descriptions may reference issues (e.g. `Fixes #42`).

## Delivery

Work lands through pull requests. Once a change passes its tests in the container, merge it and push without waiting for a review.

GitHub Actions is unused for now; the container test run is the gate.
