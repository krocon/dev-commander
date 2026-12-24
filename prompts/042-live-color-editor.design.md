# 042 - Live Color Editor (eigene Themes im Zweitfenster) - Design

Stand 2026-12-24. Freigegeben von Marc ("So umsetzen"). Vorlage: Files and Folders (MIT, gleicher Autor),
Prompts 084-087 und Commit `8f3eeb6`. Plan: `042-live-color-editor.plan.md`.

## 1. Absicht und Ziele

Marc will die Farben der App dort aendern, wo er sie sieht: auf eine Flaeche zeigen, Farbe ziehen, App zeigt es
sofort, als eigenes Theme speichern.

1. Eigenes zweites Fenster neben der App; bearbeitet eine Kopie des aktiven Aussehens. Eingebaute Themes bleiben gleich.
2. Farbzeiger: Klick auf eine Flaeche nennt Text, Hintergrund-Schichten und Linie als Zeilen; auch 3 s verzoegert.
   Loest nie etwas in der App aus.
3. Farbeditor: Flaeche, Farbton, Deckkraft, HEX/RGB/HSL, vorher/jetzt, benutzte Farben, Verknuepfungen, WCAG-Kontrast.
4. Pipette aus dem App-Fenster und vom Bildschirm (macOS `NSColorSampler`, Windows EyeDropper, Linux nur App-Fenster).
5. "Find other items with this color (n)": an-/abwaehlen, gemeinsam aendern, ein Rueckgaengig-Schritt.
6. Farbliste mit Suche und Filtern, Undo/Redo je Zug, "Save as copy", Nachfrage auch beim Beenden.
7. Fenster nach unten vergroesserbar (sichtbarer Griff), merkt sich Groesse und Lage.

Nicht-Ziele: Export/Import und Settings-Sync eigener Themes, Radien/Abstaende/Schriften bearbeiten, Live-Vorschau in
abgeloesten Editor-Fenstern (sie lesen das gespeicherte Theme beim Oeffnen), Ablauf ueber MCP oder Agenten.

## 2. Wege (Approaches)

| Weg                                                        | Vorteil                                                                             | Nachteil                                                                      |
| ---------------------------------------------------------- | ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| **A Zweites Tauri-Fenster, Rust leitet weiter (gewaehlt)** | App bleibt ganz sichtbar; Rechte je Fenster ueber Tauri-ACL; erprobt in der Vorlage | zwei WebViews, Nachrichtenvertrag                                             |
| B Schwebendes Panel im Hauptfenster                        | kein IPC                                                                            | verdeckt die App, liegt in den Farben, die es aendert, und im Weg des Zeigers |
| C Ausbau der Seite Settings > Color Scheme                 | wenig Neues                                                                         | modaler Dialog verdeckt die App, kennt nur 34 Tokens                          |

## 3. Entscheidungen

- **E1 Umfang eines eigenen Themes:** alle Farb-Tokens (`--dc-*`, `--ed-*`, `--syn-*`, `--term-*`) aus `themes.css` ausser
  `--dc-project-accent` (gehoert dem Projekt) und Schatten. Es erscheint in der Theme- und in der Schema-Auswahl;
  Mischen bleibt moeglich (als IDE-Theme wirken `--dc-*`, als Schema der Rest).
- **E2 Form:** `UserTheme { id: "user-<slug>", name, baseThemeId, baseSchemeId, tokens }`. `data-dc-theme` und
  `data-ed-scheme` behalten die Ids der Basis: Radien, Abstaende, Schatten und Modus kommen weiter von dort.
- **E3 Anwenden:** `ThemeService` schreibt ein `<style id="dc-user-theme">` und setzt `data-dc-user-theme`. Farben gehen
  nur ueber diesen Weg ins DOM, nach derselben Pruefung wie in Rust (Farbe, `var()` auf ein Farb-Token oder
  `color-mix(in srgb, X n%, Y)`). `data-dc-look` zaehlt bei jeder Aenderung hoch - daran merken die gemalten Flaechen
  (Terminal, Minimap, Architektur-Graph, Flamegraph), dass sie neu zeichnen muessen.
- **E4 Bedienhilfen gewinnen:** Farbfehlsicht, Kontrast-Scrollleisten, anderer Tool-Fenster-Hintergrund und
  "Dateifarben aus" stehen in `themes.css` ein zweites Mal mit `!important` fuer `[data-dc-user-theme]`.
- **E5 Vorschau** ist dasselbe Stylesheet mit `!important`: sie liegt auch ueber den Inline-Farben von Settings > Color
  Scheme und Version Control. Gespeicherte Themes ohne `!important` - dort gewinnen spaetere Inline-Farben wieder.
- **E6 Ausgangsfarben:** Rohwerte (mit Verknuepfungen) aus den geladenen Stylesheets (`CSSRule.selectorText` passt auf
  `<html>`, hoechste Spezifitaet, letzte Regel), ohne die Regeln der Bedienhilfen; darueber die Farben aus Settings.
  So gibt es keine zweite Liste der eingebauten Farben. Die Token-Liste selbst (Name, Gruppe, Bezeichnung) steht in
  `tokens.ts`; ein Test vergleicht sie mit `themes.css`.
- **E7 Nach dem Speichern** ist das Theme als IDE-Theme und Schema gewaehlt. Aus den aktiven Color-Scheme-Overrides faellt
  der Vordergrund der Tokens weg, die das Theme kennt (Fett/Kursiv bleibt); benannte eigene Schemata bleiben unberuehrt.
  Dateifarben aus Version Control fallen nur weg, wenn sie im Editor geaendert wurden.
- **E8 Speicherort:** `user_themes.json` im App-Ordner, Schema 1, atomar, Pruefung in `dc-core`; kaputte Datei wird
  `.bad`. Spiegel in localStorage, damit das Theme schon vor der ersten Zeichnung gilt. Hoechstens 100 Themes.
- **E9 Unbekannte Ids:** Rust laesst `user-*` in `AppearanceSettings` stehen (Form geprueft); das Frontend faellt auf das
  Standard-Theme zurueck. Settings-Sync schreibt statt der eigenen Id die Basis.
- **E10 Verwaltung:** Umbenennen und Loeschen in Settings > Appearance; Loeschen fragt nach, aktive Auswahl faellt auf die
  Basis zurueck.
- **E11 Entwurf lebt im Zweitfenster**, samt Verlauf. Das Hauptfenster wendet an und speichert als einziges.
  Nachrichten sind typisiert (ts-rs) und begrenzt, unbekannte Felder verboten, nie geloggt. Je Richtung ist nur eine
  unterwegs; wartende Farbaenderungen werden zusammengelegt.
- **E12 Rechte:** eigenes Capability `theme-studio` mit genau sechs App-Commands, ohne `core:default`. Oeffnen und Senden
  ans Studio darf nur `main`.
- **E13 Beenden:** `Cmd+Q` ist ein eigener Menuepunkt (`app.quit`) statt `terminate:` und fragt nacheinander Studio und
  ungespeicherte Dateien. Beenden ueber Dock oder Abmelden geht weiter am Dialog vorbei (Grenze von tao).
  Eine offene Frage haelt jeden weiteren Versuch zurueck. Seiten melden, dass sie die Frage gehoert haben (`asked`,
  `close_request_heard`); nur wer 5 s lang nicht reagiert (abgestuerzt, haengt), wird beim naechsten Versuch uebergangen.
- **E14 Fokus:** Hat das Studio den Fokus, verwirft Rust alle Menue-Aktionen ausser `app.quit`.
- **E15 Zeiger:** Marker-Stylesheet wird per `disabled` geschaltet, nie ueber Klasse oder Style an `<html>` (dort haengen
  MutationObserver). Er liest nur berechnete Stile. Gemalte Flaechen nennen ihre Tokens in `data-theme-tokens`.
- **E16 Aussehen des Studios:** fest hell oder dunkel (Islands), nach dem Modus der Basis, nie nach dem Entwurf.
- **E17 Theme-Wechsel waehrend das Studio offen ist:** ohne Aenderungen folgt das Studio; mit Aenderungen bleibt der Entwurf
  sichtbar und ein Hinweis sagt es.
- **E18 Browser-Modus:** ohne Tauri oeffnet `window.open` das Studio, `BroadcastChannel` ersetzt das Relay (Entwicklung, E2E).
- **E19 Dateien ablegen:** Oberflaeche in `packages/ide-workbench/src/theme-studio/`, reine Farblogik in
  `packages/ui-kit/src/theme/`, Rust in `crates/dc-core/src/theme_studio/` und `user_themes.rs`. Alles vom Studio ist lazy.

## 4. Fensteraufbau (380 x 960, mindestens 340 x 520)

    Name  [Darcula (2)        ]
    Copy of "Darcula" - built-in themes stay unchanged
    [+ Pointer  key] [3 s]              [! 4] [undo] [redo]
    -------------------------------------------------------
    At this spot: Text / Background / Line
    Farbe: Name, Verknuepfung, Flaeche, Streifen, HEX/RGB/HSL,
           Pipetten, benutzte Farben, Kontrast, Reset / Show
    Search colors ... All | Changed | Contrast, Gruppen
    -------------------------------------------------------
    3 changes        Reset all
                         [Cancel] [As copy] [Save as copy]
                          ======

Hauptknopf rechts und Vorgabe, "Cancel" solange etwas verworfen wuerde. Beim Ziehen verrutscht nichts.

## 5. Vertraege

Rust `dc_core::theme_studio::messages` (ts-rs-Export nach `packages/tauri-adapters/src/generated`):
`StudioMsg` = draft | patch | pick | editing | flash | save | asked | keepOpen | end;
`HostMsg` = init | pickState | picked | saved | saveFailed | language;
`RelayEvent` = peerReady | peerClosed | closeRequested | studioFocus | studio | host.
Grenzen: 200 Tokens, Wert 120 Zeichen, Name 80, 16 Treffer, Verzoegerung 10 s.

Commands: `load_user_themes`, `save_user_theme`, `delete_user_theme`, `theme_studio_open`, `theme_studio_host_send`
(Hauptfenster); `theme_studio_subscribe`, `_send`, `_focus_main`, `_set_height`, `_pick_screen_color`, `_close` (Studio,
die ersten beiden der Kernliste auch `main`). `editor-tab-*` darf nur `load_user_themes`.

## 6. Pruefung

Rust: Relay, Grenzen, Datei (kaputt, zu gross, gleichzeitige Schreiber), Lage, Beenden-Entscheidung. Vitest: Farblogik,
Verlauf, Sonde (jsdom), Host, Store, Fenster-Komponenten. Playwright `web`: Studio-Kernwege in zwei Seiten.
Desktop-E2E bzw. echte App unter macOS: Oeffnen, Vorschau, Speichern, Nachfrage beim Beenden.
Nur im echten Fenster abnehmbar: Ziehgefuehl, Bildschirm-Pipette, Windows, Linux.
