# Mia

Before deciding what to build, or how it looks or behaves, read `docs/requirements.md`. Before building or changing anything on screen, read `docs/design.md`.

## Communication

Chat replies use Chinese (简体中文).

## Ponytail

All coding tasks load the `ponytail` skill.

## TDD

All coding tasks follow TDD.

## Running code

Before any compile, test, dev run or debug session, read `LOCAL.dev` at the repo root and follow it: it sets where code runs. The file is untracked and per-developer, so a clone may not have one.

Before writing or running a test, or touching the test containers or the mock API server, read `docs/testing.md`.

## Conventions

@docs/conventions.md

## Agent skills

### Issue tracker

GitHub issues in this repo, driven by the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Uses the five default labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
