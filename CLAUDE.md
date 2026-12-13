# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

burnarr is a CD burner. The repo is greenfield: no source code, language, build system, or tests yet. Once a stack is chosen, record its build/lint/test commands (including running a single test) and the architecture here.

## Design system

Designing or building any UI (screen, dialog, component, copy): read `docs/design/README.md` first. It holds the rules, the step-by-step for new UIs, and pointers to the tokens, component CSS, live reference page and pattern docs.

## Vendored skills

`.claude/skills/` and `.agents/skills/` hold skills installed from `mattpocock/skills`, pinned by commit and hash in `skills-lock.json`. They are third-party: change them by updating the upstream pin, and keep project-specific guidance in this file instead of editing the skill files, since local edits break the lock hashes.

## Agent skills

### Issue tracker

Issues live in GitHub Issues for `tanby-dynamics/burnarr`, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default triage labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`), all created on GitHub. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root, created as needed. See `docs/agents/domain.md`.
