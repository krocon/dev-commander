# Reference TODO Linter (`dev-commander.reference-todo-linter`)

Bundled reference WebAssembly Component Model (WIT v1) extension for Dev Commander.

## Features
- **Diagnostics**: Flags `TODO` (`TODO001`, Warning) and `FIXME` (`FIXME001`, Error) annotations.
- **Command Palette**: Registers `referenceTodo.scanSummary` (*TODO Linter: Summarize Open TODOs*).
- **Status Bar**: Displays live `TODOs: N` count and runs summary on click.
- **Editor Intelligence**: Provides `TODO(owner): ` / `FIXME(urgent): ` completions, hover cards, and quick-fix code actions.
- **AI Chat Integration**: Provides `/todo-audit` slash command and `todo-list` context provider.

## Reproducible Build

```sh
dc ext build extensions/reference-todo-linter
dc ext test extensions/reference-todo-linter
```
