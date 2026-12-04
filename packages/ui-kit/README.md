# @dev-commander/ui-kit

Shared WebStorm-Islands design tokens, 24 WCAG-AA themes, docking/split-pane layout primitives, Action/Keymap services, and GuiExpert Table wrappers for Angular 22 (zoneless).

## Architecture Boundary

- **Layer**: Leaf library package (`packages/ui-kit`).
- **Allowed workspace dependencies**: None (must never import any other `@dev-commander/*` package or `apps/*`).

## Key Exports

- **Themes & Tokens**: `ThemeService`, `BUILTIN_THEMES`, `APPEARANCE_PERSISTENCE`, `@dev-commander/ui-kit/styles/themes.css`
- **Layout & Actions**: `LayoutService`, `ActionCatalogService`, `KeyboardDispatcherService`
- **UI Components**: `DataGridComponent`, `SplitPaneComponent`, `ModalDialogComponent`, `ContextMenuComponent`, `DropdownComponent`, `BreadcrumbsComponent`, `MenuBarComponent`, `CommandPaletteComponent`, `ToastHostComponent`, `ToastService`, `TooltipDirective`

## Usage

```ts
import { Component, inject } from '@angular/core';
import { ThemeService } from '@dev-commander/ui-kit';

@Component({
  selector: 'dc-example',
  template: `<p>{{ theme.activeIdeTheme().name }}</p>`,
})
export class ExampleComponent {
  readonly theme = inject(ThemeService);
}
```

## Verification

```bash
pnpm --filter @dev-commander/ui-kit build
```
