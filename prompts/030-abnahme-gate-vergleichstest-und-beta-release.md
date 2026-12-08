# Prompt 030: Abnahme-Gate - Vergleichstest gegen die Konkurrenz und Beta-Release

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `prompts/ANALYSE-2026-12.md`, `prompts/README.md`.
> **Prioritaet:** P1 (Abschluss der Roadmap; Teil A kann nach Welle A-C bereits einmal laufen)
> **Abhaengigkeiten:** `009` - `024` (Pflicht), `025` - `029` (soweit umgesetzt)
> **Groesse:** M-L
> **Betroffene Bereiche:** `e2e/`, `docs/`, `prompts/`, `README.md`, `CHANGELOG.md`.

---

## 1. Ziel

Nachweis am echten Desktop-Build, dass die Befunde B1-B12 behoben sind und die Positionierung ("native Agenten-Werkbank mit eingebauten Profi-Werkzeugen") traegt. Kein neues Feature in diesem Prompt.

## 2. Anforderungen

### A. Befund-Nachweis
- Fuer jeden Befund B1-B12 aus `ANALYSE-2026-12.md`: Verweis auf den automatisierten Test, der ihn abdeckt, oder ein manuelles Protokoll. Offene Punkte ehrlich als offen fuehren.
- Neuer Code-Audit nach derselben Methode (Code lesen, nicht Prompt-Doku): Suche nach Simulationen im Desktop-Pfad, unverdrahteten Backend-Funktionen, Commands ohne Trust-Guard. Ergebnis als `prompts/ANALYSE-<datum>.md`.

### B. Vergleichstest (dieselbe Maschine, dieselben Projekte)
Drei Referenzprojekte: ein grosses TS-Monorepo, ein Rust-Workspace, ein Python-Dienst. Gegen aktuelle Versionen von VS Code, WebStorm bzw. IntelliJ und Zed messen und tabellieren:
- Kaltstart bis bedienbar, Projekt oeffnen bis erste Diagnose, Speicherverbrauch im Leerlauf und nach 30 Minuten.
- Tastendruck-bis-Frame, Scroll-FPS, Oeffnen einer 100-MB-Datei.
- Find in Files ueber das ganze Repo, Go to Symbol.
- Funktionscheckliste: Debug-Breakpoint je Sprache, Rename ueber Dateien, Test-Lauf, Git-Rebase, Merge-Konflikt.

### C. Agenten-Szenarien (Ende-zu-Ende, mit echtem Agenten)
1. Fehlschlagenden Test per Agent beheben lassen, Review, Tests-Gate, Commit.
2. Drei Aufgaben parallel in Worktrees, eine davon mit einem ACP-Agenten, Ergebnisse vergleichen und eine uebernehmen.
3. Externer Agent im Terminal nutzt den IDE-MCP-Server fuer Diagnostics.
4. Abbruch und Rollback mitten in einer Mehrdatei-Aenderung.
Zeit, Kosten und Zahl noetiger manueller Eingriffe notieren.

### D. Qualitaet
- Desktop-E2E auf macOS, Windows, Linux gruen; AXE ueber alle Themes; Screenreader-Protokoll aus `022` wiederholt.
- Sicherheitsdurchsicht: Trust-/Sandbox-/Scope-Tests, `cargo audit`, `pnpm audit`.
- Einwoechiger Eigengebrauch ("Dev Commander mit Dev Commander entwickeln"); gefundene Fehler als priorisierte Liste.

### E. Release
- Signiertes Beta-Release ueber den Updater-Kanal `beta` (`023`).
- `README.md` mit ehrlicher Funktionsmatrix (stabil / beta / experimentell) und bekannten Einschraenkungen.
- Folge-Roadmap als neue Prompt-Liste aus den Ergebnissen von A-D.

## 3. Verifikation
- Alle Tabellen und Protokolle liegen im Repo; `pnpm check` und Desktop-E2E gruen.
- `prompts/README.md` zeigt den Endstand; erledigte Prompts liegen in `prompts/done/`.
