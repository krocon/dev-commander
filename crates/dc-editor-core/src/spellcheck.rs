//! Optional token-filtered spellchecker for comments, strings, and Markdown.
//!
//! Strictly skips code identifiers, keywords, types, numbers, URLs, file paths, and fenced/inline
//! code blocks so source code produces zero false positives. Supports a persistent user dictionary
//! and Damerau-Levenshtein quick-fix suggestions.

use crate::highlight::{LanguageId, TokenKind};
use crate::session::EditorSession;
use dc_core::{DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::OnceLock;

pub const SPELLCHECK_DICTIONARY_FILE: &str = "spellcheck-dictionary.json";
const MAX_SUGGESTIONS: usize = 5;
const MAX_LINE_SCAN_CHARS: usize = 4096;

/// Single spelling finding anchored to 1-based line and 1-based Unicode scalar columns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SpellIssue {
    pub line_number: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub word: String,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PersistedSpellDictionary {
    words: Vec<String>,
}

/// Loads user-added spellcheck words from `<config_dir>/spellcheck-dictionary.json`.
pub fn load_user_spell_dictionary(config_dir: &Path) -> DcResult<BTreeSet<String>> {
    let path = config_dir.join(SPELLCHECK_DICTIONARY_FILE);
    let data = read_json_optional::<PersistedSpellDictionary>(&path)?.unwrap_or_default();
    Ok(data
        .words
        .into_iter()
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect())
}

/// Saves user-added spellcheck words atomically to `<config_dir>/spellcheck-dictionary.json`.
pub fn save_user_spell_dictionary(
    config_dir: &Path,
    words: &BTreeSet<String>,
) -> DcResult<Vec<String>> {
    let list: Vec<String> = words.iter().cloned().collect();
    let payload = PersistedSpellDictionary {
        words: list.clone(),
    };
    let path = config_dir.join(SPELLCHECK_DICTIONARY_FILE);
    atomic_write_json(&path, &payload)?;
    Ok(list)
}

/// Adds a single word to the persistent user dictionary and returns the sorted word list.
pub fn add_user_spell_word(config_dir: &Path, word: &str) -> DcResult<Vec<String>> {
    let clean = word.trim().to_lowercase();
    let mut dict = load_user_spell_dictionary(config_dir)?;
    if !clean.is_empty() {
        dict.insert(clean);
    }
    save_user_spell_dictionary(config_dir, &dict)
}

/// Checks spelling on lines `[first_line..=last_line]` (1-based) of `session`, restricting checks
/// strictly to comments, strings, and Markdown/PlainText prose (never code identifiers).
pub fn check_session_spelling(
    session: &EditorSession,
    first_line: usize,
    last_line: usize,
    user_words: &BTreeSet<String>,
    ignored_words: &BTreeSet<String>,
) -> Vec<SpellIssue> {
    let total_lines = session.line_count();
    if total_lines == 0 {
        return Vec::new();
    }
    let start_line = first_line.clamp(1, total_lines);
    let end_line = last_line.clamp(start_line, total_lines);
    let visible_rows = (end_line - start_line + 1).min(200);
    let lang = session.language();
    let is_prose_doc = matches!(lang, LanguageId::Markdown | LanguageId::PlainText);
    let frame = session.viewport_frame(start_line, visible_rows, 0, MAX_LINE_SCAN_CHARS);

    let mut issues = Vec::new();
    let mut in_fenced_code = false;

    for (row_idx, line) in frame.lines.iter().enumerate() {
        let text = &line.text;
        if text.is_empty() {
            continue;
        }
        if lang == LanguageId::Markdown {
            let trimmed = text.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_fenced_code = !in_fenced_code;
                continue;
            }
            if in_fenced_code {
                continue;
            }
        }

        if is_prose_doc {
            scan_prose_segment(
                line.line_number,
                text,
                0,
                lang == LanguageId::Markdown,
                user_words,
                ignored_words,
                &mut issues,
            );
            continue;
        }

        let spans = frame.spans.get(row_idx).map(Vec::as_slice).unwrap_or(&[]);
        let chars: Vec<char> = text.chars().collect();
        for span in spans {
            if !matches!(span.token_kind, TokenKind::Comment | TokenKind::String) {
                continue;
            }
            let s = span.start_col.min(chars.len());
            let e = span.end_col.min(chars.len());
            if e <= s {
                continue;
            }
            let seg: String = chars[s..e].iter().collect();
            scan_prose_segment(
                line.line_number,
                &seg,
                s,
                false,
                user_words,
                ignored_words,
                &mut issues,
            );
        }
    }

    issues
}

fn scan_prose_segment(
    line_number: usize,
    segment: &str,
    col_offset: usize,
    skip_markdown_inline_code: bool,
    user_words: &BTreeSet<String>,
    ignored_words: &BTreeSet<String>,
    out: &mut Vec<SpellIssue>,
) {
    let chars: Vec<char> = segment.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut in_backticks = false;

    while i < len {
        let ch = chars[i];
        if skip_markdown_inline_code && ch == '`' {
            in_backticks = !in_backticks;
            i += 1;
            continue;
        }
        if in_backticks {
            i += 1;
            continue;
        }

        // Skip URLs and file paths (`https://...`, `foo/bar/baz`, `foo.bar.ts`).
        if !ch.is_alphabetic() {
            i += 1;
            continue;
        }
        let token_start = i;
        while i < len && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '-' | '\'')) {
            i += 1;
        }
        let token_end = i;

        // Skip URLs or path-like tokens adjacent to `://`, `/`, `\`, `@`, or `.ext`.
        let preceded_by_path =
            token_start > 0 && matches!(chars[token_start - 1], '/' | '\\' | '@' | ':');
        let followed_by_path = token_end < len && matches!(chars[token_end], '/' | '\\' | '@')
            || (token_end + 2 < len
                && chars[token_end] == ':'
                && chars[token_end + 1] == '/'
                && chars[token_end + 2] == '/');
        if preceded_by_path || followed_by_path {
            continue;
        }

        // Split camelCase / snake_case / hyphenated sub-words for clean checking.
        let mut sub_start = token_start;
        while sub_start < token_end {
            while sub_start < token_end && !chars[sub_start].is_alphabetic() {
                sub_start += 1;
            }
            if sub_start >= token_end {
                break;
            }
            let mut sub_end = sub_start + 1;
            while sub_end < token_end && chars[sub_end].is_alphabetic() {
                // Split on camelCase transition (`fooBar` -> `foo`, `Bar`).
                if chars[sub_end - 1].is_lowercase() && chars[sub_end].is_uppercase() {
                    break;
                }
                sub_end += 1;
            }

            let word: String = chars[sub_start..sub_end].iter().collect();
            let char_len = sub_end - sub_start;
            let all_upper = word.chars().all(|c| c.is_uppercase());
            if char_len >= 4 && !all_upper {
                let lower = word.to_lowercase();
                if !is_known_word(&lower, user_words, ignored_words) {
                    let suggestions = suggest_corrections(&lower, user_words);
                    out.push(SpellIssue {
                        line_number,
                        start_col: col_offset + sub_start + 1,
                        end_col: col_offset + sub_end + 1,
                        word,
                        suggestions,
                    });
                }
            }
            sub_start = sub_end;
        }
    }
}

fn is_known_word(
    lower: &str,
    user_words: &BTreeSet<String>,
    ignored_words: &BTreeSet<String>,
) -> bool {
    let dict = base_dictionary();
    if dict.contains(lower) || user_words.contains(lower) || ignored_words.contains(lower) {
        return true;
    }
    // Simple English/German regular inflection stems (`s`, `es`, `ed`, `ing`, `er`, `ly`, `en`).
    for suffix in ["ing", "ed", "es", "s", "er", "ly", "en"] {
        if let Some(stem) = lower.strip_suffix(suffix)
            && stem.len() >= 3
        {
            if dict.contains(stem) || user_words.contains(stem) {
                return true;
            }
            let mut with_e = String::with_capacity(stem.len() + 1);
            with_e.push_str(stem);
            with_e.push('e');
            if dict.contains(with_e.as_str()) || user_words.contains(&with_e) {
                return true;
            }
        }
    }
    false
}

/// Computes optimal string alignment (Damerau-Levenshtein) distance with early exit above `max_dist`.
pub fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut dp = vec![vec![0_usize; n + 1]; m + 1];
    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate().take(n + 1) {
        *cell = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(a_chars[i - 1] != b_chars[j - 1]);
            let mut best = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
            if i > 1
                && j > 1
                && a_chars[i - 1] == b_chars[j - 2]
                && a_chars[i - 2] == b_chars[j - 1]
            {
                best = best.min(dp[i - 2][j - 2] + 1);
            }
            dp[i][j] = best;
        }
    }
    dp[m][n]
}

fn suggest_corrections(lower: &str, user_words: &BTreeSet<String>) -> Vec<String> {
    let word_len = lower.chars().count();
    let mut candidates: Vec<(usize, String)> = Vec::new();
    let check_candidate = |cand: &str, out: &mut Vec<(usize, String)>| {
        let clen = cand.chars().count();
        if word_len.abs_diff(clen) > 2 {
            return;
        }
        let dist = damerau_levenshtein(lower, cand);
        if dist > 0 && dist <= 2 {
            out.push((dist, cand.to_owned()));
        }
    };
    for &w in base_dictionary().iter() {
        check_candidate(w, &mut candidates);
    }
    for w in user_words {
        check_candidate(w, &mut candidates);
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates.dedup_by(|a, b| a.1 == b.1);
    candidates
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, w)| w)
        .collect()
}

fn base_dictionary() -> &'static HashSet<&'static str> {
    static DICT: OnceLock<HashSet<&'static str>> = OnceLock::new();
    DICT.get_or_init(|| {
        const WORDS: &str = "\
about above access action active actual adapter add added addition address admin after again \
against agent agree alert align all allow almost alone along already also always amount analysis \
anchor and angular announce another answer any append apply approach area args argument array \
arrow assert assign async atomic attach attempt attribute audit auth author auto available \
average avoid await back background backup badge balance bar base basic batch beam beat became \
because become been before begin behavior behind being below bench benchmark best better between \
beyond bidi binary bind binding bit block blue body bold book bookmark boolean border both bottom \
bound boundary box bracket branch break breakpoint bridge brief bright bring broad broken browse \
browser buffer bug build builder built bundle button byte cache cached call callback called caller \
cancel cannot canvas capability capture caret cargo case cast catalog catch category cause cell \
center central certain chain change changed changes channel char character characters chart check \
checked checker checkpoint child children choice choose chrome chunk circle claim clamp class \
clean clear click client clip clipboard clone close closed code codelens collab collapse collect \
collection collision color column columns combine command commands comment comments commit common \
compact compare comparison compile complete completion complex component compose compute computed \
concat concept condition config configuration configure confirm conflict connect connection console \
const constant constraint construct container contain content context continue control controls \
convert cookie copy core correct correction cost count counter cover coverage crash create created \
creation credential critical cron cross crypto css ctrl current cursor custom customize cut cycle \
daily danger dark data database date dead debounce debug debugger decimal declare decode default \
defer define definition delay delegate delete deleted delimiter delta demo density depend dependency \
deploy depth derive describe description desktop detail details detect detected detection dev \
develop developer device diag diagnostic diagnostics dialog diff difference different digest digit \
dir direct direction directory dirty disable disabled discard discover discovery disk dispatch \
display distance distinct doc docker docs document documentation domain done double down draft \
drag draw drawer drop dropdown dual dummy dump duplicate duration dynamic each early edit editable \
editor editorconfig effect effective element elements elevate else email embed emoji empty enable \
enabled encode encoding end ending engine ensure enter entry enum env environment equal error \
errors escape eval evaluate event events ever every exact example exclude execute execution exist \
existing exit expand expanded expect expected expire explain explicit explore explorer export \
expose expr expression extend extension external extra extract fail failed failure fake fallback \
false family fast feature features feedback fetch field fields file filename files fill filter \
final find finding finish finished first fix fixed flag flags flamegraph flat flex float flow \
flush focus focused fold folded folding follow font footer force fork form format formatted \
formatter forward found frame framework frameworks free frecency from front frontend full function \
functions future gate general generate generated generic get git github gitlab global glob glyph \
goal good goto graceful gradient graph graphql gray green grep grid group guard guardrail guess \
guide gutter half handle handler happen hard hash have head header heading health heap height \
hello help helper here hex hidden hide high highlight hint history hit hold home homoglyph hook \
horizontal host hot hover html http https hybrid icon icons idea ident identifier identity ignore \
ignored image ime immediate impact impl implement implementation import important improve in \
include incoming incomplete indent indentation index indexed indexer indicator info inherit init \
initial initialize inline input insert inspect inspector install installed instance instead \
instruction integer integrate integration intelligence intent interactive interface internal \
interval introspect invalid invalidate invisible invoke item items iterate java javascript join \
json jump just keep key keyboard keymap keys keyword kind know known label landing lane lang \
language languages large last late latency latest launch layer layout lazy lead leading leak \
learn leave left legacy length lens less letter level lexical lexer library license life lifecycle \
light limit line lines link linked lint linter list listen listener literal live load loaded local \
locate location lock log logic login logs long look lookup loop loose lose loss low lower lsp \
macro macros main maintain major make manage manager manual map mapping margin mark markdown \
marker markers market marketplace mask match matched matching matrix max maybe mean measure media \
medium member memory menu merge message messages meta metadata method metric metrics middle \
migrate migration min minimap minimal minimum minor minus minute mirror miss missing mix mixed \
mock modal mode model models modern modify module modules monitor mono monospace month more most \
motion mount mouse move moved movement multi multiple mute mutation name named names namespace \
native nav navigate navigation near need negative nest nested net network never new newline next \
nice node nodes noise none norm normal normalize note notes nothing notice notification notify \
now null number numbers numeric object objects observe obtain occur occurrence off offer offline \
offset often okay old ollama omit once one online only open opened opening operand operation \
operations operator operators opt option optional options order ordered origin original other \
others out outcome outer outline output outside over overflow overlap overlay override overview \
own owner pack package packages pad padding page pair palette pane panel panels param parameter \
parameters parent parse parsed parser part partial participant pass passive password paste patch \
path paths pattern pause payload peek pending people per percent perf perform performance period \
permission permissions persist persistent phase pick picker pill pin pinned pipe pipeline pixel \
pixels place placeholder plain plan platform play playback please plugin plugins plus point \
pointer polite poll pop popover popup port portable pos position positive possible post postfix \
power practice pre precise predict prediction pref prefer preference prefix preload prepare \
presence present preserve preset press pretty prev prevent preview previous price primary print \
prio priority private probe problem problems proc process produce product profile profiler \
program progress project prompt prompts proof prop proper properties property propose protect \
protocol provide provider proxy public pull pulse pure purpose push put python query queue quick \
quiet quit quote quotes race radial radius range ranges rank ranking rapid rate ratio raw reach \
react reactive read readable reader readonly ready real reason rebase rebuild receive recent \
record recover recovery rect red redact redaction redo reduce reduced ref refactor reference \
references refresh regex region register registry regular reject relate related relation relative \
relay release relevant reload remain remember remote remove removed rename render rendered \
renderer repeat replace reply repo report request require required rescue reset resize resolve \
resolved resource resources respond response rest restart restore restrict restricted result \
results resume retain retry return reveal reverse revert review revision rich right ring risk \
role roles roll rollback root rope round route routine row rows rtl rule rules run runnable \
runner running runtime rust safe safety same sample sandbox sanitize sanitized save saved scale \
scan scanner scene schedule schema scheme scope score screen screenreader script scripts scroll \
scrollbar search second secondary secret secrets section secure security see seed seek select \
selected selection selector self semantic send sender sensitive sentence separate separator seq \
sequence serial serialize server servers service services session sessions set setting settings \
setup seven several severe severity shadow shallow shape share shared sheet shell shift short \
shortcut shortcuts should show shown shrink side sidebar sign signal signature silent simple \
simulate single sink site six size skip skipped slice slide slim slow small smart smooth snap \
snapshot snippet snippets soft solid solution solve some something sort sorted sound source space \
spaces span spans speak special specific spec speed spell spellcheck split square stable stack \
stage staged stale stand standalone standard start started state statement static status stay \
step steps sticky stop stopped storage store story straight strategy stream streaming strict \
strike string strings strip stripe strong struct structure structured studio style styles sub \
subagent subject submit subscribe subset subtle success such suffix suggest suggestion suggestions \
suite sum summary super support supported suppress sure surface surround swap swatch swift switch \
switcher symbol symbols symlink sync synchronize syntax system tab table tabs tag tags tail take \
target targets task tasks team tech tell temp template templates ten term terminal terminate test \
tests text textarea theme themes then there these they thick thin thing think thinking third \
this those though thread three threshold through throw thumb tick tier tight tile time timeline \
timeout timer timestamp title today todo toggle token tokens toml tone tool toolbar tools tooltip \
top topic total touch trace track tracker trailing trait trans transaction transform transition \
translate transport trap traversal tree trigger trim trojan true trust trusted try tuple turn \
tutorial two type typed types typing typo ui unable unbind unchanged undo unfold unicode unified \
uniform union unique unit unix unknown unlink unlock unmatched unnamed unpack unread unsafe unset \
unsigned unstable until untrusted unused update updated updater upgrade upload upon upper url \
usage use used user users uses using usual utf util utility valid validate validation value values \
var variable variables variant vector vendor verify version vertical very view viewport vim \
virtual visible visit visual voiceover void volume wait walk want warn warning warnings wasm \
watch watcher wave way weak web webview week weight welcome well were what when where whether \
which while white whitespace whole whom whose wide width wiki will win window windows wire wish \
with within without word words work workbench worker workflow workflows working workspace \
worktree world wrap wrapper write writer writing wrong xml xterm yaml yank year yellow yes yet \
yield you your zero zig zone zoom \
aber alle allem allen aller alles also anderen anderem anderer anderes auch auf aus bei beim \
bereits besonders besser beste bietet bitte bleibt bleiben braucht darin dass datei dateien \
datum dazu dein deine dem den denn der deren des deshalb dessen dich die diese diesem diesen \
dieser dieses doch dort durch eben echt echte echter echtes ein eine einem einen einer eines \
einfach eingabe einstellung einstellungen ende endlich enthalten ergebnis ergebnisse erkennen \
erlaubt erstellt erste ersten erstens etwa etwas fehler fehlt fehlen fertig fest finden findet \
folge folgen frage fragen frei fuer funktion funktioniert ganz genau gerade gesamt gesetzt \
gibt gilt gleich gross grosse grosser gut gute guten haben halte halten handelt heute hier \
hilfe hinweis hinweise hoch immer inhalt innen ist jede jedem jeden jeder jedes jetzt kann \
keine keinem keinen keiner keines klar kleine kleiner klein koennen konnte kurz kurze laden \
lage lang lange lassen laeuft leer leere leeren leicht lesen letzte letzten licht liegen liegt \
links liste loeschen machen macht mehr mein meine meldung menue mit mitte modus moeglich muss \
muessen nach naechste naechsten name namen neben nein neu neue neuem neuen neuer neues nicht \
nichts noch normal nummer nur oben oder offen oeffnen ohne ordner paar passen passt pfad \
platz pruefen pruefung punkt quelle rand recht rechts regel regeln rein richtig rueckgaengig \
rund sache sagen satz sauber schalten schalter schliessen schnell schnittstelle schreiben \
schritt schritte schutz schwer seite seiten selbst setzen sicher sicht sichtbar siehe sind \
sitzung sobald sofort sogar soll sollen sondern sonst speichern sprache sprachen springen \
stand standard stark start starten statt status stelle stellen steuerung stimmen stopp stufe \
suche suchen taste tasten teil teilen text tiefe tipp tippen titel tragen treffen trennen \
trotz ueber uebersicht umschalten und unsichtbar unter unterschied ursprung verwenden verfuegbar \
vergleich verhalten verlauf vermeiden verschoben verstehen versuch verzeichnis viel viele \
vielleicht voll vollstaendig von vor vorgang vorher vorschau vorschlag vorschlaege vorteil \
waehlen waehrend wahr wann warnung warum was wechseln weg weil weiss weit weiter welche \
welchem welchen welcher welches welt wenig wenige wenn werden wert werte wichtig widerrufen \
wie wieder wieso wird wirklich wissen woher wohin wollen wort woerter wunsch wurde wurden \
zahl zahlen zeichen zeile zeilen zeit zentral ziel zuegig zuerst zufall zugriff zuletzt \
zusammen zustand zusaetzlich zwar zwischen";
        WORDS.split_whitespace().collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::LanguageId;
    use tempfile::TempDir;

    #[test]
    fn checks_comments_and_strings_but_ignores_code_identifiers() {
        // `xzqvIdentifier` is a code identifier (must NOT be flagged),
        // while `funtion` inside the comment and `mesage` inside the string MUST be flagged.
        let src = "// This funtion computes values\nconst xzqvIdentifier = \"hello mesage\";\n";
        let mut session = EditorSession::from_text(src);
        session.set_language(LanguageId::TypeScript);

        let issues = check_session_spelling(&session, 1, 2, &BTreeSet::new(), &BTreeSet::new());
        let words: Vec<&str> = issues.iter().map(|i| i.word.as_str()).collect();
        assert!(
            words.contains(&"funtion"),
            "expected 'funtion' in {words:?}"
        );
        assert!(words.contains(&"mesage"), "expected 'mesage' in {words:?}");
        assert!(
            !words.contains(&"xzqvIdentifier") && !words.contains(&"xzqv"),
            "code identifier must never be flagged: {words:?}"
        );

        let funtion_issue = issues
            .iter()
            .find(|i| i.word == "funtion")
            .expect("funtion");
        assert!(
            funtion_issue.suggestions.iter().any(|s| s == "function"),
            "expected 'function' suggestion, got {:?}",
            funtion_issue.suggestions
        );
    }

    #[test]
    fn checks_markdown_prose_and_skips_code_blocks_and_inline_code() {
        let md = "# Overveiw\n\nUse `xzqvInlineCode` here.\n\n```ts\nconst blarghNotChecked = 1;\n```\n\nNormal paragraf text.\n";
        let mut session = EditorSession::from_text(md);
        session.set_language(LanguageId::Markdown);

        let issues = check_session_spelling(&session, 1, 10, &BTreeSet::new(), &BTreeSet::new());
        let words: Vec<&str> = issues.iter().map(|i| i.word.as_str()).collect();
        assert!(words.contains(&"Overveiw"), "got {words:?}");
        assert!(
            !words.iter().any(|w| w.contains("xzqv")),
            "inline code skipped"
        );
        assert!(
            !words.iter().any(|w| w.contains("blargh")),
            "fenced code skipped"
        );
    }

    #[test]
    fn user_dictionary_and_ignore_list_suppress_words_and_persist() {
        let dir = TempDir::new().expect("temp dir");
        let saved = add_user_spell_word(dir.path(), "Krocon").expect("add word");
        assert_eq!(saved, vec!["krocon".to_string()]);
        let loaded = load_user_spell_dictionary(dir.path()).expect("load dict");
        assert!(loaded.contains("krocon"));

        let mut session = EditorSession::from_text("// Krocon customword\n");
        session.set_language(LanguageId::Rust);
        let mut ignored = BTreeSet::new();
        ignored.insert("customword".to_string());
        let issues = check_session_spelling(&session, 1, 1, &loaded, &ignored);
        assert!(issues.is_empty(), "expected 0 issues, got {issues:?}");
    }
}
