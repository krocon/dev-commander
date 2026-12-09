# Prompt 025: Test-Runner fuer Python/Java/Go und Test-Schleife fuer Agenten

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.3).
> **Prioritaet:** P2
> **Abhaengigkeiten:** `012`, `020`
> **Groesse:** M-L
> **Betroffene Bereiche:** `crates/dc-test`, Test-Explorer in `packages/ide-workbench`, `crates/dc-ai` (Tool `run_tests`).

---

## 1. Ist-Zustand (zuerst verifizieren)

- Unterstuetzt: Vitest, Jest, Playwright, `node --test`, cargo, nextest (`crates/dc-test/src/models.rs:7-14`).
- Kein pytest, JUnit (Maven/Gradle), Go, obwohl Python und Java Sprachsupport haben.
- Coverage nur fuer JS/Rust.

## 2. Ziel und Anforderungen

### A. Weitere Runner
- pytest (Discovery ueber `--collect-only`, Ergebnisse ueber maschinenlesbares Format, Nutzung der in `005` erkannten venv), unittest als Fallback.
- JUnit 5 ueber Maven Surefire und Gradle (XML-Reports, Einzeltest-Filter).
- `go test -json`, inkl. Subtests und Benchmarks.
- Optional: .NET (`dotnet test`), PHPUnit.
- Runner als Daten/Trait beschreibbar, damit weitere per Sprachpaket (`019`) ergaenzbar sind.

### B. Gleiche Funktionen fuer alle
- Baum, Gutter-Play/Status, Einzeltest und "nur fehlgeschlagene", Watch soweit der Runner es kann, Expected/Actual-Diff, Sprung zur Fehlerzeile aus Stacktraces, "Debug Test" (ueber `020`).
- Coverage: `coverage.py`, JaCoCo, `go test -coverprofile` in die vorhandene Gutter-/Grid-Darstellung.

### C. Agenten-Testschleife
- Tool `run_tests` (eingebauter Agent, IDE-MCP-Server) liefert strukturierte Ergebnisse: fehlgeschlagene Tests mit Meldung, Diff und gekuerztem Stacktrace statt roher Konsolenausgabe.
- Aktion "Fehlgeschlagenen Test mit Agent beheben" im Test-Explorer; nutzt `Run Affected Tests` aus `dc-arch`, um nach Aenderungen nur betroffene Tests zu fahren.
- Tests-Gate der Agent-Sitzungen (`015`) verwendet dieselbe Schnittstelle.

## 3. Verifikation
- Rust-Tests mit Fixture-Projekten je Runner (Parsing der Ausgabeformate, Filter, Fehlerfaelle wie fehlender Runner). Echte Runner-Laeufe, wenn Toolchain vorhanden, sonst als "nicht ausgefuehrt" ausgewiesen.
- Desktop-E2E: pytest-Fixture erscheint im Baum und laeuft.
- `pnpm check` gruen; Doku aktualisiert.
