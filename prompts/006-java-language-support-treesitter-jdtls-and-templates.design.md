# Design Note 006: Java Language Support (Tree-sitter, Eclipse jdtls LSP, JDK/Build-Tool Discovery & Templates)

## 1. Overview

This design note specifies full first-class Java language support across Dev Commander's Rust engines (`dc-editor-core`, `dc-index`, `dc-lsp`), Tauri IPC layer (`apps/ide/src-tauri`), and Angular 22 frontend (`@dev-commander/ui-kit`, `@dev-commander/super-editor`, `@dev-commander/ide-workbench`, `apps/ide`).

## 2. Language, Syntax, AST, Folding & Indent (`crates/dc-editor-core`)

1. **`LanguageId::Java`**:
   - Added to `crates/dc-editor-core/src/highlight.rs` (`serde(rename_all = "camelCase")` -> `"java"`).
   - Recognized from `.java` file extension (`from_extension` / `from_path`).
   - Comment style (`crates/dc-editor-core/src/extras.rs`): line `//`, block `/* */`.
   - Default indent (`crates/dc-editor-core/src/session.rs`): 4 spaces (`IndentStyle { use_tabs: false, size: 4 }`) when opening or switching to a `.java` file (matching standard Java formatting conventions).
2. **Lexical Fallback Highlighter (`highlight.rs`)**:
   - Handles Java 21 keywords (`record`, `sealed`, `non-sealed`, `permits`, `var`, `yield`, `when`, `class`, `interface`, `enum`, `extends`, `implements`, `package`, `import`, `public`, `private`, `protected`, `static`, `final`, `abstract`, `synchronized`, `volatile`, `transient`, `native`, `strictfp`, `default`, `switch`, `case`, `try`, `catch`, `finally`, `throw`, `throws`, `new`, `instanceof`, `this`, `super`, `return`, `if`, `else`, `for`, `while`, `do`, `break`, `continue`, `assert`, `void`, `true`, `false`, `null`).
   - Highlights Java primitive & core built-in types (`boolean`, `byte`, `short`, `int`, `long`, `char`, `float`, `double`, `String`, `Object`, `List`, `Map`, `Set`, `Optional`, `Stream`, etc.), annotations (`@Override`, `@Test`, etc.), character literals, string literals, multiline Java 15+ text blocks (`"""..."""` via `LexState::TextBlock`), `//` line comments, and `/* ... */` / `/** ... */` Javadoc block comments.
3. **Tree-sitter Grammar (`tree-sitter-java = "0.23"`, MIT)**:
   - Added to workspace `Cargo.toml`, `crates/dc-editor-core/Cargo.toml`, `crates/dc-index/Cargo.toml`, and `THIRD_PARTY_NOTICES.md`.
   - `ts_language_for(LanguageId::Java)` returns `Some(tree_sitter_java::LANGUAGE.into())`.
   - Syntax highlighting (`classify_ts_highlight_node`): covers `line_comment`, `block_comment`, `string_literal`, `multiline_string_fragment`, `string_fragment`, `character_literal`, numeric literals (`decimal_integer_literal`, `hex_integer_literal`, `binary_integer_literal`, `octal_integer_literal`, `decimal_floating_point_literal`, `hex_floating_point_literal`), `null_literal`, `true`/`false`, `type_identifier`, `integral_type`, `floating_point_type`, `boolean_type`, `void_type`, annotations (`marker_annotation`, `annotation`), method/constructor declarations and `method_invocation` names as `TokenKind::Function`, field access as `TokenKind::Property`, and Java 21 contextual/reserved keywords (`record`, `sealed`, `permits`, `var`, etc.).
   - AST projection (`project_java_children` / `project_java_node`): projects `package_declaration` (`Module`), consecutive `import_declaration` groups (`ImportGroup`), `class_declaration` (`Class`), `interface_declaration` (`Interface`), `enum_declaration` (`Enum`), `record_declaration` (`Struct` / `Class`), `annotation_type_declaration` (`Interface`), `method_declaration` & `constructor_declaration` (`Method`), `field_declaration` & `constant_declaration` (`Property` / `Constant`), and nested control-flow / `block` / `switch_expression` blocks (`Block`).
   - Code folding (`folding.rs`): supports Java AST folds (classes, interfaces, enums, records, methods, constructors, blocks, switch expressions), consecutive `import ` groups, and multi-line Javadoc / block comments.
   - Smart selection (`ts_selection_ancestors`), Sticky Scroll (`compute_sticky_lines`), and Bracket Colorization (`ts_compute_bracket_color_spans`) work automatically over the `tree-sitter-java` CST (skipping text blocks and comments).

## 3. Workspace Symbol Indexing (`crates/dc-index`)

- `detect_language` maps `.java` -> `"java"`.
- `crates/dc-index/src/ts_symbols.rs` adds `tree-sitter-java` parsing for `"java"`, extracting:
  - `package_declaration` (`kind = "package"`)
  - `class_declaration` (`kind = "class"`)
  - `interface_declaration` (`kind = "interface"`)
  - `enum_declaration` (`kind = "enum"`)
  - `record_declaration` (`kind = "record"`)
  - `annotation_type_declaration` (`kind = "annotation"`)
  - `method_declaration` (`kind = "method"`, with enclosing type container)
  - `constructor_declaration` (`kind = "constructor"`, with enclosing type container)
  - `field_declaration` / `constant_declaration` (`kind = "field"` / `"const"`, with enclosing type container)
- `extract_imports` in `crates/dc-index/src/parser.rs` extracts Java `import` and `import static` edges.

## 4. Eclipse `jdtls` LSP, JDK Discovery & Workspace Trust (`crates/dc-lsp`)

1. **`LspServerKind::Java`**:
   - Display name: `"Eclipse JDT Language Server (jdtls)"`, short label: `"Java"`, install hint: `"brew install jdtls  # or download Eclipse JDT Language Server (requires JDK 17+)"`.
   - Language ID mapping: `"java"` -> `LspServerKind::Java`; file extension `.java` -> `LspServerKind::Java`.
2. **`crates/dc-lsp/src/java_env.rs`**:
   - Cross-platform JDK discovery (`#[cfg]` isolated): inspects `JAVA_HOME`, SDKMAN (`~/.sdkman/candidates/java/current`), macOS (`/Library/Java/JavaVirtualMachines/*/Contents/Home`), Linux (`/usr/lib/jvm/*`), Windows (`Program Files/Java/*`, `Program Files/Eclipse Adoptium/*`), and `PATH` (`java`).
   - Safely parses Java major version from `java -version` output (handling both legacy `1.8.x` and modern `17.x`/`21.x` version strings) without shell invocation; validates `major >= 17`.
   - Discovers `jdtls`: checks `PATH` (`jdtls`), Homebrew (`/opt/homebrew/bin/jdtls`, `/usr/local/bin/jdtls`), `~/.local/share/jdtls/bin/jdtls`, or Equinox launcher JAR (`org.eclipse.equinox.launcher_*.jar`) launched via `java -jar ...`.
   - Detects build system (`Maven` via `pom.xml`, `Gradle` via `build.gradle`/`build.gradle.kts`/`settings.gradle`/`settings.gradle.kts`, or `Unmanaged`) without executing `mvnw`/`gradlew`.
   - Computes isolated per-workspace `-data <cache_dir>/dev-commander/jdtls/<sha256_prefix>` directory using `sha2::Sha256` (16 hex chars) so concurrent or switching Java workspaces never collide on Eclipse OSGi lock files.
   - Provides `clean_java_workspace_cache(workspace_root, cache_base_override)` with confinement checks so only the computed workspace `-data` directory can be removed.
3. **Workspace Trust Gate**:
   - In untrusted workspaces (`workspace_trusted == false`), `jdtls` never enables Maven or Gradle imports (`java.import.maven.enabled: false`, `java.import.gradle.enabled: false`, `java.autobuild.enabled: false`) and never executes `mvnw`/`gradlew`.
   - `LspClient` tracks `workspace_trusted: bool` so both `initialize` (`initializationOptions.settings`) and server-initiated `workspace/configuration` requests enforce the exact trust policy dynamically.
4. **`workspace/configuration` & `java/classFileContents`**:
   - Handles `java.*` configuration sections (`""`, `"java"`, `"java.autobuild"`, `"java.completion"`, `"java.import"`, `"java.import.maven"`, `"java.import.gradle"`, `"java.signatureHelp"`, `"java.inlayHints"`, `"java.inlayHints.parameterNames"`, `"java.sources"`).
   - Adds `LspClient::request_java_classfile_contents(uri: &str)` sending `java/classFileContents` for `jdt://` URIs (strictly validating the `jdt://` scheme and returning read-only decompiled source text without ever writing to disk).
5. **Tauri IPC (`apps/ide/src-tauri/src/lsp_commands.rs` & `lib.rs`)**:
   - Registers `lsp_detect_java_env`, `lsp_clean_java_workspace_cache`, and `lsp_java_classfile_contents` in `apps/ide/src-tauri/src/lib.rs`.
   - Wired exclusively in `TauriLspBackend` (`apps/ide/src/app/core/backend/tauri-domain-backends.ts`) and `LspService` (`packages/ide-workbench/src/lsp/lsp.service.ts`) so standalone apps remain unaffected and `pnpm ipc:check` passes with 0 dead/missing commands.

## 5. Java Postfix Templates, Live Templates, Javadoc & UI

1. **Postfix Templates (Rust `crates/dc-editor-core/src/postfix.rs` + TypeScript `packages/super-editor/src/editor-intelligence.models.ts` + `editor-hit-test.ts`)**:
   - Full support for Java postfix templates with `$1`/`$0` snippet bodies: `.sout`, `.soutv`, `.souf`, `.serr`, `.var`, `.field`, `.if`, `.else`, `.not`, `.null`, `.nn`, `.for`, `.fori`, `.forr`, `.return`, `.try`, `.opt`, `.cast`, `.inst`, `.synchronized`, `.switch`, `.lambda`.
   - Tree-sitter AST postfix expression extraction updated with Java expression node kinds (`method_invocation`, `field_access`, `array_access`, `object_creation_expression`, `cast_expression`, `parenthesized_expression`, `string_literal`, `character_literal`, etc.).
2. **Live Templates (`packages/super-editor/src/editor-intelligence.models.ts` & `live-templates.registry.ts`)**:
   - Built-in Java templates: `psvm`, `sout`, `soutv`, `fori`, `iter`, `rec`, `record`, `junit`, `jtest`, `logger`.
   - `DefaultEditorIntelligenceProvider` also supplies Java keyword and core JDK stdlib completion fallbacks when LSP is inactive.
3. **Javadoc Support (`packages/super-editor/src/jsdoc.helper.ts`)**:
   - Extends `isJsDocLanguage` / Javadoc tag completion so `/** ... */` in `java` offers `@param`, `@return`, `@throws`, `@see`, `@deprecated`, `@since`, `@author`, `@link`, and `@code`.
4. **Icons & Language Pickers**:
   - Adds a crisp `java` SVG icon in `packages/ui-kit/src/icons/icon-registry.ts` and maps `.java` files in `resolveFileIcon()` to `{ icon: 'java', tone: 'danger', variant: 'java' }` (plus `pom.xml` / `build.gradle` / `build.gradle.kts` package icons).
   - Adds `'java'` to `LanguageId`, `EDITOR_LANGUAGE_OPTIONS`, `LANGUAGE_DISPLAY_LABELS`, `mapLanguageToLspId`, `LspServerKind`, `shortLspLabel`, `detectLanguageFromPath`, `highlightLineInMemory`, and client-side outline/folding fallbacks.

## 6. Verification Strategy

- Rust unit tests:
  - `dc-editor-core`: Java extension detection, lexical & Tree-sitter highlighting (including Java 21 `record`/`sealed`/`permits`/`var`, annotations, generics, text blocks), folding (classes, interfaces, enums, records, methods, constructors, blocks, switch expressions, imports, Javadoc), outline, 4-space default indent, and all Java postfix templates.
  - `dc-index`: Java `package`, `class`, `interface`, `enum`, `record`, `@interface`, methods, constructors, fields, and `import` indexing.
  - `dc-lsp`: `java_env` JDK/jdtls/Maven/Gradle discovery in `tempfile::TempDir`, SHA-256 `-data` isolation & cache cleanup, Workspace Trust gate, `workspace/configuration` for `java.*`, and mock `jdtls` server test including `java/classFileContents` for `jdt://` URIs and auto-import completion.
- Vitest unit tests (`apps/ide/src/app/java-language-support.spec.ts`):
  - `.java` language detection, `java` icon resolution, Javadoc tag completions, Java postfix & live templates with snippet tabstops, `DefaultEditorIntelligenceProvider` Java keywords/stdlib fallback, and `LspService` / `TauriLspBackend` IPC contracts (`lsp_detect_java_env`, `lsp_clean_java_workspace_cache`, `lsp_java_classfile_contents`).
- Full workspace gate: `pnpm format && cargo fmt --all && pnpm check`.
