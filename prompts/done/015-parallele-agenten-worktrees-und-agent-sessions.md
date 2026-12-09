# Prompt 015: Parallele Agenten in Git-Worktrees, Agent-Sessions-Zentrale und Review-Workflow

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (Abschnitt 5).
> **Prioritaet:** P1 (Alleinstellungsmerkmal)
> **Abhaengigkeiten:** `012`, `013`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-ai`, `crates/dc-acp`, `crates/dc-git` (Worktrees), `packages/ide-workbench/src/ai-agent`, `packages/git-browser`, `packages/file-compare`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Genau eine Agent-Sitzung, im Vordergrund, im Arbeitsverzeichnis des Nutzers. Keine Hintergrund-Agenten, keine Worktree-Isolation.
- `dc-git` kann Worktrees bereits anlegen und auflisten (Git-Browser-UI vorhanden).
- Die Review-Queue (Hunk-Accept, atomisches Apply) und der 3-Wege-Merge-Editor existieren und sind echt.

## 2. Ziel und Anforderungen

### A. Sitzungs-Laufzeit
- Mehrere Sitzungen gleichzeitig (eingebauter Agent und ACP-Agenten gemischt), jede mit eigenem Zustand, Budget und Abbruch.
- Isolation waehlbar pro Sitzung: "im Arbeitsverzeichnis" oder "eigener Worktree" (neuer Branch `agent/<kurzname>` ab aktuellem HEAD, Worktree unter einem konfigurierbaren Verzeichnis ausserhalb des Repos).
- Uncommittete Aenderungen des Nutzers werden nie stillschweigend in den Worktree uebernommen; Auswahl: sauberer HEAD oder Stash-Kopie.
- Projekt-Setup im Worktree: konfigurierbares Setup-Kommando (z. B. `pnpm install`), Kopierliste fuer ignorierte Dateien (`.env`).
- Sitzungen ueberleben das Schliessen des Panels; nach IDE-Neustart sind sie mit Transkript wieder da (laufende Prozesse werden als "unterbrochen" markiert und koennen fortgesetzt werden).
- Obergrenze gleichzeitiger Sitzungen und Gesamtbudget einstellbar.

### B. Agent-Sessions-Zentrale (Tool-Window)
- Tabelle (GuiExpert Table): Titel, Agent, Branch/Worktree, Status (`laeuft`, `wartet auf Freigabe`, `wartet auf Antwort`, `fertig`, `Fehler`), geaenderte Dateien, Kosten, Dauer.
- Benachrichtigung (Notification Center und OS), wenn eine Sitzung eine Freigabe braucht oder fertig ist.
- Aktionen: oeffnen, stoppen, fortsetzen, duplizieren, archivieren, Worktree loeschen (mit Rueckfrage, wenn unverbundene Commits existieren).
- "Neue Aufgabe" aus mehreren Stellen: Sessions-Zentrale, Selektion im Editor, Problems-Eintrag ("Mit Agent beheben"), fehlgeschlagener Test, PR-Review-Kommentar, TODO-Explorer.

### C. Review und Integration
- Pro Sitzung eine Review-Ansicht: alle Aenderungen gegen die Basis im vorhandenen Diff-Viewer, dateiweise und hunkweise annehmen/verwerfen, Inline-Kommentar an den Agenten ("aendere das so") als Folge-Prompt.
- Gates vor der Uebernahme, einzeln konfigurierbar: Tests (`dc-test`), Lint/Format, Build. Ergebnis sichtbar in der Sitzungszeile.
- Uebernahme: Merge/Rebase/Cherry-pick in den Arbeitsbranch (Konflikte im 3-Wege-Merge-Editor) oder "Pull Request erstellen" ueber die vorhandene `gh`/`glab`-Anbindung.
- Aufgabe an mehrere Agenten gleichzeitig vergeben und Ergebnisse nebeneinander vergleichen.

## 3. Verifikation
- Rust-Tests (`tempfile`-Repos): Worktree-Anlage und -Bereinigung, kein Verlust uncommitteter Nutzeraenderungen, zwei parallele Sitzungen aendern dieselbe Datei in getrennten Worktrees ohne Kollision, Wiederherstellung nach simuliertem Neustart, Loeschschutz bei unverbundenen Commits.
- Vitest: Statusuebergaenge und Benachrichtigungen der Sessions-Zentrale.
- Desktop-E2E mit Fake-Agent: zwei Sitzungen parallel, Review, Tests-Gate, Merge.
- `pnpm check` gruen; Doku aktualisiert.
