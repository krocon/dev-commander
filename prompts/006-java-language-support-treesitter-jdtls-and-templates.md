# Prompt 006: Java Language Support - Tree-sitter, Eclipse `jdtls` LSP, JDK/Maven/Gradle-Discovery & Templates

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P1 (Volle Sprachunterstuetzung fuer Java)
> **Abhaengigkeiten:** `001`, `002`, `003`
> **Groesse:** L
> **Betroffene Bereiche:** `Cargo.toml`, `crates/dc-editor-core`, `crates/dc-lsp`, `crates/dc-index`, `apps/ide/src-tauri/src/lsp_commands.rs`, `packages/super-editor`, `packages/ide-workbench`, `apps/ide`, `THIRD_PARTY_NOTICES.md`.

---

## 1. Ist-Zustand & konkrete Befunde (Code-Audit)

- `LanguageId` (`crates/dc-editor-core/src/highlight.rs:15-32`) enthaelt **kein** `Java`.
- `crates/dc-editor-core/src/treesitter.rs` und `crates/dc-index/src/ts_symbols.rs` enthalten keine `tree-sitter-java`-Grammatik.
- `LspServerKind` (`crates/dc-lsp`) kennt kein `Java` / Eclipse `jdtls`.
- Besonderheit gegenueber JS/TS/Python/Rust: Java-LSP (`jdtls`) benoetigt ein **JDK >= 17/21**, erkennt **Maven (`pom.xml`)** und **Gradle (`build.gradle`, `build.gradle.kts`)** Projektstrukturen, verlangt zwingend ein **pro Workspace isoliertes `-data <dir>`-Cache-Verzeichnis** (sonst schlagen parallele Instanzen oder Projektwechsel durch OSGi-Lockfiles fehl) und verwendet `jdt://`-URIs fuer dekompilierte JDK-/JAR-Bibliotheksquellen.

---

## 2. Ziel & Anforderungen

### A. Editor Core & Tree-sitter (`crates/dc-editor-core`, `crates/dc-index`)

1. **`LanguageId::Java` hinzufuegen:**
   - Dateiendungen: `.java`.
   - Lexikalischer Fallback-Highlighter (Java-Keywords inkl. `record`, `sealed`, `permits`, `var`, Annotations `@Override`, Text Blocks `"""..."""`, `/* */` & `/** */` Javadoc, `//`) fuer Dateien > `MAX_TREESITTER_BYTES`.
   - `tree-sitter-java` (MIT) in `Cargo.toml` + `crates/dc-editor-core/src/treesitter.rs` integrieren:
     - AST-Syntax-Highlighting, Code-Folding (Klassen, Interfaces, Records, Enums, Methoden, Import-Bloecke, Javadoc-Kommentare), Sticky Scroll, Structure Outline (`SymbolNode` inkl. Paket, Klassen, innere Klassen, Methoden, Konstruktoren, Felder), Smart Selection, Bracket-Colorization.
     - Javadoc-Tag-Completion (`@param`, `@return`, `@throws`, `@see`, `@deprecated`, `@since`) in `/** ... */`-Kommentaren analog zu `jsdoc.helper.ts`.
     - Statement Completion (`004` Erweiterung): `if (x > 0` -> `if (x > 0) {\n    |\n}`, `public void run(String name` -> `public void run(String name) {\n    |\n}`, `System.out.println(x` -> `System.out.println(x);`.
     - Expected-Type-Analyse (`004` Erweiterung): starke statische Deklarations- & Rueckgabetypen (`List<User> users = |`, `private final UserService service = |`, `return |` innerhalb von `User findById(...)`).
2. **Workspace-Indexer (`crates/dc-index`):**
   - `tree-sitter-java` in `crates/dc-index/src/ts_symbols.rs` fuer Packages, Klassen, Interfaces, Records, Enums, Methoden und `import`-Statements anbinden.
3. **Lizenz-Hygiene:** `tree-sitter-java` in `THIRD_PARTY_NOTICES.md` eintragen (`pnpm notices:check` gruen).

### B. Eclipse `jdtls` & JDK Discovery (`crates/dc-lsp` + `apps/ide/src-tauri`)

1. **`LspServerKind::Java` & `java_env.rs` (`crates/dc-lsp`):**
   - **JDK-Discovery (Cross-Platform via `#[cfg]`):**
     - Prueft `JAVA_HOME`, `PATH` (`java`), auf macOS `/usr/libexec/java_home` / `/Library/Java/JavaVirtualMachines`, SDKMAN (`~/.sdkman/candidates/java/current`), auf Windows `Program Files/Java` / `Eclipse Adoptium`.
     - Ermittelt Java-Major-Version sicher ohne Shell-Injection.
   - **`jdtls`-Discovery:**
     - Prueft `PATH` (`jdtls`), Homebrew (`/opt/homebrew/bin/jdtls`, `/usr/local/bin/jdtls`), `~/.local/share/jdtls/bin/jdtls`, optional konfigurierbaren Custom-Pfad aus Settings.
     - Erzeugt pro Workspace einen deterministischen, kollisionsfreien Data-Dir-Pfad unter dem OS-Cache-Verzeichnis (`<cache_dir>/dev-commander/jdtls/<sha256_prefix_of_workspace_root>`), uebergeben via `-data <dir>` (in Tests stets `tempfile::TempDir`).
   - **Workspace-Trust-Gate:**
     - Gradle-/Maven-Import fuehrt potentiell Build-Skripte aus -> `jdtls`-Auto-Start sowie `java.import.gradle.enabled` / `java.import.maven.enabled` werden strikt nur bei `workspace_trusted == true` gestartet (im Restricted Mode deutlicher Hinweis mit `Trust Folder`-Aktion).
   - **`workspace/configuration` & `initializationOptions` fuer `jdtls`:**
     - `java.completion.importOrder`: `["java", "javax", "org", "com", ""]`
     - `java.completion.guessMethodArguments`: `true`
     - `java.completion.favoriteStaticMembers`: `["org.junit.jupiter.api.Assertions.*", "java.util.Objects.requireNonNull"]`
     - `java.autobuild.enabled`: `true`, `java.import.maven.enabled`: `true`, `java.import.gradle.enabled`: `true`
     - `java.signatureHelp.enabled`: `true`, `java.inlayHints.parameterNames.enabled`: `"all"`.
   - **Read-Only `jdt://`-Quellen-Support:**
     - Optionaler Request `java/classFileContents` fuer `Go to Definition` in JDK-/JAR-Klassen (wird als schreibgeschuetzter virtueller Editor-Tab geoeffnet, niemals lokal auf Platte geschrieben).
   - `install_hint()`: `"brew install jdtls  # or download Eclipse JDT Language Server"`.
2. **Tauri IPC & Frontend-Verdrahtung:**
   - `LspServerKind::Java` in `lsp_commands.rs`, `lsp.models.ts`, `lsp.service.ts`, `tauri-domain-backends.ts`, `ide-workbench.controller.ts`, `EDITOR_LANGUAGE_OPTIONS` (`java`) und `java`-Datei-Icon.

### C. Java Postfix & Live Templates

1. **Postfix Templates (`crates/dc-editor-core/src/postfix.rs` + Frontend):**
   - `.sout` -> `System.out.println(expr);`
   - `.souf` -> `System.out.printf("${1:%s}%n", expr);$0`
   - `.serr` -> `System.err.println(expr);`
   - `.if` -> `if (expr) {\n    $0\n}`
   - `.else` -> `if (!expr) {\n    $0\n}`
   - `.not` -> `!expr`
   - `.null` -> `if (expr == null) {\n    $0\n}`
   - `.nn` -> `if (expr != null) {\n    $0\n}`
   - `.for` -> `for (${1:var} ${2:item} : expr) {\n    $0\n}`
   - `.fori` -> `for (int ${1:i} = 0; $1 < expr.size(); $1++) {\n    $0\n}`
   - `.forr` -> `for (int ${1:i} = expr.size() - 1; $1 >= 0; $1--) {\n    $0\n}`
   - `.var` -> `var ${1:value} = expr;$0`
   - `.field` -> `this.${1:field} = expr;$0`
   - `.return` -> `return expr;`
   - `.try` -> `try {\n    expr\n} catch (${1:Exception} ${2:e}) {\n    $0\n}`
   - `.cast` -> `((${1:Type}) expr)$0`
   - `.inst` -> `if (expr instanceof ${1:Type} ${2:value}) {\n    $0\n}`
   - `.opt` -> `Optional.ofNullable(expr)`
   - `.synchronized` -> `synchronized (expr) {\n    $0\n}`
2. **Live Templates:** `psvm`, `sout`, `fori`, `iter`, `record`, `jtest` (`@Test void $1() { $0 }`), `logger`.

---

## 3. Verifikation & Akzeptanzkriterien

- **Rust Unit-Tests:**
  - `tree-sitter-java` Highlighting, Folding, Outline, Smart Selection, Statement Completion, Expected-Type-Analyse.
  - `java_env`: deterministische JDK- und `jdtls`-Discovery, isolierte `-data`-Pfadgenerierung pro Workspace, striktes Workspace-Trust-Gate.
  - `dc-lsp`: Mock-LSP-Test fuer `Java` inkl. `workspace/configuration`, Auto-Import-`additionalTextEdits` (`import java.util.List;`), Parameter-Snippets & `jdt://`-URI-Handling.
  - Java Postfix Templates (alle 19 Trigger).
- **Frontend Unit-Tests (Vitest):**
  - `.java`-Datei oeffnen -> `LanguageId = 'java'`, LSP-Mapping `'java'`, Javadoc-`@param`-Completion, Java Postfix & Live Templates inkl. Tabstops.
- **Gesamt-Gate:** `pnpm check` & `pnpm notices:check` & `pnpm icons:check` gruen.
- **Doku:** `docs/architecture.md` und `prompts/README.md` aktualisieren.
