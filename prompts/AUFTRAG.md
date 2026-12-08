# Auftrag an die KI - so werden die Prompts umgesetzt

Grundsatz: **ein Prompt pro Sitzung**, in der Reihenfolge aus `README.md`. Nach jeder Umsetzung prueft eine **frische** Sitzung unabhaengig. Erst wenn deren Befund sauber ist, startet der naechste Prompt.

Hintergrund: Die frueheren Prompts standen auf "Erledigt", obwohl Kernpfade in der Desktop-App defekt waren (siehe `ANALYSE-2026-12.md`). Der Auftrag verlangt deshalb Nachweise am echten Tauri-Build statt einer Erfolgsmeldung.

---

## 1. Umsetzungs-Auftrag

Sitzung im Repo-Root starten und nur die Nummer ersetzen:

```text
Setze den Prompt prompts/011-*.md in diesem Repository vollstaendig um.

Hintergrund: Die bisherigen Prompts wurden als "erledigt" markiert, obwohl
mehrere Kernfunktionen in der echten Desktop-App nicht funktionierten
(siehe prompts/ANALYSE-2026-12.md). Grund war, dass nur gegen Browser-Fakes
getestet wurde. Mir ist ein ehrliches "Teil X geht noch nicht, weil ..."
deutlich lieber als ein gruener Haken, der nicht stimmt.

Vorgehen:
1. Lies AGENTS.md, .agents/rules/*, docs/architecture.md,
   .prompts/001-workflow-and-conventions.md, prompts/README.md und den Prompt.
2. Pruefe, ob alle unter "Abhaengigkeiten" genannten Prompts in prompts/done/
   liegen. Wenn nicht, brich ab und sag mir, was fehlt.
3. Verifiziere Abschnitt "Ist-Zustand" im Code. Die Befunde stammen aus
   Code-Lektuere und koennen veraltet sein. Weicht etwas ab, halte es im
   Design-Dokument fest und passe den Plan an.
4. Schreibe prompts/NNN-<slug>.design.md (Entscheidungen, IPC-Vertraege,
   Testplan), bevor du Code aenderst.
5. Setze jede Anforderung des Prompts um. Tests zuerst, wo es sinnvoll ist.
   Kleine, thematisch saubere Commits auf main.

Regeln:
- Keine Mocks, Demo-Daten oder Platzhalter im Desktop-Pfad. Was ohne echtes
  Backend nicht geht, bekommt einen ehrlichen leeren Zustand.
- Schwaeche keine Tests ab, um sie gruen zu bekommen (kein skip, kein
  Lockern von Assertions, kein Anheben von Budgets). Ist ein Test falsch,
  begruende die Aenderung im Design-Dokument.
- Wo der Prompt sagt "aktuelle Spezifikation/Doku lesen", lies sie wirklich
  nach, statt aus dem Gedaechtnis zu implementieren.
- Bleib im Umfang dieses Prompts. Was dir nebenbei auffaellt, kommt in eine
  Liste am Ende, nicht in den Code.
- Entscheidungen, die im Prompt als "Entscheidung beim Eigentuemer" markiert
  sind, triffst du nicht selbst: frag mich.
- Nichts, was Konten, Zertifikate, Secrets oder Kosten braucht, ohne
  Rueckfrage.

Fertig ist der Prompt erst, wenn:
- pnpm check gruen ist und du die Ausgabe gesehen hast,
- jedes Kriterium aus Abschnitt "Verifikation" einzeln nachgewiesen ist,
- die Funktion im echten Tauri-Build laeuft (Desktop-E2E, sobald Prompt 010
  umgesetzt ist; davor von Hand in pnpm tauri:dev mit Protokoll),
- docs/architecture.md und prompts/README.md aktualisiert sind und Prompt
  samt Design-Dokument nach prompts/done/ verschoben wurden.

Abschlussbericht an mich:
- Tabelle: jede Anforderung und jedes Verifikationskriterium des Prompts,
  Status (erfuellt / teilweise / offen) und Beleg (Testname oder Datei:Zeile).
- Was nicht geht oder nicht geprueft werden konnte, und warum.
- Abweichungen vom Prompt mit Begruendung.
- Liste der nebenbei gefundenen Probleme.
Setze den Status in der README nur dann auf "Erledigt", wenn in der Tabelle
nichts "teilweise" oder "offen" ist; sonst "Teilweise" mit Verweis auf den Rest.
```

---

## 2. Abnahme-Auftrag (frische Sitzung, die die Umsetzung nicht geschrieben hat)

```text
Pruefe unabhaengig, ob prompts/done/011-*.md wirklich umgesetzt ist.
Verlass dich nicht auf das Design-Dokument, den Abschlussbericht oder die
README, sondern lies den Code und fuehre die Tests aus.

Fuer jede Anforderung und jedes Verifikationskriterium des Prompts:
erfuellt, teilweise oder nicht erfuellt, mit Datei:Zeile oder Testausgabe
als Beleg. Suche gezielt nach: Mocks oder Demo-Daten im Desktop-Pfad,
Backend-Funktionen ohne Aufrufer, Tests, die nur Seed-Daten zurueckpruefen,
abgeschwaechten oder uebersprungenen Tests, Commands ohne Trust-Pruefung.

Aendere nichts am Code. Gib mir nur den Befund, nach Schwere sortiert.
```

Findet die Abnahme Luecken: Befund an die Umsetzungs-Sitzung zurueckgeben, nachbessern lassen, Abnahme wiederholen.

---

## 3. Reihenfolge und Parallelitaet

- Wellen aus `README.md` einhalten. Start: `009`, `010`, `011`, `018`, `020`.
- `010` frueh umsetzen: Erst er liefert die Tests gegen die echte App, auf die sich alle spaeteren Abnahmen stuetzen.
- Parallel nur Prompts ohne gemeinsame Dateien (z. B. `011` KI-Provider und `018` LSP), jede Sitzung in einem eigenen Git-Worktree.
- Offene Eigentuemer-Entscheidungen vorab klaeren: Zertifikate und Versionsnummer (`023`), oeffentliches Collab-Relay (`028`).
