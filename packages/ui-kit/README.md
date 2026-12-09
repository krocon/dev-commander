# @dev-commander/ui-kit

Shared WebStorm-Islands design tokens, 24 WCAG-AA themes, docking/split-pane layout primitives, Action/Keymap services, lazy backend proxy utilities, and GuiExpert Table wrappers for Angular 22 (zoneless).

## Architecture Boundary

- **Layer**: Leaf library package (`packages/ui-kit`).
- **Allowed workspace dependencies**: None (must never import any other `@dev-commander/*` package or `apps/*`).

## Subpath Entry Points

- `@dev-commander/ui-kit` - Full package barrel (tokens, themes, layout, actions, icons, UI components, runtime helpers)
- `@dev-commander/ui-kit/command-palette` - Focused entrypoint for `CommandPaletteComponent` and `CommandHistoryService`
- `@dev-commander/ui-kit/styles/themes.css` - Global CSS custom properties (`--dc-*`, `--ed-*`, `--syn-*`) for all 24 UI themes & editor schemes

## Main Modules

- `src/themes.ts`, `src/theme.service.ts`, `styles/themes.css` - Theme registry, independent UI/Editor scheme switching, and OS sync
- `src/layout.service.ts` - Multi-dock tool-window layout persistence and sash resizing
- `src/actions/` - `ActionCatalogService`, `KeyboardDispatcherService`, customizable keymap bindings
- `src/components/` - `DataGridComponent` (`GuiExpert Table`), `SplitPaneComponent`, `ModalDialogComponent`, `ContextMenuComponent`, `DropdownComponent`, `BreadcrumbsComponent`, `MenuBarComponent`, `CommandPaletteComponent`, `CommandHistoryService`, `ToastHostComponent`
- `src/icons/` - `DcIconComponent`, `DcFileIconComponent`, `DcSymbolIconComponent`, `icon-registry.ts`
- `src/runtime/` - `desktop-runtime.ts` and `lazy-backend.ts` (`createLazyBackendProxy`)
- `src/a11y/`, `src/directives/` - Focus trap, roving tabindex, and tooltip directives

## Verification

```bash
pnpm --filter @dev-commander/ide test
pnpm boundaries:check
pnpm icons:check
```
