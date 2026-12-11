# CLAUDE.md - Dev Commander

> Guide for Claude Code and AI collaborators working on **Dev Commander** (`https://github.com/krocon/dev-commander`).
> Author: Marc Kronberg - License: MIT

This file mirrors and points to the single source of truth in `AGENTS.md` and `.agents/rules/`:

1. Read `AGENTS.md` for monorepo layout, non-negotiable architecture rules, commands, and Git policy (direct commits/merges on `main` are expressly permitted).
2. Follow `.agents/rules/angular-22.md` for all TypeScript & Angular 22 (zoneless) code (derived from `https://angular.dev/ai/develop-with-ai`).
3. Follow `.agents/rules/rust-guidelines.md` for all Rust code, cross-platform `#[cfg]` discipline, clippy analysis, debugging, and text hygiene (derived from `https://github.com/Ranrar/rustic-prompt`).
4. Follow `.agents/rules/tauri-monorepo.md` for Tauri 2 IPC, `crates/*` vs `packages/*` boundaries, GuiExpert Table, and Super-Editor rules.
5. Read `docs/architecture.md`, `docs/editlicious-analysis.md`, `docs/ui-spec.md`, and `.prompts/README.md` before starting any feature prompt.

## Quick Verification Gate

Run `pnpm check` before committing to `main`. It validates formatting, ESLint, Vitest unit tests, Angular production build, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --workspace`.

## Promo Website Sync

Whenever files in `site/` change, mirror the updated contents to `/Users/marckronberg/dev.nosync/astro-krocon-de/public/products/dev-commander/` (see `AGENTS.md`, section 6).
