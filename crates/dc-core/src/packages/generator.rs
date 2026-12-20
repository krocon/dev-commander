use super::{FrameworkGeneratorKind, GeneratedFile};
use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_bytes, resolve_confined_relative_path};
use std::path::{Path, PathBuf};

/// Generates clean framework scaffold files for Angular 22, NestJS, Vue 3, or React.
pub fn generate_framework_files(
    kind: FrameworkGeneratorKind,
    name: &str,
    target_dir: &str,
) -> DcResult<Vec<GeneratedFile>> {
    let words = split_identifier_words(name);
    if words.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Artifact name must contain at least one ASCII letter or digit",
        ));
    }

    let clean_dir = sanitize_target_dir(target_dir)?;
    let kebab = words.join("-");
    let pascal = words
        .iter()
        .map(|w| capitalize_word(w.as_str()))
        .collect::<Vec<String>>()
        .join("");
    let camel = to_camel_case(&words);

    let join_rel = |file_name: String| -> String {
        if clean_dir.is_empty() {
            file_name
        } else {
            format!("{clean_dir}/{file_name}")
        }
    };

    let files = match kind {
        FrameworkGeneratorKind::AngularComponent => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.component.ts")),
                content: format!(
                    concat!(
                        "import {{ Component, computed, input, output, signal }} from '@angular/core';\n",
                        "\n",
                        "@Component({{\n",
                        "  selector: 'dc-{kebab}',\n",
                        "  template: `\n",
                        "    <section class=\"dc-{kebab}\" [attr.aria-label]=\"title()\">\n",
                        "      <header class=\"dc-{kebab}-header\">\n",
                        "        <h2 class=\"dc-{kebab}-title\">{{{{ title() }}}}</h2>\n",
                        "        <button type=\"button\" class=\"dc-{kebab}-btn\" (click)=\"onAction()\">\n",
                        "          Count: {{{{ countLabel() }}}}\n",
                        "        </button>\n",
                        "      </header>\n",
                        "    </section>\n",
                        "  `,\n",
                        "  styles: `\n",
                        "    :host {{\n",
                        "      display: block;\n",
                        "    }}\n",
                        "\n",
                        "    .dc-{kebab} {{\n",
                        "      padding: 12px;\n",
                        "      border-radius: var(--dc-radius-md);\n",
                        "      border: 1px solid var(--dc-border);\n",
                        "      background: var(--dc-bg-surface);\n",
                        "      color: var(--dc-text);\n",
                        "    }}\n",
                        "\n",
                        "    .dc-{kebab}-btn {{\n",
                        "      padding: 4px 10px;\n",
                        "      border-radius: var(--dc-radius-sm);\n",
                        "      border: 1px solid var(--dc-border);\n",
                        "      background: var(--dc-bg-surface-alt);\n",
                        "      color: var(--dc-text);\n",
                        "      cursor: pointer;\n",
                        "    }}\n",
                        "  `,\n",
                        "}})\n",
                        "export class {pascal}Component {{\n",
                        "  readonly title = input<string>('{pascal}');\n",
                        "  readonly activated = output<number>();\n",
                        "\n",
                        "  readonly count = signal<number>(0);\n",
                        "  readonly countLabel = computed(() => `${{this.count()}}`);\n",
                        "\n",
                        "  onAction(): void {{\n",
                        "    this.count.update((value) => value + 1);\n",
                        "    this.activated.emit(this.count());\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.component.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ describe, expect, it }} from 'vitest';\n",
                        "import {{ {pascal}Component }} from './{kebab}.component';\n",
                        "\n",
                        "describe('{pascal}Component', () => {{\n",
                        "  it('increments count signal on action', () => {{\n",
                        "    const component = new {pascal}Component();\n",
                        "    expect(component.count()).toBe(0);\n",
                        "    component.onAction();\n",
                        "    expect(component.count()).toBe(1);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::AngularService => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.ts")),
                content: format!(
                    concat!(
                        "import {{ Injectable, computed, signal }} from '@angular/core';\n",
                        "\n",
                        "export interface {pascal}Item {{\n",
                        "  readonly id: string;\n",
                        "  readonly label: string;\n",
                        "}}\n",
                        "\n",
                        "@Injectable({{ providedIn: 'root' }})\n",
                        "export class {pascal}Service {{\n",
                        "  private readonly itemsState = signal<readonly {pascal}Item[]>([]);\n",
                        "\n",
                        "  readonly items = this.itemsState.asReadonly();\n",
                        "  readonly count = computed(() => this.itemsState().length);\n",
                        "\n",
                        "  add(item: {pascal}Item): void {{\n",
                        "    this.itemsState.update((current) => [...current, item]);\n",
                        "  }}\n",
                        "\n",
                        "  clear(): void {{\n",
                        "    this.itemsState.set([]);\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ describe, expect, it }} from 'vitest';\n",
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "\n",
                        "describe('{pascal}Service', () => {{\n",
                        "  it('manages signal items cleanly', () => {{\n",
                        "    const service = new {pascal}Service();\n",
                        "    service.add({{ id: '1', label: 'First' }});\n",
                        "    expect(service.count()).toBe(1);\n",
                        "    service.clear();\n",
                        "    expect(service.count()).toBe(0);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::AngularDirective => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.directive.ts")),
            content: format!(
                concat!(
                    "import {{ Directive, input, signal }} from '@angular/core';\n",
                    "\n",
                    "@Directive({{\n",
                    "  selector: '[dc{pascal}]',\n",
                    "  host: {{\n",
                    "    '[attr.data-dc-{kebab}]': 'active()',\n",
                    "    '(mouseenter)': 'active.set(true)',\n",
                    "    '(mouseleave)': 'active.set(false)',\n",
                    "  }},\n",
                    "}})\n",
                    "export class {pascal}Directive {{\n",
                    "  readonly dc{pascal} = input<string>('');\n",
                    "  readonly active = signal<boolean>(false);\n",
                    "}}\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::AngularPipe => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.pipe.ts")),
            content: format!(
                concat!(
                    "import {{ Pipe, PipeTransform }} from '@angular/core';\n",
                    "\n",
                    "@Pipe({{\n",
                    "  name: '{camel}',\n",
                    "}})\n",
                    "export class {pascal}Pipe implements PipeTransform {{\n",
                    "  transform(value: string | null | undefined): string {{\n",
                    "    return (value ?? '').trim();\n",
                    "  }}\n",
                    "}}\n",
                ),
                camel = camel,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::AngularGuard => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.guard.ts")),
            content: format!(
                concat!(
                    "import {{ CanActivateFn }} from '@angular/router';\n",
                    "\n",
                    "export const {camel}Guard: CanActivateFn = (_route, _state) => {{\n",
                    "  return true;\n",
                    "}};\n",
                ),
                camel = camel
            ),
        }],
        FrameworkGeneratorKind::NestModule => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.module.ts")),
            content: format!(
                concat!(
                    "import {{ Module }} from '@nestjs/common';\n",
                    "import {{ {pascal}Controller }} from './{kebab}.controller';\n",
                    "import {{ {pascal}Service }} from './{kebab}.service';\n",
                    "\n",
                    "@Module({{\n",
                    "  controllers: [{pascal}Controller],\n",
                    "  providers: [{pascal}Service],\n",
                    "  exports: [{pascal}Service],\n",
                    "}})\n",
                    "export class {pascal}Module {{}}\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::NestController => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.controller.ts")),
                content: format!(
                    concat!(
                        "import {{ Body, Controller, Get, Post }} from '@nestjs/common';\n",
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "import {{ Create{pascal}Dto }} from './create-{kebab}.dto';\n",
                        "\n",
                        "@Controller('{kebab}')\n",
                        "export class {pascal}Controller {{\n",
                        "  constructor(private readonly {camel}Service: {pascal}Service) {{}}\n",
                        "\n",
                        "  @Get()\n",
                        "  findAll() {{\n",
                        "    return this.{camel}Service.findAll();\n",
                        "  }}\n",
                        "\n",
                        "  @Post()\n",
                        "  create(@Body() dto: Create{pascal}Dto) {{\n",
                        "    return this.{camel}Service.create(dto);\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    camel = camel,
                    kebab = kebab,
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.controller.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ {pascal}Controller }} from './{kebab}.controller';\n",
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "\n",
                        "describe('{pascal}Controller', () => {{\n",
                        "  it('delegates findAll to service', () => {{\n",
                        "    const service = new {pascal}Service();\n",
                        "    const controller = new {pascal}Controller(service);\n",
                        "    expect(controller.findAll()).toEqual([]);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::NestService => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.ts")),
                content: format!(
                    concat!(
                        "import {{ Injectable }} from '@nestjs/common';\n",
                        "import {{ Create{pascal}Dto }} from './create-{kebab}.dto';\n",
                        "\n",
                        "export interface {pascal}Record {{\n",
                        "  readonly id: string;\n",
                        "  readonly name: string;\n",
                        "}}\n",
                        "\n",
                        "@Injectable()\n",
                        "export class {pascal}Service {{\n",
                        "  private readonly records: {pascal}Record[] = [];\n",
                        "\n",
                        "  findAll(): readonly {pascal}Record[] {{\n",
                        "    return this.records;\n",
                        "  }}\n",
                        "\n",
                        "  create(dto: Create{pascal}Dto): {pascal}Record {{\n",
                        "    const created: {pascal}Record = {{\n",
                        "      id: String(this.records.length + 1),\n",
                        "      name: dto.name,\n",
                        "    }};\n",
                        "    this.records.push(created);\n",
                        "    return created;\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "\n",
                        "describe('{pascal}Service', () => {{\n",
                        "  it('creates and lists records', () => {{\n",
                        "    const service = new {pascal}Service();\n",
                        "    service.create({{ name: 'Sample' }});\n",
                        "    expect(service.findAll()).toHaveLength(1);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::NestDto => vec![GeneratedFile {
            rel_path: join_rel(format!("create-{kebab}.dto.ts")),
            content: format!(
                concat!(
                    "export class Create{pascal}Dto {{\n",
                    "  readonly name!: string;\n",
                    "  readonly description?: string;\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::VueComponent => vec![GeneratedFile {
            rel_path: join_rel(format!("{pascal}.vue")),
            content: format!(
                concat!(
                    "<script setup lang=\"ts\">\n",
                    "import {{ computed, ref }} from 'vue';\n",
                    "\n",
                    "const props = withDefaults(\n",
                    "  defineProps<{{ title?: string }}>(),\n",
                    "  {{ title: '{pascal}' }},\n",
                    ");\n",
                    "\n",
                    "const emit = defineEmits<{{ (event: 'activated', count: number): void }}>();\n",
                    "\n",
                    "const count = ref(0);\n",
                    "const label = computed(() => `${{props.title}} (${{count.value}})`);\n",
                    "\n",
                    "function handleClick(): void {{\n",
                    "  count.value += 1;\n",
                    "  emit('activated', count.value);\n",
                    "}}\n",
                    "</script>\n",
                    "\n",
                    "<template>\n",
                    "  <section class=\"{kebab}\">\n",
                    "    <h2>{{{{ label }}}}</h2>\n",
                    "    <button type=\"button\" @click=\"handleClick\">Increment</button>\n",
                    "  </section>\n",
                    "</template>\n",
                    "\n",
                    "<style scoped>\n",
                    ".{kebab} {{\n",
                    "  display: flex;\n",
                    "  flex-direction: column;\n",
                    "  gap: 8px;\n",
                    "}}\n",
                    "</style>\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::VueComposable => vec![GeneratedFile {
            rel_path: join_rel(format!("use{pascal}.ts")),
            content: format!(
                concat!(
                    "import {{ computed, ref }} from 'vue';\n",
                    "\n",
                    "export function use{pascal}(initialValue = 0) {{\n",
                    "  const value = ref(initialValue);\n",
                    "  const isPositive = computed(() => value.value > 0);\n",
                    "\n",
                    "  function increment(): void {{\n",
                    "    value.value += 1;\n",
                    "  }}\n",
                    "\n",
                    "  function reset(): void {{\n",
                    "    value.value = initialValue;\n",
                    "  }}\n",
                    "\n",
                    "  return {{ value, isPositive, increment, reset }};\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::VuePiniaStore => vec![GeneratedFile {
            rel_path: join_rel(format!("{camel}.store.ts")),
            content: format!(
                concat!(
                    "import {{ defineStore }} from 'pinia';\n",
                    "import {{ computed, ref }} from 'vue';\n",
                    "\n",
                    "export const use{pascal}Store = defineStore('{kebab}', () => {{\n",
                    "  const items = ref<string[]>([]);\n",
                    "  const count = computed(() => items.value.length);\n",
                    "\n",
                    "  function add(item: string): void {{\n",
                    "    items.value = [...items.value, item];\n",
                    "  }}\n",
                    "\n",
                    "  function clear(): void {{\n",
                    "    items.value = [];\n",
                    "  }}\n",
                    "\n",
                    "  return {{ items, count, add, clear }};\n",
                    "}});\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::ReactComponent => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{pascal}.tsx")),
                content: format!(
                    concat!(
                        "import {{ useState }} from 'react';\n",
                        "\n",
                        "export interface {pascal}Props {{\n",
                        "  readonly title?: string;\n",
                        "  readonly onActivated?: (count: number) => void;\n",
                        "}}\n",
                        "\n",
                        "export function {pascal}({{ title = '{pascal}', onActivated }}: {pascal}Props) {{\n",
                        "  const [count, setCount] = useState(0);\n",
                        "\n",
                        "  const handleClick = () => {{\n",
                        "    const next = count + 1;\n",
                        "    setCount(next);\n",
                        "    onActivated?.(next);\n",
                        "  }};\n",
                        "\n",
                        "  return (\n",
                        "    <section aria-label={{title}}>\n",
                        "      <h2>{{title}}</h2>\n",
                        "      <button type=\"button\" onClick={{handleClick}}>\n",
                        "        Count: {{count}}\n",
                        "      </button>\n",
                        "    </section>\n",
                        "  );\n",
                        "}}\n",
                    ),
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{pascal}.test.tsx")),
                content: format!(
                    concat!(
                        "import {{ describe, expect, it }} from 'vitest';\n",
                        "import {{ {pascal} }} from './{pascal}';\n",
                        "\n",
                        "describe('{pascal}', () => {{\n",
                        "  it('exports a React function component', () => {{\n",
                        "    expect(typeof {pascal}).toBe('function');\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::ReactHook => vec![GeneratedFile {
            rel_path: join_rel(format!("use{pascal}.ts")),
            content: format!(
                concat!(
                    "import {{ useCallback, useState }} from 'react';\n",
                    "\n",
                    "export function use{pascal}(initialValue = 0) {{\n",
                    "  const [value, setValue] = useState(initialValue);\n",
                    "\n",
                    "  const increment = useCallback(() => {{\n",
                    "    setValue((prev) => prev + 1);\n",
                    "  }}, []);\n",
                    "\n",
                    "  const reset = useCallback(() => {{\n",
                    "    setValue(initialValue);\n",
                    "  }}, [initialValue]);\n",
                    "\n",
                    "  return {{ value, increment, reset }};\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::ReactContext => vec![GeneratedFile {
            rel_path: join_rel(format!("{pascal}Context.tsx")),
            content: format!(
                concat!(
                    "import {{ createContext, useContext, useMemo, useState, type ReactNode }} from 'react';\n",
                    "\n",
                    "export interface {pascal}ContextValue {{\n",
                    "  readonly value: string;\n",
                    "  readonly setValue: (next: string) => void;\n",
                    "}}\n",
                    "\n",
                    "const {pascal}Context = createContext<{pascal}ContextValue | null>(null);\n",
                    "\n",
                    "export function {pascal}Provider({{ children }}: {{ readonly children: ReactNode }}) {{\n",
                    "  const [value, setValue] = useState('');\n",
                    "  const contextValue = useMemo(() => ({{ value, setValue }}), [value]);\n",
                    "  return (\n",
                    "    <{pascal}Context.Provider value={{contextValue}}>\n",
                    "      {{children}}\n",
                    "    </{pascal}Context.Provider>\n",
                    "  );\n",
                    "}}\n",
                    "\n",
                    "export function use{pascal}Context(): {pascal}ContextValue {{\n",
                    "  const ctx = useContext({pascal}Context);\n",
                    "  if (!ctx) {{\n",
                    "    throw new Error('use{pascal}Context must be used inside {pascal}Provider');\n",
                    "  }}\n",
                    "  return ctx;\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
    };

    Ok(files)
}

/// Writes generated files atomically inside `workspace_root`, rejecting path traversal and existing files.
pub fn write_generated_files(
    workspace_root: &Path,
    files: &[GeneratedFile],
) -> DcResult<Vec<String>> {
    let mut written = Vec::with_capacity(files.len());
    for file in files {
        let rel = sanitize_rel_file_path(&file.rel_path)?;
        let full_path = resolve_confined_relative_path(workspace_root, &rel)?;
        if std::fs::symlink_metadata(&full_path).is_ok() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "Target file already exists",
                &full_path,
            ));
        }
        atomic_write_bytes(&full_path, file.content.as_bytes())?;
        written.push(full_path.to_string_lossy().into_owned());
    }
    Ok(written)
}

fn has_drive_prefix(raw: &str) -> bool {
    let b = raw.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn sanitize_target_dir(target_dir: &str) -> DcResult<String> {
    let trimmed = target_dir.trim();
    if trimmed.contains('\0')
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_drive_prefix(trimmed)
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target directory must be a relative workspace path without drive prefixes",
        ));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut parts = Vec::new();
    for segment in normalized.split('/') {
        let seg = segment.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || has_drive_prefix(seg) {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Target directory must not contain '..' traversal or drive segments",
            ));
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}

fn sanitize_rel_file_path(rel_path: &str) -> DcResult<PathBuf> {
    let trimmed = rel_path.trim();
    if trimmed.contains('\0')
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_drive_prefix(trimmed)
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Generated file path must be relative and must not contain drive prefixes",
        ));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut out = PathBuf::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." || has_drive_prefix(segment) {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Generated file path must not contain '..' or drive prefixes",
            ));
        }
        out.push(segment);
    }
    if out.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Generated file path cannot be empty",
        ));
    }
    Ok(out)
}

fn split_identifier_words(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut prev_was_lower = false;

    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && prev_was_lower && !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            current.push(ch.to_ascii_lowercase());
            prev_was_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
            prev_was_lower = false;
        }
    }
    if !current.is_empty() {
        words.push(current);
    }

    words
}

fn capitalize_word(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(word.len());
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

fn to_camel_case(words: &[String]) -> String {
    let mut out = String::new();
    for (idx, word) in words.iter().enumerate() {
        if idx == 0 {
            out.push_str(word);
        } else {
            out.push_str(&capitalize_word(word));
        }
    }
    out
}
