import { I18nCatalog } from '../i18n.models';

/** Prompt 034: Clone Repository dialog, clone errors, clone folder grants. */
export const PL_CLONE_CATALOG: I18nCatalog = {
  'clone.title': 'Klonuj repozytorium',
  'clone.sources': 'Źródła',
  'clone.source.repositoryUrl': 'Adres URL repozytorium',
  'clone.versionControl': 'System kontroli wersji:',
  'clone.versionControlAria': 'System kontroli wersji',
  'clone.url': 'URL:',
  'clone.url.showHistory': 'Pokaż ostatnie adresy URL',
  'clone.url.history': 'Ostatnie adresy URL repozytoriów',
  'clone.url.historyEmpty': 'Brak ostatnich adresów URL',
  'clone.url.clearHistory': 'Wyczyść historię',
  'clone.url.required': 'Wpisz adres URL repozytorium do sklonowania.',
  'clone.url.credentialsWarning':
    'Adres URL zawiera dane logowania. Git zapisuje je w pliku .git/config klonu; zalecamy użycie menedżera poświadczeń lub SSH.',
  'clone.url.unencrypted': 'Połączenie nieszyfrowane: dane są przesyłane bez szyfrowania.',
  'clone.into': 'Klonuj do:',
  'clone.pickDirectory': 'Wybierz folder docelowy klonowania',
  'clone.destination.required': 'Wpisz folder docelowy klonowania.',
  'clone.destination.notEmpty': 'Folder docelowy już istnieje i nie jest pusty.',
  'clone.destination.parentMissing':
    'Folder nadrzędny nie istnieje. Można utworzyć tylko jeden brakujący poziom katalogu.',
  'clone.destination.parentNotWritable': 'Folder nadrzędny nie ma uprawnień do zapisu.',
  'clone.destination.invalid': 'To nie jest prawidłowy folder docelowy.',
  'clone.destination.needsAuthorization':
    'Klonowanie poprosi o zezwolenie na klonowanie do {path}.',
  'clone.shallow.prefix': 'Płytkie klonowanie z historią skróconą do',
  'clone.shallow.suffix': 'commitów',
  'clone.shallow.invalid': 'Wpisz liczbę całkowitą commitów od 1 do 1000000.',
  'clone.progressAria': 'Postęp klonowania',
  'clone.phase.authorizing': 'Oczekiwanie na Twoją zgodę...',
  'clone.phase.connecting': 'Łączenie...',
  'clone.phase.counting': 'Zliczanie obiektów...',
  'clone.phase.compressing': 'Kompresowanie obiektów...',
  'clone.phase.receiving': 'Odbieranie obiektów...',
  'clone.phase.resolving': 'Rozwiązywanie delt...',
  'clone.phase.checkingOut': 'Wypakowywanie plików...',
  'clone.phase.done': 'Gotowe',
  'clone.clone': 'Klonuj',
  'clone.cancelClone': 'Anuluj klonowanie',
  'clone.cancelling': 'Anulowanie...',
  'clone.leftover.changed':
    'Klonowanie zostało zatrzymane. Ścieżka {path} zmieniła się podczas klonowania (np. została zastąpiona dowiązaniem) i pozostała nietknięta.',
  'clone.leftover.foreign':
    'Klonowanie zostało zatrzymane. Folder {path} został zachowany, ponieważ zawiera pliki niepochodzące z tego klonowania.',
  'clone.leftover.changedAfterGitCleanup':
    'Klonowanie nie powiodło się. Ścieżka {path} zmieniła się podczas klonowania (np. została zastąpiona dowiązaniem). Git usunął tam własne pliki po nazwach przed zatrzymaniem; Dev Commander nie wprowadzał dalszych zmian. Sprawdź folder i cel, na który wskazuje.',
  'clone.leftover.failed': 'Klonowanie zostało zatrzymane, ale nie udało się wyczyścić {path}.',
  'clone.cancelled': 'Klonowanie zostało anulowane. Nie pozostawiono żadnych plików.',
  'clone.authorize.declined':
    'Nie udzielono zgody na klonowanie do {path}. Wybierz inny folder lub zezwól po wyświetleniu monitu.',
  'clone.confirmClose.message':
    'Klonowanie wciąż trwa. Anulować je i zamknąć okno dialogowe, czy pozwolić na kontynuację?',
  'clone.confirmClose.cancelAndClose': 'Anuluj klonowanie i zamknij',
  'clone.confirmClose.continue': 'Kontynuuj klonowanie',
  'clone.done.title': 'Repozytorium zostało sklonowane.',
  'clone.done.question':
    'Otworzyć je zamiast bieżącego projektu, czy dołączyć do obszaru roboczego?',
  'clone.done.open': 'Otwórz',
  'clone.done.attach': 'Dołącz do obszaru roboczego',
  'clone.toast.cloned': 'Sklonowano do {path}',
  'clone.failure.authenticationFailed': 'Uwierzytelnianie nie powiodło się',
  'clone.failure.authenticationFailed.hint':
    'Git nie mógł się zalogować. Skonfiguruj menedżer poświadczeń (HTTPS) lub dodaj klucz do agenta SSH, a następnie spróbuj ponownie. Serwisy hostingowe również proszą o logowanie, gdy repozytorium nie istnieje.',
  'clone.failure.hostKeyVerificationFailed': 'Weryfikacja klucza hosta nie powiodła się',
  'clone.failure.hostKeyVerificationFailed.hint':
    'Serwer nie znajduje się w pliku known_hosts lub jego klucz uległ zmianie. Połącz się raz poleceniem ssh w terminalu i zweryfikuj odcisk klucza.',
  'clone.failure.repositoryNotFound': 'Nie znaleziono repozytorium',
  'clone.failure.repositoryNotFound.hint':
    'Sprawdź adres URL. Repozytoria prywatne również zgłaszają ten błąd, jeśli nie masz uprawnień do ich odczytu.',
  'clone.failure.networkUnreachable': 'Serwer jest nieosiągalny',
  'clone.failure.networkUnreachable.hint':
    'Sprawdź nazwę hosta, połączenie sieciowe oraz ewentualne ustawienia serwera proxy.',
  'clone.failure.destinationNotEmpty': 'Folder docelowy nie jest pusty',
  'clone.failure.destinationNotEmpty.hint': 'Wybierz nowy lub pusty folder.',
  'clone.failure.invalidUrl': 'Nieobsługiwany adres URL',
  'clone.failure.invalidUrl.hint':
    'Użyj adresu w formacie https://, ssh://, git:// lub user@host:path.',
  'clone.failure.gitNotInstalled': 'Git nie jest zainstalowany',
  'clone.failure.gitNotInstalled.hint':
    'Zainstaluj Git i upewnij się, że znajduje się w zmiennej PATH.',
  'clone.failure.cancelled': 'Klonowanie anulowane',
  'clone.failure.cancelled.hint': 'Nie pozostawiono żadnych plików.',
  'clone.failure.other': 'Klonowanie nie powiodło się',
  'clone.failure.other.hint': 'Git zwrócił poniższy komunikat.',
  'clone.grants.title': 'Foldery z zezwoleniem na klonowanie',
  'clone.grants.hint':
    'Repozytoria mogą być klonowane do tych folderów (tylko do nowych lub pustych podfolderów). Nie jest to równoznaczne z zaufaniem obszaru roboczego.',
  'clone.grants.empty': 'Żaden folder nie ma jeszcze zezwolenia na klonowanie.',
  'clone.grants.revoke': 'Cofnij zgodę',
  'clone.grants.revokeAria': 'Cofnij zgodę na klonowanie do {path}',
  'project.cloneRepository': 'Klonuj repozytorium...',
  'settings.vcs.cloneDirectory': 'Domyślny katalog klonowania:',
  'settings.vcs.cloneDirectoryPlaceholder':
    'Automatyczny: folder nadrzędny otwartego projektu, w przeciwnym razie ~/DevCommanderProjects',
  'settings.vcs.cloneDirectoryPick': 'Wybierz domyślny katalog klonowania',
  'errors.clone.authenticationFailed': 'Uwierzytelnianie nie powiodło się: {detail}',
  'errors.clone.hostKeyVerificationFailed': 'Weryfikacja klucza hosta nie powiodła się: {detail}',
  'errors.clone.repositoryNotFound': 'Nie znaleziono repozytorium: {detail}',
  'errors.clone.networkUnreachable': 'Serwer jest nieosiągalny: {detail}',
  'errors.clone.destinationNotEmpty': 'Folder docelowy nie jest pusty.',
  'errors.clone.invalidUrl': 'Nieobsługiwany adres URL repozytorium: {detail}',
  'errors.clone.gitNotInstalled':
    'Git nie jest zainstalowany lub nie znajduje się w zmiennej PATH.',
  'errors.clone.cancelled': 'Klonowanie zostało anulowane.',
  'errors.clone.other': 'Klonowanie nie powiodło się: {detail}',
  'errors.clone.destinationNotAuthorized':
    'Klonowanie do {path} nie jest jeszcze dozwolone. Wybierz folder za pomocą przycisku folderu lub zezwól po wyświetleniu monitu.',
  'errors.clone.depth': 'Głębokość płytkiego klonowania musi być liczbą całkowitą od 1 do 1000000.',
  'errors.clone.url.empty': 'Wpisz adres URL repozytorium.',
  'errors.clone.url.tooLong': 'Adres URL repozytorium jest zbyt długi.',
  'errors.clone.url.control': 'Adres URL repozytorium zawiera znaki sterujące.',
  'errors.clone.url.option': "Adres URL repozytorium nie może zaczynać się od '-'.",
  'errors.clone.url.scheme':
    'Klonować można wyłącznie adresy URL https://, http://, ssh://, git:// oraz file://.',
  'errors.clone.url.invalid':
    'To nie jest prawidłowy adres URL repozytorium. Użyj https://, ssh://, user@host:path lub ścieżki bezwzględnej.',
  'errors.clone.url.transport': "Pomocniki transportu Git ('<transport>::') są niedozwolone.",
  'errors.clone.destination.empty': 'Wpisz nazwę folderu.',
  'errors.clone.destination.characters':
    'Nazwa folderu zawiera znaki niedozwolone w niektórych systemach.',
  'errors.clone.destination.trailing': 'Nazwa folderu nie może kończyć się kropką ani spacją.',
  'errors.clone.destination.option': "Nazwa folderu nie może zaczynać się od '-'.",
  'errors.clone.destination.reserved': 'Ta nazwa folderu jest zarezerwowana w systemie Windows.',
  'errors.clone.destination.noHome': 'Twój folder domowy jest nieznany; użyj pełnej ścieżki.',
  'errors.clone.destination.relative': 'Wpisz pełną (bezwzględną) ścieżkę.',
  'errors.clone.destination.traversal': "Ścieżka nie może zawierać segmentów '.' ani '..'.",
  'errors.clone.destination.root': 'Nie można klonować bezpośrednio do katalogu głównego dysku.',
  'errors.clone.destination.parentIsFile': 'Ścieżka nadrzędna jest plikiem, a nie folderem.',
  'errors.clone.destination.parentMissing':
    'Folder nadrzędny nie istnieje. Można utworzyć tylko jeden brakujący poziom katalogu.',
  'errors.clone.destination.parentNotWritable': 'Folder nadrzędny nie ma uprawnień do zapisu.',
  'errors.clone.destination.hidden':
    'Ukryte foldery (nazwy zaczynające się od kropki) nie mogą być celem klonowania.',
  'errors.clone.grant.unavailable':
    'Tego folderu nie można udostępnić do klonowania: musi istnieć lub może brakować tylko jego ostatniego poziomu.',
  'errors.clone.grant.tooBroad':
    'Katalogu głównego systemu plików ani dysku nie można udostępnić do klonowania; wybierz podfolder.',
  'errors.clone.destination.symlink': 'Ścieżka docelowa jest dowiązaniem symbolicznym.',

  // Restpunkt 034: Protect open Onboarding Wizard when opening Clone Repository.
  'clone.confirmCloseOnboarding.title': 'Zamknąć kreator konfiguracji?',
  'clone.confirmCloseOnboarding.message':
    'Kreator konfiguracji jest nadal otwarty. Zamknięcie go w celu otwarcia okna Klonuj repozytorium spowoduje odrzucenie niezapisanych danych w kreatorze (takich jak wybór układu klawiszy czy szkic klucza API). Kreator można otworzyć ponownie później.',
  'clone.confirmCloseOnboarding.cancel': 'Anuluj',
  'clone.confirmCloseOnboarding.confirm': 'Zamknij kreator i klonuj',
};
