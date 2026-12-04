# Dev Commander

Cross-platform IDE for software development (modeled after WebStorm / IntelliJ Islands UI), built with **Tauri 2**, **Rust**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a modular Rust-backed **Super-Editor** (starting from `editlicious`'s `ed-core`).

## Target Scope (Stage 1)

- **Languages**: JavaScript, TypeScript, SQL, Rust (plus JSON, XML, HTML, CSS, Markdown)
- **Package Managers & Frameworks**: npm, pnpm (workspaces), NestJS, Angular, Vue.js, React
- **Developer Tools**: Git-Browser, File-Compare (2-/3-way diff & merge), Docker & Registry Explorer, Multi-Tab PTY Shell (Bash/Zsh/PowerShell), AI Assistants & CLI Agents (Claude Code, ChatGPT/Codex, Gemini)
- **Themes**: 21 built-in light & dark themes with independent IDE Theme & Editor Color Scheme selection, OS sync, Compact Mode, and accessibility options

## Monorepo Layout (pnpm Workspaces + Cargo Workspace)

Core features are structured as reusable crates and Angular packages so they also ship as standalone products (**Super-Editor**, **File-Compare**, **Git-Browser**, **Shell-Console**):

```text
crates/
  dc-core/          Shared domain types, errors, 21 built-in themes, safe filesystem helpers
  dc-editor-core/   Super-Editor Rust engine (starting from editlicious ed-core)
  dc-diff/          File-Compare & 3-way merge engine
  dc-git/           Git-Browser engine & branch graph layout
  dc-shell/         Cross-platform PTY shell & AI CLI agent profiles
packages/
  ui-kit/           @dev-commander/ui-kit (21 themes, CSS design tokens, ThemeService)
apps/
  ide/              Flagship Dev Commander IDE (Angular 22 zoneless + Tauri 2 src-tauri/)
docs/
  architecture.md          Full architecture & ADRs
  editlicious-analysis.md  Analysis: copy editlicious vs. new Super-Editor
  ui-spec.md               UI & feature inventory derived from .vorlagen/ui/
```

## AI Rules & Best Practices

- `AGENTS.md`, `GEMINI.md`, `CLAUDE.md`
- `.agents/rules/angular-22.md` (derived from `https://angular.dev/ai/develop-with-ai`)
- `.agents/rules/rust-guidelines.md` (derived from `https://github.com/Ranrar/rustic-prompt`)
- `.agents/rules/tauri-monorepo.md`
- `.github/instructions/{angular,rust}.instructions.md`

## Commands

| Command | Purpose |
|---|---|
| `pnpm install` | Install monorepo dependencies |
| `pnpm start` | Start Angular 22 dev server (`http://localhost:1460`) |
| `pnpm tauri:dev` | Start Dev Commander desktop app (Tauri 2 + Angular 22) |
| `pnpm build` | Build production frontend |
| `pnpm test` | Run Vitest unit tests |
| `pnpm lint` | Run ESLint + angular-eslint |
| `pnpm format` / `pnpm format:check` | Format / check TypeScript, HTML, CSS |
| `pnpm rust:fmt` / `pnpm rust:lint` / `pnpm rust:test` | Rust formatting, Clippy (`-D warnings`), workspace tests |
| `pnpm check` | Run complete verification gate (frontend + Rust) |

## License

MIT - Marc Kronberg
