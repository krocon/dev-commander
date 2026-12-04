# @dev-commander/shell-console

Standalone Angular 22 (zoneless) multi-tab PTY Shell Console package with ANSI rendering, split panes, clickable file/URL links, custom shell profiles, and an AI Agents launcher menu.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/shell-console`), paired with Rust crate `crates/dc-shell` and standalone app `apps/shell-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Key Exports

- **Components**: `ShellConsoleComponent` (`<dc-shell-console>`)
- **Backend Contract**: `SHELL_BACKEND_API`, `ShellBackendApi`, `InMemoryShellBackend`
- **Terminal Utilities**: `detectTerminalLinks`, `ansiColorToCss`, `ShellProfile`, `ShellOutputChunk`, `ShellFileLinkEvent`

## Usage

```ts
import { Component } from '@angular/core';
import { ShellConsoleComponent } from '@dev-commander/shell-console';

@Component({
  selector: 'dc-shell-host',
  imports: [ShellConsoleComponent],
  template: `<dc-shell-console initialCwd="/workspace" />`,
})
export class ShellHostComponent {}
```

## Verification

```bash
pnpm --filter @dev-commander/shell-console build
```
