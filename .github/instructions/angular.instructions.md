---
applyTo: "**/*.ts,**/*.html,**/*.css"
description: "Dev Commander Angular 22 (zoneless) & TypeScript instructions"
---

Follow `.agents/rules/angular-22.md` and `AGENTS.md`:
- Angular 22+, zoneless, standalone components (do NOT write `standalone: true` or `ChangeDetectionStrategy.OnPush`, both are defaults in v22+).
- Use `input()`, `output()`, `model()`, `signal()`, `computed()`, `linkedSignal()`, `inject()`, native `@if`/`@for`/`@switch`, Signal Forms (`@angular/forms/signals`), and `host` object (no `@HostBinding`/`@HostListener`).
- Avoid `any`, `ngClass`, `ngStyle`, `CommonModule`.
- Style exclusively via `--dc-*` / `--ed-*` / `--syn-*` CSS custom properties; pass WCAG AA & AXE checks.
