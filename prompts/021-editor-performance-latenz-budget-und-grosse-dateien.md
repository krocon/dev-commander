# Prompt 021: Editor-Performance - gemessenes Latenz-Budget, IPC pro Tastendruck, grosse Dateien

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (B12, 3.2).
> **Prioritaet:** P1
> **Abhaengigkeiten:** `010`, `018` (Sync in Rust entfernt Volltext-IPC)
> **Groesse:** L
> **Betroffene Bereiche:** `apps/tauri-bridge/src/lib.rs`, `crates/dc-editor-core`, `packages/super-editor`, `packages/tauri-adapters/src/editor.ts`.

---

## 1. Ist-Zustand (zuerst verifizieren und **messen**)

- Pro Tastendruck: ein Edit-IPC mit Frame (`super-editor.component.ts:8410`) plus `editor_list_buffers` und ein Brackets-IPC (`:8330-8342`). Nach 180 ms: Minimap, Folds und der gesamte Buffer-Text ueber IPC, weil Inlay Hints/CodeLens standardmaessig an sind (`:2698, :8553`).
- Jede Caret-Bewegung ist ein asynchroner IPC.
- Alle Sitzungen in einem globalen `Mutex<HashMap<String, EditorSession>>` (`apps/tauri-bridge/src/lib.rs:34`): eine lange Suche oder ein Speichern blockiert das Tippen in allen Buffern.
- "Large file mode" ab 10.000 Zeilen oder 500.000 Zeichen (`super-editor.component.ts:2687, 3564`) schaltet Folding, Brackets, Minimap und Completion-Text ab. Die Rust-Guardrail (20 MB / 500.000 Zeilen, `read_only_encoding.rs:350`) wird nie aufgerufen.
- Vorhanden sind nur zwei Rust-Zeittests fuer Frames (`tests/perf_benchmarks.rs`). Tastendruck-bis-Pixel wurde nie gemessen.

## 2. Ziel und Anforderungen

### A. Messen vor dem Umbau
- Messaufbau im Desktop-Build: Zeit von `keydown` bis zum gerenderten Frame (p50/p95/p99), IPC-Anzahl und Bytes pro Tastendruck, Scroll-FPS; Szenarien: 200 Zeilen TS, 20.000 Zeilen TS, 100 MB Log, eine 50-MB-Zeile.
- Ausgangswerte ins Design-Dokument. Budget festlegen (Vorschlag: p95 Tastendruck-bis-Frame unter 16 ms bei normalen Dateien, unter 33 ms im Large-File-Fall) und als CI-Gate mit Toleranz verankern.
- Vergleichswerte von VS Code und Zed auf derselben Maschine notieren.

### B. Ein Roundtrip pro Tastendruck
- Edit-Antwort enthaelt alles, was der Viewport braucht (Frame, Caret/Selektionen, Bracket-Paar, Dirty-/Buffer-Status); keine Folge-IPCs.
- Abgeleitete Daten (Folds, Minimap, Inlay Hints, CodeLens, Diagnostics) werden von Rust als Events ueber `tauri::ipc::Channel` gepusht, inkrementell und nur fuer den sichtbaren Bereich. Kein Volltext mehr ueber IPC im Normalbetrieb.
- Optimistische Caret-Bewegung im Frontend fuer einfache Faelle (links/rechts/hoch/runter innerhalb des Frames) mit Abgleich gegen Rust; alternativ belegter Nachweis, dass der IPC-Weg das Budget haelt.
- Tippen wird koalesziert: mehrere Tasten in einem Frame ergeben einen IPC.

### C. Nebenlaeufigkeit
- Sperre pro Sitzung statt global; lange Operationen (Suche, Speichern, Reparse, Formatierung) arbeiten auf einem Rope-Snapshot (Ropes sind billig klonbar) ausserhalb der Sperre.
- Tree-sitter-Reparse und Highlighting grosser Dateien im Hintergrund mit Abbruch bei neuem Edit.

### D. Grosse Dateien
- Schwellen anheben und pro Funktion abstufen statt alles ab 10.000 Zeilen abzuschalten (z. B. Folding/Brackets bis in den Millionen-Zeilen-Bereich ueber inkrementelle Daten; Minimap gesampelt).
- Rust-Guardrail tatsaechlich aufrufen und mit der UI-Stufe vereinheitlichen (eine Quelle der Wahrheit in Rust).
- Lange Einzelzeilen: horizontale Virtualisierung pruefen und messen.

### E. Doppelte Engine abbauen
- `InMemoryEditorBackend` (ca. 2.300 Zeilen TS) durch `dc-editor-core` als WASM-Build ersetzen, damit Browser-Modus, Structured-Editor (`structured-editor.component.ts:102`) und Standalone-Web dieselbe Engine nutzen. Falls WASM-Build nicht tragfaehig: begruenden und stattdessen Verhaltensgleichheit per gemeinsamer Konformitaets-Testsuite absichern.

## 3. Verifikation
- Benchmark-Bericht vorher/nachher im Design-Dokument; CI-Gate aktiv.
- Rust-Test: parallele Suche in Buffer A blockiert Edits in Buffer B nicht.
- Desktop-E2E: 100-MB-Datei oeffnen, tippen, scrollen, speichern ohne Haenger.
- `pnpm check` gruen; Doku aktualisiert.
