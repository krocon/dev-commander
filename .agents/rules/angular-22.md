---
description: "Angular 22 (zoneless) and TypeScript best practices derived from https://angular.dev/ai/develop-with-ai"
---

# Angular 22 & TypeScript Rules

> Source: Official Angular AI Best Practices (`https://angular.dev/ai/develop-with-ai` / `https://angular.dev/assets/context/best-practices.md`), adapted for **Dev Commander** (Angular 22+, zoneless).

You are an expert in TypeScript, Angular 22+, and scalable web/desktop application development. Write functional, maintainable, performant, and accessible code following modern Angular and TypeScript best practices.

## TypeScript Best Practices

- Use strict type checking (`strict: true`, `noImplicitOverride`, `noPropertyAccessFromIndexSignature`, `noImplicitReturns`, `noFallthroughCasesInSwitch`).
- Prefer type inference when the type is obvious.
- Avoid the `any` type; use `unknown` when a type is uncertain and narrow it explicitly.
- Keep DTO types strictly aligned with Rust `serde(rename_all = "camelCase")` models.

## Angular 22+ Architecture Best Practices

- Always use **standalone components** over `NgModules`.
- **Do NOT** set `standalone: true` inside `@Component`, `@Directive`, or `@Pipe` decorators (it is the default in Angular v20+).
- **Do NOT** set `changeDetection: ChangeDetectionStrategy.OnPush` explicitly (`OnPush` is the default in Angular v22+).
- Run **zoneless** (no `zone.js`); drive all view updates through Signals.
- Implement lazy loading for feature routes and heavy tool panels where appropriate.
- **Do NOT** use `@HostBinding` or `@HostListener` decorators. Declare all host bindings and listeners in the `host` object of `@Component` or `@Directive`.
- Use `NgOptimizedImage` for static raster images (note: `NgOptimizedImage` does not work for inline base64 or SVG data URLs).

## Accessibility Requirements

- Must pass all AXE checks and `@angular-eslint/template/*` accessibility rules.
- Must follow WCAG AA minimums: focus management, color contrast across all themes, keyboard navigation, and proper ARIA attributes (`role`, `aria-label`, `aria-expanded`, `aria-selected`, `aria-controls`).
- Modal dialogs and popups must implement a focus trap and restore focus on close.

## Components

- Keep components small and focused on a single responsibility.
- Use `input()`, `input.required()`, and `output()` functions instead of `@Input()` / `@Output()` decorators.
- Use `model()` for two-way bound properties (`[(prop)]`) instead of pairing `input()` + `output()`.
- Use `computed()` for derived state.
- Use `linkedSignal()` for state derived from reactive sources that also needs local resets/overrides.
- Prefer inline templates for small components; use relative paths for external templates/styles.
- Prefer **Signal Forms** (`@angular/forms/signals`) for new forms (stable in Angular v22+, providing signal-based state, type-safe field access, and schema-based validation).
- When not using Signal Forms, prefer Reactive Forms over Template-driven forms.
- **Do NOT** use `ngClass`; use `[class.foo]="cond"` or `[class]="..."` bindings.
- **Do NOT** use `ngStyle`; use `[style.prop]="val"` or CSS custom properties.
- **Do NOT** import `CommonModule`; import only the specific pipes/directives used (e.g., `AsyncPipe`, `DatePipe`).

## State Management

- Use Signals (`signal`, `computed`, `linkedSignal`) for local and shared state.
- Keep state transformations pure and predictable.
- **Do NOT** use `mutate` on signals; use `update()` or `set()`.
- Use `effect()` sparingly for genuine side effects (DOM theme attribute sync, persistence, Tauri event subscriptions) and clean up with `onCleanup` / `DestroyRef`.

## Templates

- Keep templates simple and declarative; move complex expressions into `computed()` signals.
- Use native control flow (`@if`, `@for` with explicit `track`, `@switch`, `@defer`) instead of `*ngIf`, `*ngFor`, `*ngSwitch`.
- Use the `async` pipe when consuming Observables.
- Do not assume browser globals like `new Date()` or `window` are directly available in templates.

## Services & Dependency Injection

- Design services around a single responsibility.
- Prefer the Angular v22+ `@Service` decorator (or `@Injectable({ providedIn: 'root' })` if `@Service` is not yet exported in the pinned minor package) for singleton services; check installed `@angular/core` exports before using new syntax.
- Always use the `inject()` function instead of constructor injection.
- Inject backend APIs via typed tokens/abstract classes so every feature has a fast unit-test fake and browser-mode fallback.
