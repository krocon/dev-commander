# Prompt 022: Editor-Barrierefreiheit (Screenreader), Bidi/Tab-Breite und Vim-Modus

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md` (Regel 6: Keyboard-first & Accessible), `.agents/rules/angular-22.md`, `prompts/ANALYSE-2026-12.md` (3.2).
> **Prioritaet:** P1
> **Abhaengigkeiten:** `021`
> **Groesse:** L
> **Betroffene Bereiche:** `packages/super-editor`, `crates/dc-editor-core` (`session.rs`), Settings-UI, `e2e/a11y.spec.ts`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Der Viewport ist `role="textbox"` ueber einfachen Spans; das fokussierte Textarea ist eine leere IME-Senke; dazu nur eine optionale `aria-live`-Statuszeile (`super-editor.component.ts:449-474, 1233`). Ein Screenreader kann den Code weder lesen noch darin navigieren. Die AXE-Audits pruefen das nicht, weil AXE diese Art Mangel nicht erkennt.
- Tab-Anzeigebreite fest 4 (`session.rs:195`). Kein Bidi/RTL. Nur Monospace-Raster (`charWidthPx`, `:2943`).
- Kein Vim-/Emacs-Modus. Rechtschreibpruefung erzwungen aus.

## 2. Ziel und Anforderungen

### A. Screenreader-Unterstuetzung
- Vorgehen wie bei etablierten Editoren mit eigenem Rendering: Das versteckte Textarea enthaelt einen synchron gehaltenen Textausschnitt um den Caret (aktuelle Zeile plus einige Zeilen davor/danach) mit korrekter Selektion, sodass Screenreader Zeichen, Woerter, Zeilen und Selektion vorlesen.
- Eigener "Screenreader-optimiert"-Modus (automatisch erkannt soweit moeglich, sonst Schalter in Settings/Statusleiste): schaltet Word Wrap, Minimap, Ghost-Text und Animationen passend, vergroessert den Textausschnitt.
- Ansagen ueber `aria-live`: Diagnose an der Caret-Zeile, Completion-Eintrag, Fold-Zustand, Breakpoint, Git-Hunk, Inline-Vorschlag vorhanden.
- Zugaengliche Alternativen: Diff-Navigator (Aenderung fuer Aenderung vorlesen), "Zeile vorlesen/Diagnose vorlesen"-Kommandos, Hilfe-Dialog mit den wichtigsten Tasten.
- Tab-Falle vermeiden: Kommando zum Umschalten, ob `Tab` einrueckt oder den Fokus bewegt.
- Popups (Completion, Hover, Signature, Peek) mit korrekten Rollen und `aria-activedescendant`.

### B. Text-Korrektheit
- Tab-Breite konfigurierbar (Settings, `.editorconfig`), ueberall wirksam: Rendering, Hit-Test, Spaltenanzeige, Einrueck-Logik.
- Bidi: mindestens korrekte Darstellung und Caret-Bewegung fuer Zeilen mit RTL-Anteilen; Warnmarkierung fuer unsichtbare Bidi-Steuerzeichen (Trojan-Source-Schutz) und andere unsichtbare/verwechselbare Zeichen.
- Breiten von Emoji, CJK und kombinierten Zeichen gegen echte Font-Metriken pruefen; Abweichungen zwischen `unicode-width` und Browser-Rendering beheben.
- Rechtschreibpruefung optional fuer Kommentare, Strings und Markdown.

### C. Vim-Modus
- Modale Bedienung als abschaltbare Schicht ueber dem Action-/Keymap-System: Normal/Insert/Visual/Visual-Line/Visual-Block, Operatoren mit Motions und Textobjekten (inkl. Tree-sitter-Textobjekte), Zaehler, Register, Punkt-Wiederholung, Marks, Makros, `/`-Suche, die gaengigsten `:`-Kommandos.
- Zustandslogik in Rust (`dc-editor-core`), damit Multi-Cursor, Undo-Gruppierung und Wiederholung korrekt sind.
- Statusleisten-Anzeige des Modus; Konflikte mit IDE-Shortcuts konfigurierbar.

## 3. Verifikation
- Manuelle Pruefprotokolle im Design-Dokument: VoiceOver (macOS) und NVDA (Windows) - Datei oeffnen, zeilen-/wortweise lesen, tippen, Diagnose hoeren, Completion waehlen, Diff durchgehen.
- Automatisiert: Inhalt und Selektion des Textareas nach Caret-Bewegungen; Ansagen in der Live-Region; Tab-Breite 2/4/8 im Hit-Test; Bidi-Fixtures.
- Vim: Tabellen-Tests fuer Kommando -> Ergebnis (mindestens 150 Faelle).
- `pnpm check` gruen; Doku aktualisiert.
