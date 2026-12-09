# Design-Notiz Prompt 025: Test-Runner fuer Python/Java/Go und Test-Schleife fuer Agenten

> **Prompt:** `prompts/025-test-runner-python-java-go-und-agenten-testschleife.md`
> **Abhaengigkeiten (verifiziert in `prompts/done/`):** `012` (Agent-Loop v2), `020` (DAP-Adapter-Registry & Null-Konfig-Debugging), ausserdem Nutzung der venv-/Buildtool-Erkennung aus `005`/`006`, IDE-MCP-Server aus `014`, Agent-Sessions-Tests-Gate aus `015`, Sprachpakete aus `019` und `dc-arch` Impact-Analyse.
> **Datum:** 2026-12-09

---

## 1. Verifizierter Ist-Zustand im Code

Direkt im Code geprueft am 2026-12-09 (Commit `b7fb7c2`):

1. **`crates/dc-test`:**
   - `TestFramework` (`crates/dc-test/src/models.rs:9-16`) kennt exakt 6 Runner: `Vitest`, `Jest`, `Playwright`, `Node`, `Cargo`, `Nextest`.
   - `CoverageFormat` (`crates/dc-test/src/models.rs:457-461`) kennt 3 Formate: `Lcov`, `IstanbulJson`, `LlvmCovJson`.
   - Kein `pytest`, kein `unittest`, kein JUnit 5 (Maven/Gradle), kein `go test`, kein `dotnet test`, kein `phpunit`; keine daten-/trait-getriebene Runner-Registry fuer Sprachpakete (`019`).
   - Altdateien `discovery.rs` (1800), `lib.rs` (1742), `live.rs` (1399), `parsers.rs` (1752), `runner.rs` (1158) stehen in `scripts/file-size-allowlist.json` mit exakten Zeilen-Caps -> neue Logik wird konsequent in modulare neue Dateien (`<= 1.000` Zeilen) ausgelagert.
2. **Python-venv & Java-Buildtool (`005`, `006`):**
   - `crates/dc-lsp/src/python_env.rs` (`detect_python_environment`) erkennt bereits `.venv`/`venv`/`.env`/`env`, uv/Poetry/PDM/Conda/pyenv/System-PATH mit strenger `workspace_trusted`-Sperre.
   - `crates/dc-lsp/src/java_env.rs` (`detect_java_build_tool`) erkennt `pom.xml` und Gradle-Dateien rein passiv ohne Wrapper-Ausfuehrung.
3. **Debugger (`020`, `crates/dc-debug`):**
   - `crates/dc-debug/data/adapters.json` registriert bereits `vscode-js-debug`, `debugpy`, `codelldb`, `lldb-dap`, `delve`, `java-debug`.
   - `crates/dc-debug/src/launch.rs:913-1050` (`build_zero_config_test_launch`) unterstuetzt Cargo, pytest (noch ohne `.venv`-Aufloesung und ohne `unittest`), Go (noch ohne Subtest-/Benchmark-Syntax), Vitest/Jest, aber noch kein JUnit 5 (Maven/Gradle), `unittest`, `playwright`, `node`, `dotnet`, `phpunit`.
4. **Test-Explorer & Editor-Gutter (`packages/ide-workbench/src/testing/`, `packages/super-editor/`):**
   - `TestRunnerService.runNode()` (`testing.service.ts:1314-1328`) uebergibt kein `testNamePattern` an den Runner -> echte Einzeltest-Ausfuehrung ueber CLI-Filter fehlte. `runFailed()` uebergibt keine `targetFiles`.
   - `editor-primary-pane.component.ts:179-189` rendert im Editor-Gutter bisher nur einen Debug-Button (keinen Gutter-Play-Button und keinen Test-Status-Indikator); `detectRunnableTestName` (`editor-render.helper.ts:256-280`) kennt noch kein Java `@Test`, Go `Benchmark*`, C# `[Fact]`/`[Test]` oder PHP `test*`.
   - `activeEditorCoverageLines` (`workbench-computed.service.ts:472-479`) nutzt exaktes `Map.get(filePath)` ohne Relativ-/Absolutpfad-Normalisierung.
5. **Agenten-Testschleife (`dc-ai`, `dc-mcp`, `dc-arch`, `apps/ide/src-tauri`):**
   - `ai_commands.rs:435-557` (`IdeAgentToolHost::run_tests`): kennt nur 6 Frameworks, haengt bis zu 120 Zeilen roher Konsolenausgabe (`output_tail`) an und liefert weder Expected/Actual-Diff noch gekuerzte Stacktraces noch `affected`-Ausfuehrung.
   - `mcp_commands.rs:1285-1384` (`tool_run_tests` / `ide_run_tests`): kennt nur 6 Frameworks, liefert nur `{ name, file, message }` ohne `line`, `diff`, `stackTrace` und ohne `affected`-Unterstuetzung.
   - `session_commands.rs:2258-2389` (`run_dc_test_gate`): dupliziert Streaming-Logik mit 400 Zeilen roher Ausgabe statt die gemeinsame strukturierte Schnittstelle zu nutzen.
   - `crates/dc-arch/src/extractor.rs:296` & `algorithms.rs:836`: `extract_file_import_graph` und `is_test_path` beruecksichtigen bisher nur TS/JS/Rust (noch kein Python, Java, Go, C#, PHP).

---

## 2. Architekturentscheidungen (E1-E12)

### E1. Erweiterte `TestFramework`- und `CoverageFormat`-Enums
- `TestFramework` (`crates/dc-test/src/models.rs`): zusaetzlich zu `Vitest`, `Jest`, `Playwright`, `Node`, `Cargo`, `Nextest`:
  - `Pytest` (`pytest`)
  - `Unittest` (`unittest`)
  - `JunitMaven` (`junitMaven`)
  - `JunitGradle` (`junitGradle`)
  - `GoTest` (`goTest`)
  - `Dotnet` (`dotnet`)
  - `Phpunit` (`phpunit`)
- Zentrale `TestFramework::from_hint(&str)`-Methode ersetzt alle verstreuten `match`-Bloecke in `ai_commands.rs`, `mcp_commands.rs` und `runner.rs`.
- `CoverageFormat` (`crates/dc-test/src/models.rs`): zusaetzlich zu `Lcov`, `IstanbulJson`, `LlvmCovJson`:
  - `CoveragePyJson` (`coveragePyJson`)
  - `CoberturaXml` (`coberturaXml`)
  - `JacocoXml` (`jacocoXml`)
  - `GoCoverProfile` (`goCoverProfile`)

### E2. Daten- und Trait-basierte Runner-Registry (`crates/dc-test/src/registry.rs`)
- `TestRunnerDescriptor` (serialisierbar + `ts-rs::TS`): beschreibt einen Runner vollstaendig als Daten (ID, Anzeigename, Sprache, optionales `TestFramework`, Konfigurationsmarker, Dateimuster, Faehigkeiten `supportsWatch`/`supportsCoverage`/`supportsDebug`/`supportsSingleTest`/`supportsFailedOnly`, zugehoerige `020`-`debugAdapterId`, Ausgabeformat, Coverage-Formate, Quelle `builtIn`/`languagePack`, optionale deklarative Befehls-Templates).
- `TestRunnerAdapter`-Trait (`Send + Sync`): einheitliche Schnittstelle fuer eingebaute Runner und `DeclarativeTestRunnerAdapter` (aus reinen `TestRunnerDescriptor`-Daten, ohne Rust-Neukompilierung).
- `global_test_runner_registry()` haelt alle 13 eingebauten Runner plus alle aus aktiven `019`-Sprachpaketen (`LanguagePackManifest.test_runners` in `crates/dc-editor-core/src/language_pack.rs`) synchronisierten Runner.
- In `apps/ide/src-tauri/src/{lib.rs,language_pack_commands.rs}` werden Sprachpaket-Runner bei Start sowie bei Install/Enable/Disable/Uninstall automatisch mit `dc_test::global_test_runner_registry()` synchronisiert.

### E3. Python: `pytest` (mit `005`-venv & `--collect-only`) und `unittest` als Fallback
- **Interpreter-Aufloesung:** `dc-test` nutzt `dc_lsp::python_env::detect_python_environment(workspace_root, None, workspace_trusted)` direkt (kein duplizierter venv-Code). Bei `workspace_trusted == false` werden workspace-lokale `.venv`-Binaries niemals ausgefuehrt.
- **Discovery:**
  - Statischer Python-Parser (`crates/dc-test/src/discovery_ext.rs`): erkennt `def test_*`, `async def test_*`, `class Test*`, `unittest.TestCase`-Subklassen, `@pytest.mark.parametrize`, `@pytest.mark.skip` / `@unittest.skip` mit exakten 1-basierten Zeilennummern (Kommentare/Docstrings sicher uebersprungen).
  - Live-Discovery (`pytest --collect-only -q`): ausschliesslich wenn `workspace_trusted == true`; ruft `<python> -m pytest --collect-only -q` mit 15s Timeout und `PYTHONDONTWRITEBYTECODE=1` direkt (ohne Shell) auf, parst Node-IDs (`file.py::Class::test[param]`) und vereint sie mit statischen Zeilennummern. Bei fehlendem `pytest` sauberer Fallback auf statische Discovery bzw. `unittest`.
- **Ausfuehrung & Parsing:**
  - `pytest`: `<python> -m pytest -v --tb=short --junitxml=<temp-report.xml>` (Report-Datei liegt in `std::env::temp_dir()/dc-test-reports/<run_id>.xml`, verschmutzt niemals das Repo). Einzeltest ueber exakte Node-ID oder `-k <pattern>`, `FailedOnly` ueber gesammelte Node-IDs oder `--lf`, Coverage ueber `--cov=. --cov-report=json:<temp-cov.json>`.
  - `unittest`: `<python> -m unittest discover -v` bzw. gezielte Modul-/Klassen-/Methoden-Ziele; mit Coverage `<python> -m coverage run -m unittest ...` + `coverage json`.
  - Maschinenlesbares Parsing: JUnit XML (`parse_junit_xml`) als Primaerformat, Verbose-Textparser als Fallback; Python-Traceback-Parser (`File "...", line N, in fn` + pytest `file.py:N:`) und Assertion-Diff-Extraktor (`assert actual == expected`, `AssertionError: a != b`, `E assert ...`).

### E4. Java: JUnit 5 ueber Maven Surefire (`JunitMaven`) & Gradle (`JunitGradle`)
- **Erkennung:** `pom.xml` -> `JunitMaven`, `build.gradle(.kts)` / `settings.gradle(.kts)` -> `JunitGradle`. Wrapper (`./mvnw`, `./gradlew`) werden nur in vertrauenswuerdigen Workspaces ausgefuehrt; sonst System-`mvn`/`gradle`.
- **Discovery:** Statischer Java-Testparser erkennt `package`, Klassen, `@Nested`-Klassen sowie `@Test`, `@ParameterizedTest`, `@RepeatedTest`, `@TestFactory`, `@TestTemplate`, `@Disabled`, `@DisplayName` mit exakten 1-basierten Zeilennummern (`junit:<fqcn>#<method>`).
- **Einzeltest- & Failed-Only-Filter:**
  - Maven Surefire: `mvn test --batch-mode -DfailIfNoTests=false -Dtest=<Class>#<method>` (bei `FailedOnly`: kommagetrennte `ClassA#m1+m2,ClassB#m3`); Coverage fuegt `jacoco:report` an.
  - Gradle: `gradle test --console=plain --rerun-tasks --tests <fqcn>.<method>` (bei `FailedOnly`: mehrere `--tests`-Argumente); Watch unterstuetzt `--continuous`; Coverage fuegt `jacocoTestReport` an.
- **Ergebnis-Parsing:** Liest erzeugte/aktualisierte `TEST-*.xml` aus `target/surefire-reports/`, `target/failsafe-reports/` bzw. `build/test-results/test/` (auch Multi-Modul) ueber den gemeinsamen JUnit-XML-Parser; extrahiert JUnit-5-/AssertJ-/Hamcrest-Expected/Actual-Diffs und Java-Stackframes mit Aufloesung auf `src/test/java/...` / `src/main/java/...`.

### E5. Go: `go test -json` inkl. Subtests, Benchmarks & `-coverprofile`
- **Discovery:** Statischer Go-Testparser (`*_test.go`) erkennt `func Test*`, `func Benchmark*` (Tag `benchmark`), `func Fuzz*` (Tag `fuzz`), `func Example*` sowie statische Subtests `t.Run("...", ...)` / `b.Run("...", ...)` hierarchisch mit exakten Zeilennummern (`go:<pkg_rel>:<Test>[/<Sub>]`).
- **Ausfuehrung:** `go test -json -count=1` (Paket-Filter `./<dir>` oder `./...`), Einzeltest/Subtest ueber `-run ^TestParent$/^Sub$`, Benchmark ueber `-bench ^BenchmarkX$ -run ^$ -benchmem`, `FailedOnly` ueber `-run ^(TestA|TestB)$`, Coverage ueber `-coverprofile=<temp-cover.out>`.
- **Streaming & Parsing:** Live-NDJSON-Parser (`parse_go_test_json_line` + `parse_go_test_json_output`) fuer `run`/`output`/`pass`/`fail`/`skip`/`bench`, Subtest-Hierarchie, Build-Fehler, `file_test.go:line:` Stackframes und `got X, want Y` / `expected ... actual ...` Diffs.

### E6. Optionale Runner: `.NET` (`dotnet test`) & `PHPUnit`
- Beide nutzen exakt dieselbe `TestRunnerAdapter`- & Registry-Architektur:
  - `Dotnet`: erkennt `*.csproj`/`*.fsproj`/`*.sln`, entdeckt `[Fact]`/`[Theory]`/`[Test]`/`[TestMethod]`, startet `dotnet test --logger trx;LogFileName=<temp.trx>` (Filter `--filter FullyQualifiedName~...`, Watch `dotnet watch test`, Coverage `--collect:"XPlat Code Coverage"`), parst TRX-XML + C#-Stackframes + xUnit/NUnit-Diffs.
  - `Phpunit`: erkennt `phpunit.xml(.dist)` / `composer.json` (`phpunit/phpunit`), entdeckt `class *Test` / `function test*` / `#[Test]`, startet `./vendor/bin/phpunit` (wenn trusted) oder `phpunit` mit `--log-junit <temp.xml>` und `--filter`, parst JUnit-XML + PHP-Stackframes + Expected/Actual-Diffs.

### E7. Coverage-Pipeline (`coverage.py`, JaCoCo, Go `coverprofile`, Cobertura)
- `crates/dc-test/src/coverage_ext.rs` parst:
  1. `coverage.py` JSON (`coverage json` / `coverage.json`) -> Zeilen, Branches (`executed_branches`/`missing_branches`), Summary.
  2. Cobertura XML (`coverage.xml`, `.NET` Coverlet, PHPUnit) -> Zeilen (`hits`), Branch-Condition-Coverage (`condition-coverage="50% (1/2)"`), Methoden.
  3. JaCoCo XML (`jacoco.xml`, `jacocoTestReport.xml`) -> `<sourcefile>` `<line nr mi ci mb cb/>` + `<counter type="METHOD"/>`, Pfadaufloesung ueber `<package name="..."/>` auf `src/main/java/...` / `src/test/java/...`.
  4. Go `coverprofile` (`mode: set|count|atomic`) -> Block-Bereiche `startLine..=endLine` mit Hit-Counts und `go.mod`-Modulpfad-Strip zu Workspace-Relativpfaden.
- `parse_coverage_auto` und `discover_workspace_coverage` erkennen alle 7 Formate automatisch.
- Im Frontend normalisiert `TestRunnerService.gutterCoverageForFile(path)` absolute und relative Pfade, sodass Coverage-Gutter und GuiExpert-Table-Coverage-Grid fuer alle Sprachen einheitlich funktionieren.

### E8. Einheitliche Funktionen im Editor-Gutter & Test-Explorer + "Debug Test" (`020`)
- **Editor-Gutter:** `SuperEditorComponent` erhaelt `[testMarkers]="wb.activeEditorTestMarkers()"` (abgeleitet aus `TestRunnerService.testNodesForFile` ohne zusaetzlichen IPC pro Taste!) und `(runTest)="wb.runTestFromEditor($event)"`. Jede Testzeile zeigt einen zugaenglichen Play-/Status-Button (`test-pass`/`test-fail`/`test-skip`/`spinner`/`play` mit `aria-label` + Status-Icon, nicht nur Farbe) UND den Debug-Button (`debug`).
- **Test-Explorer:**
  - `runNode` setzt nun `testNamePattern` + `testIds` + `targetFiles`; `runFailed` gruppiert fehlgeschlagene Tests pro Framework inkl. `targetFiles` + `testIds`.
  - Toolbar ergaenzt "Run with Coverage" und Runner-Watch-Toggle (gesteuert ueber `TestRunnerDescriptor.supportsWatch`, ehrlich deaktiviert mit Hinweis wenn der Runner kein natives Watch unterstuetzt).
  - Failure Inspector bietet "Open Expected vs Actual Diff", klickbare Stacktrace-Spruenge (mit Workspace-Relativpfad-Aufloesung in `onTestOpenLocation`), "Go to Test" und "Fix with Agent".
- **"Debug Test" (`020`):** `crates/dc-debug/src/launch.rs::build_zero_config_test_launch` wird ergaenzt um:
  - Python `pytest` (inkl. `.venv`-Interpreter-Aufloesung ueber `python_env` bei trusted Workspace) & `unittest` (`module: "unittest"`) -> `debugpy`.
  - Java `junitMaven` / `junitGradle` -> `type: "java"` (`java-debug`, `testClass`, `testMethod`, `buildTool`).
  - Go `goTest` -> `delve` (`type: "go"`, `mode: "test"`, Subtest-Regex `^TestParent$/^Sub$` und Benchmark `-test.bench`).
  - `playwright`, `node`, `dotnet`, `phpunit` sauber abgebildet.
  - `WorkbenchRunDebugService.onDebugTestNode` uebergibt `node.fullName` (bei Suites/Tests) und `node.framework`.

### E9. Einheitliche Strukturierte Agenten-Testschleife (`crates/dc-test/src/structured.rs`)
- Ein einziger strukturierter Ergebnis-Typ `StructuredTestRunReport` (inkl. `ts-rs::TS`):
  ```json
  {
    "runId": "...",
    "framework": "pytest",
    "scope": "affected",
    "passed": false,
    "summary": { "runId": "...", "framework": "pytest", "total": 2, "passed": 1, "failed": 1, "skipped": 0, "errors": 0, "durationMs": 42, "cancelled": false },
    "affectedFiles": ["tests/test_math.py"],
    "failures": [
      {
        "testId": "pytest:tests/test_math.py::test_broken",
        "name": "tests/test_math.py::test_broken",
        "filePath": "tests/test_math.py",
        "line": 9,
        "status": "failed",
        "durationMs": 3,
        "message": "AssertionError: assert 4 == 5",
        "diff": { "expected": "5", "actual": "4", "operator": "==" },
        "stackTrace": [
          { "functionName": "test_broken", "filePath": "tests/test_math.py", "line": 9, "raw": "..." }
        ],
        "stackTraceTruncated": false,
        "omittedFrames": 0
      }
    ],
    "omittedFailures": 0
  }
  ```
- **Keine rohe Konsolenflut:** `stackTrace` wird auf max. `8` Frames gekuerzt (Workspace-Dateien priorisiert), `failures` auf max. `25`, optionales `excerpt` (<= 600 Zeichen) nur falls keine Frames/Nachricht extrahierbar waren.
- **`dc-arch` `Run Affected Tests` Integration:**
  - `crates/dc-arch` (`extractor.rs` / `algorithms.rs` + neues Modul `crates/dc-arch/src/polyglot.rs`): extrahiert Datei-Imports und erkennt Testdateien nun auch fuer **Python** (`import ...`, `from ... import ...`, `test_*.py`, `*_test.py`), **Java** (`import pkg.Cls;`, `*Test.java`, `*Tests.java`, `src/test/java/`), **Go** (`import "..."`, `*_test.go`), **C#** (`using ...;`, `*Test*.cs`) und **PHP** (`use ...;`, `require`, `*Test.php`).
  - `dc_test::plan_affected_tests_with_arch(workspace_root, changed_files, discovered_tests)` vereint `dc_arch::extract_file_import_graph` + `compute_impact_analysis` mit `dc_test::plan_affected_tests`.
- **Drei Verbraucher, exakt dieselbe Schnittstelle (`execute_structured_test_run`):**
  1. **Eingebauter Agent (`crates/dc-ai` + `ai_commands.rs`):** Tool `run_tests` unterstuetzt `{ filter, file_path, framework, affected, changed_files, failed_only }`. Wenn `affected: true` ohne `changed_files` aufgerufen wird, nutzt der Loop automatisch `touched_files` der laufenden Agent-Sitzung -> faehrt nach Aenderungen nur betroffene Tests ueber `dc-arch`! Rueckgabe ist das redaktierte strukturierte JSON (kein rohes 120-Zeilen-Log).
  2. **IDE-MCP-Server (`crates/dc-mcp` + `mcp_commands.rs`):** Tool `ide_run_tests` akzeptiert dieselben Parameter (`filter`, `filePath`, `framework`, `affected`, `changedFiles`, `failedOnly`) und liefert direkt `StructuredTestRunReport` (inkl. Diff & gekuerztem Stacktrace).
  3. **Agent-Sessions Tests-Gate (`015`: `crates/dc-ai/src/sessions.rs` + `session_commands.rs`):** `GateCheckResult` erhaelt `test_report: Option<dc_test::StructuredTestRunReport>`; `run_dc_test_gate` ruft `execute_structured_test_run` auf (inkl. Worktree-Unterstuetzung fuer `node_modules` und Python-`.venv`-Aufloesung aus `source_workspace_root`).
- **Aktion "Fehlgeschlagenen Test mit Agent beheben" (`WorkbenchAiService.onFixFailedTestWithAgent`):**
  - Uebergibt die strukturierten Fehlerdetails (Testname, Framework, Datei:Zeile, Meldung, Expected/Actual-Diff, gekuerzte Stackframes) und die via `dc-arch` (`test_plan_live_affected`) berechneten betroffenen Testdateien direkt an die Agent-Sitzung und weist den Agenten an, nach dem Fix `run_tests({ affected: true })` auszufuehren.

### E10. IPC-Vertraege & Tauri-Verdrahtung
- **Neuer Read-Only Command:** `test_list_runners() -> DcResult<Vec<TestRunnerDescriptor>>`
  - Registriert in `apps/ide/src-tauri/src/lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (`allow-test-list-runners`; NICHT in `detached-editor.toml`), `export_ipc_types.rs` (`ts-rs`), `ipc-contract-generated.spec.ts` und aufgerufen in `TauriTestBackend.listRunners()`.
- **Erweiterte bestehende Commands (ohne `config_dir`-Parameter):**
  - `test_discover_workspace(workspace_root)` prueft `crate::trust::is_workspace_trusted(&root)` -> Live-`pytest --collect-only` nur bei vertrauenswuerdigem Workspace, sonst rein statisch.
  - `test_plan_live_affected(changed_files, workspace_root, discovered_tests)` delegiert an `dc_test::plan_affected_tests_with_arch` (`dc-arch` + `dc-test`).
  - `test_run_suite(request, on_event, state)` bleibt mit `require_trusted_workspace` abgesichert, nutzt die erweiterte Runner-Registry und emittiert Coverage fuer alle neuen Formate.
- **`scripts/check-ipc-wiring.mjs`:** Verifiziert `test_run_suite` + `test_start_live_watch` in `DANGEROUS_COMMANDS` und ergaenzt `allow-test-start-live-watch` + `allow-test-list-runners` in `forbiddenInDetached`.

### E11. Sicherheitsdesign
- **Workspace Trust:**
  - `pytest --collect-only`, `.venv`-Ausfuehrung, `./mvnw`, `./gradlew`, `./vendor/bin/phpunit` und alle `test_run_suite`/`run_tests`/`ide_run_tests`/Gate-Aufrufe sind im Restricted Mode strikt blockiert (`require_trusted_workspace` bzw. `workspace_trusted == false` -> niemals lokale Binaries ausfuehren).
- **Keine Shell-Injection:** Alle Testprozesse werden direkt per `tokio::process::Command::new(program).args(...)` ohne `sh -c`/`cmd /c` gestartet; Filterargumente (`-k`, `-Dtest=...`, `--tests`, `-run`, `--filter`) werden strikt als einzelne Argv-Elemente uebergeben.
- **Pfad-Confinement & `.dcaiignore`:** Alle von Agenten/MCP uebergebenen `filePath` / `changedFiles` durchlaufen `resolve_confined_path` und `.dcaiignore`/`.aiignore`; Ausgabe und Fehlertexte werden durch `redact_agent_secrets` bereinigt.
- **Temp-Report-Isolation:** JUnit-XML-, TRX- und Coverprofile-Artefakte pro Lauf werden unter `std::env::temp_dir()/dc-test-reports/<sanitized_run_id>` abgelegt und nach dem Parsen aufgeraeumt (keine Schreibvorgange ausserhalb Temp/Workspace, kein Verschmutzen von Git-Worktrees).

### E12. Bundle-, Dateigroessen- & Performance-Invarianten
- Alle neuen Rust- und TS-Dateien strikt `<= 1.000` Zeilen; keine Allowlist-Datei darf ueber ihr Cap wachsen.
- Neue UI-Elemente bleiben innerhalb der bereits lazy geladenen Panels (`TestExplorerComponent`, `AgentSessionsPanelComponent`); 0 Bytes Zuwachs im Startup-Initial-Bundle (`< 1,50 MB`, 0 Budget-Warnungen ueber alle 5 Apps).
- Editor-Gutter `testMarkers` arbeitet rein im Speicher aus `TestRunnerService`-Signals -> `1.00` IPC/Taste und `0` Volltext-IPCs (`pnpm perf:gate` und `editor-performance.spec.ts` unbeeintraechtigt).
- Ausschliesslich existierende `--dc-*` / `--ed-*` / `--syn-*` CSS-Tokens; keine hardcoded Farben.

---

## 3. Verifikations- & Testplan

1. **Rust-Tests (`crates/dc-test/tests/polyglot_runners.rs`, `crates/dc-arch`, `crates/dc-debug`, `crates/dc-ai`, `crates/dc-mcp`, `apps/ide/src-tauri`):**
   - Fixture-Projekte je Runner (`pytest`, `unittest`, `junitMaven`, `junitGradle`, `goTest`, `dotnet`, `phpunit`, plus deklarativer Sprachpaket-Runner):
     - Erkennung, statische Discovery mit exakten Zeilennummern, `--collect-only`-Parsing + Merge.
     - Befehlsbau fuer `All`, `File`, `Suite`, `SingleTest`, `FailedOnly`, `Watch`, `Coverage`.
     - Ausgabe-Parsing (JUnit XML, pytest-Text, unittest-Text, Go `-json` inkl. Subtests & Benchmarks, TRX XML, PHPUnit JUnit XML) inkl. Expected/Actual-Diff und Stacktraces.
     - Fehlerfaelle: fehlender Runner (saubere Fehlermeldung, kein Panic), Compile-/Collection-Fehler, Restricted Mode (kein Ausfuehren von `.venv`/`./mvnw`/`./gradlew`/`pytest --collect-only`).
     - Coverage-Parsing: `coverage.py` JSON, Cobertura XML, JaCoCo XML, Go `coverprofile` (inkl. `go.mod`-Pfad-Strip) + Auto-Detect + Workspace-Discovery.
     - Strukturierte Agenten-Schnittstelle (`execute_structured_test_run`) + `dc-arch` `plan_affected_tests_with_arch` fuer Python, Java, Go, TS, Rust.
   - **Echte lokale Toolchain-Laeufe** (auf diesem Host lokal geprueft):
     - `go` 1.27.1 (`go test -json` inkl. Subtests & Benchmarks + echtes `-coverprofile`) -> **echt ausfuehren!**
     - `python3 -m unittest` (Python 3.10/3.15) -> **echt ausfuehren!**
     - `pytest` (nicht global installiert; im isolierten Temp-`.venv` mit echtem `python3` getestet, globaler `pytest`-Status im Bericht transparent ausgewiesen).
     - `mvn`, `gradle`, `phpunit`, `coverage.py` -> lokal nicht installiert (als "nicht ausgefuehrt - Toolchain lokal nicht vorhanden" im Abschlussbericht protokolliert; vollstaendige Fixture-/Parser-/Befehls-/Fehlerfall-Tests gruen).
2. **Frontend-Tests & Vertraege (`pnpm ipc:types:generate`, `pnpm test`):**
   - `ipc-contract-generated.spec.ts` erweitert fuer alle neuen `TestFramework`-, `CoverageFormat`-, `TestRunnerDescriptor`- und `StructuredTestRunReport`-DTOs sowie `test_list_runners`.
   - Vitest-Tests fuer Test-Explorer (alle Runner-Labels, Einzeltest-Pattern, Failed-Only, Watch-Capability, Coverage-Pfad-Normalisierung, Failure Inspector "Fix with Agent" mit `dc-arch` Affected-Tests) und Super-Editor-Gutter (Play/Status/Debug fuer Python/Java/Go/TS/Rust).
3. **Real Desktop E2E (`e2e/desktop/polyglot-test-runner.spec.ts` via `pnpm test:e2e:desktop` OHNE `SKIP_BUILD`):**
   - Echte kompilierte Tauri-2-App gegen isolierten Temp-Workspace mit:
     - **pytest-Fixture** (`.venv` + `pytest.ini` + `tests/test_calc.py` mit bestandenem + fehlgeschlagenem Test): erscheint im `<dc-test-explorer>`-Baum, laeuft echt, aktualisiert Pass/Fail-Status, zeigt Expected/Actual-Diff & klickbare Stackframes, liefert ueber IDE-MCP `ide_run_tests` strukturierte Fehler mit Diff & gekuerztem Stacktrace, und oeffnet ueber "Fix with Agent" den Agenten-Workflow mit `dc-arch`-betroffenen Tests.
     - **Go-Fixture** (echtes `go test -json` + `-coverprofile` gegen lokales Go 1.27.1): erscheint im Baum, laeuft echt inkl. Subtests, liefert Coverage in die Coverage-Tabelle und Editor-Gutter.
4. **Vollstaendige Gates:**
   - `pnpm ipc:types:generate`
   - `pnpm check` (inkl. `boundaries:check`, `ipc:check`, `ipc:types:check`, `format:check`, `lint`, `test`, `build:all`, `rust:fmt`, `rust:lint`, `rust:test`, `perf:gate`)
   - `cargo check -p dev-commander-ide --release`
   - `pnpm test:e2e:desktop` (vollstaendiger Lauf ohne `SKIP_BUILD`)

---

## 4. Audit-Nachbesserungen (Abnahme-Befunde)

Im Zuge der unabhaengigen Abnahmepruefung wurden alle 14 Befunde (4 Hoch, 5 Mittel, 5 Niedrig) behoben und durch gezielte Regressionstests abgesichert:

- **Hoch-1 (Agent-Sessions-Tests-Gate JSON & UI):** `StructuredTestRunReport::{failures, affected_files}` und `StructuredTestFailure::stack_trace` werden immer als JSON-Arrays serialisiert (kein `skip_serializing_if` mehr); `formatGateTestFailurePreview` greift defensiv auf `report.failures ?? []` zu.
- **Hoch-2 (Deklarative Sprachpaket-Test-Runner):** `crates/dc-test/src/declarative_runner.rs`, `registry.rs`, `discovery_ext.rs`, `runner.rs` und `TestRunRequest.runner_id` verdrahten deklarative `LanguagePackManifest.test_runners` vollstaendig in Discovery (`config_markers`/`file_patterns`/`test_fn_regex` + `discover_args` nur im Trusted Mode) und Ausfuehrung (`resolve_custom_test_runner`). `validate_language_pack_test_runner` / `validate_declarative_program` lehnen unsichere `program`-Werte (Shell-Metazeichen, Pfadseparatoren, `..`, Shell-Interpreter) bereits bei Installation (`dc-ext`) und Ausfuehrung strikt ab; Ausfuehrung erfordert immer `workspace_trusted == true`.
- **Hoch-3 (Workspace-Trust-Grenzen):** `execute_structured_test_run` und `run_tests_streaming_with_context` verweigern Ausfuehrung bei `!workspace_trusted` sofort mit `PermissionDenied`; `build_vitest_args`/`build_jest_args`/`build_playwright_args` loesen `node_modules/.bin` nur im Trusted Mode auf; `IdeMcpHostImpl::tool_run_tests`, `test_run_suite` und `test_start_live_watch` pruefen Workspace-Trust explizit (inkl. aktivem Workspace) in `tokio::task::spawn_blocking`.
- **Hoch-4 (`tokio::task::spawn_blocking`):** Vorbereitungs-, Trust-, Temp-Worktree-, Coverage-, Artefakt-Cleanup- und Output-Parse-Operationen in `crates/dc-test/src/{runner,runners_artifacts}.rs` sowie `apps/ide/src-tauri/src/{test_runner_helpers,session_commands,debug_test_http_commands}.rs` sind vollstaendig auf Blocking-Worker ausgelagert.
- **Mittel-1 (Lazy-Initialisierung `TestRunnerService`):** `LazyWorkbenchServices` propagiert `pendingWorkspaceRoot` bei `onRegister`/`afterLoad` an `TestRunnerService`; `runTestAtLocation` und `runAffectedForFiles` fuehren bei leerem Baum automatisch `discover()` aus; `notifyFilesChanged` nutzt `plan.frameworks[0]` und runner-ehrliches `watch`.
- **Mittel-2 (`pytest` Suite-Lauf):** `build_pytest_args` uebergibt `TestRunScope::Suite` und `::`/`.py`-Nodeids positional statt ueber ungueltiges `-k path::Class`; Test-Shims weisen `/` und `::` in `-k` analog zu echtem `pytest` ab.
- **Mittel-3 (Polyglot `LiveTestWatcher` & `dc-arch`):** `LiveTestWatcher::start_with_trust` nutzt `discover_workspace_tests_with_options`, `plan_affected_tests_with_arch`, erweiterte Polyglot-Rediscovery-Regeln und Ignore-Verzeichnisse (`.venv`, `__pycache__`, `.pytest_cache`, `.gradle`, `vendor`, `obj`, `bin`).
- **Mittel-4 (Veraltete JUnit-XML & `unittest`-Coverage):** `collect_java_junit_xml_reports` faellt nie mehr auf veraltete XMLs vor Laufbeginn zurueck (Compile-Fehler bleiben ehrlich rot); `unittest` mit `collect_coverage: true` setzt `COVERAGE_FILE` im Run-Artefaktverzeichnis und exportiert `pytest-coverage.json` ueber `<python> -m coverage json -o ...`.
- **Mittel-5 (Ehrliches `supports_debug`):** `.NET` und `PHPUnit` melden ehrlich `supports_debug: false` (da kein entsprechender DAP-Adapter in `dc-debug` registriert ist), `dc-debug::test_launch` gibt statt synthetischer Adaptertypen einen klaren `InvalidInput`-Fehler zurueck, und Test Explorer sowie Editor-Gutter blenden den Debug-Button fuer nicht-debugbare Runner aus.
- **Niedrig-1..5:** Konsistente Go-`test_id`s (`go:{pkg_rel}:{test}`), paketqualifizierte Deduplizierung & Parent-Container-Bereinigung; explizite `TOOLCHAIN_STATUS`-Protokollierung fehlender lokaler Toolchains; `.dcaiignore`-Redaktion auf `StructuredTestRunReport`-Failures/Stacktraces; Workspace-Confinement fuer `file_path` und `Cargo.toml`-Suche in `dc-debug::test_launch`; Beseitigung des doppelten `detect_frameworks`-Walks in `discovery_ext.rs`.
