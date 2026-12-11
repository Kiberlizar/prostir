# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# Teksty Prostir po polsku: jeden plik dla aplikacji na komputerze, okna ustawień i
# aplikacji w goglach. Czego tu brakuje, jest brane z en.ftl.

language-name = Polski

### PC app

## Texts with a count in them: the word takes the plural form the count needs

pc-limit-monitors = Najwyżej { $n } { $n ->
    [one] monitor
    [few] monitory
    [many] monitorów
   *[other] monitora
}
pc-limit-windows = Najwyżej { $n } { $n ->
    [one] okno
    [few] okna
    [many] okien
   *[other] okna
}
pc-limit-physical = Najwyżej { $n } { $n ->
    [one] ekran komputera
    [few] ekrany komputera
    [many] ekranów komputera
   *[other] ekranu komputera
}
pc-quality-custom = Własna: { $n } Mbit/s
pc-limit-streams = Najwyżej { $n } { $n ->
    [one] ekran
    [few] ekrany
    [many] ekranów
   *[other] ekranu
} łącznie

## src/ctl.rs

pc-ctl-waiting-for-the-headset-asleep = Oczekiwanie na gogle (uśpione)
# $port (Number): the port Prostir listens on
pc-ctl-port-taken = Nie działa: port { $port } jest zajęty przez inny program
pc-ctl-not-running = Nie działa
# $why: what the system said
pc-ctl-no-session-bus = Brak magistrali sesji: { $why }
pc-ctl-prostir-is-not-running = Prostir nie działa
pc-ctl-no-answer-in-time = Przekroczono czas oczekiwania na odpowiedź
# $path: the file the picture is in
pc-ctl-saved-whole = Zapisano: { $path } (cały pulpit)
pc-ctl-saved = Zapisano: { $path }
# $id (Number): the new monitor's id
pc-ctl-added-id = Dodano, id { $id }
# $n (Number): seconds left
pc-ctl-pairing-is-open-for = Parowanie jest otwarte jeszcze { $n } s
pc-ctl-done = Gotowe
pc-ctl-yes = tak
pc-ctl-no = nie
pc-ctl-not-asked-yet = jeszcze nie zapytano
pc-ctl-unknown = nieznane
pc-ctl-not-available = niedostępne
pc-ctl-on = włączone
pc-ctl-off = wyłączone
# $name: the headset's name, $via: USB or Wi-Fi, $n (Number): its virtual monitors
pc-ctl-connected = Połączono: { $name } ({ $via }), monitory: { $n }
pc-ctl-connected-taken-off = Połączono: { $name } ({ $via }, zdjęte), monitory: { $n }
# $n (Number): the virtual monitors kept
pc-ctl-waiting-for-the-headset-monitors = Oczekiwanie na gogle, zachowane monitory: { $n }
pc-ctl-waiting-for-a-headset = Oczekiwanie na gogle
# $interface: the network interface, like wlp3s0
pc-ctl-power-saving-is-on-for-this = Oszczędzanie energii jest włączone dla Wi-Fi tego komputera ({ $interface }): może opóźniać obraz o dziesiątki ms. Pomaga kabel albo `nmcli connection modify <połączenie> 802-11-wireless.powersave 2`
pc-ctl-monitor = monitor
pc-ctl-pc-display = ekran komputera
pc-ctl-window = okno
# The state of a display in `monitor list`.
# $state: starting, running, failed, absent, kept, paused or other
# $shown: yes or no for a display of the PC, none for any other
# $primary: yes or no
pc-ctl-display-state = { $state ->
    [starting] uruchamianie
    [running] działa
    [failed] błąd
    [absent] niepodłączony
    [kept] zachowany dla gogli
    [paused] wstrzymany
   *[other] { "" }
}{ $shown ->
    [yes] , widoczny
    [no] , ukryty
   *[none] { "" }
}{ $primary ->
    [yes] , główny
   *[no] { "" }
}
# What a display's encoder made, in `monitor list`; each a number with one decimal.
# $fps: frames a second, $repeats: of them repeated, $mbit: the bitrate, $encode: the time to encode a frame, $max: the longest
pc-ctl-stats = { $fps } klatek/s ({ $repeats } powtórzonych), { $mbit } Mbit/s, kodowanie { $encode } ms (maks. { $max })
# A headset in `headsets`.
# $role: guest or main, $input: yes or no (the mouse and keyboard are allowed), $connected: yes or no
pc-ctl-headset-state = { $role ->
    [guest] gościnne
   *[main] główne
}{ $input ->
    [yes] , mysz i klawiatura
   *[no] { "" }
}{ $connected ->
    [yes] , połączone
   *[no] { "" }
}
pc-ctl-prostir-is-not-running-waiting = Prostir nie działa, oczekiwanie
pc-ctl-prostir-is-running = Prostir działa
# $name: the headset's name, $headset: its key, $via: how it connected
pc-ctl-headset-connected = Gogle połączone: { $name } ({ $headset }, { $via })
# $headset: its key, $reason: why it left
pc-ctl-headset-disconnected = Gogle rozłączone: { $headset } ({ $reason })
pc-ctl-headset-put-on = Gogle założone: { $headset }
pc-ctl-headset-taken-off = Gogle zdjęte: { $headset }
pc-ctl-prostir-did-not-come-on-the = Prostir nie pojawił się na magistrali na czas
# $how: how it ended, like exit status: 1
pc-ctl-prostir-ended-before-it-started = Prostir zakończył się, zanim się uruchomił ({ $how })
# A mistake in the words after `prostir ctl`.
# $what: what was expected, one of the keys below
# $given: yes when $word, what came instead (in quotes), is said, else no
pc-ctl-error-expected = Oczekiwano: { $what ->
    [on-off] on lub off
    [preset] numer presetu
    [preset-range] preset od 0 do 255
    [display] id ekranu
    [mbit] bitrate w Mbit/s
    [metres] liczba metrów
    [monitor] id monitora
    [yaw] kąt w bok, w stopniach
    [pitch] kąt w górę, w stopniach
    [distance] odległość w metrach
    [width] szerokość w metrach
    [pc] numer komputera
    [range-of-pc] numer komputera od 0 do 255
    [seen] numer rozmieszczenia
    [profile] nazwa profilu lub jego numer z menu gogli
    [profile-rename] numer lub nazwa profilu, potem jego nowa nazwa
    [curve] curve flat, gentle lub strong
    [monitor-size] WxH
    [monitor-size-scale] WxH, WxH@1.25 lub WxH@125%
    [monitor-command] monitor list, add WxH, remove ID, retry ID lub primary ID
    [screen] screen show ID lub screen hide ID
    [codec] codec h264, hevc lub auto
    [sound] sound headset lub sound pc
    [forget] gogle (klucz lub nazwa) albo --all
    [input] input on|off HEADSET (klucz lub nazwa)
    [count] yes, no, unasked lub status
   *[place] YAW PITCH, distance METRES lub width METRES
}{ $given ->
    [yes] , a nie { $word }
   *[no] { "" }
}
# $word: what came, in quotes
pc-ctl-error-unexpected = Nieoczekiwane: { $word }
pc-ctl-error-no-command = Brak polecenia { $word }
pc-ctl-error-twice = { $word } podano dwa razy
pc-ctl-error-flags = --cpu działa tylko z codec, --all tylko z forget
# The help of `prostir ctl`: what each command does, beside the command, which stays as it is.
pc-ctl-help-status = co robi Prostir
pc-ctl-help-watch = co się dzieje, po linii na zdarzenie, do Ctrl+C
pc-ctl-help-profile = profil gogli: jego numer z menu gogli albo nazwa
pc-ctl-help-profile-rename = nadaje profilowi N (numer lub nazwa z jednego słowa) nazwę NEW NAME; bez nazwy przywraca numer
pc-ctl-help-curve = krzywizna monitorów w goglach
pc-ctl-help-distance = odległość całego rozmieszczenia
pc-ctl-help-place = ustawia monitor ID w goglach: jego środek YAW stopni w bok (w prawo od 0) i PITCH stopni w górę, jego odległość i szerokość w metrach; pc N: monitor innego komputera, tak jak numeruje go `ctl status --json`; seen N: numer rozmieszczenia, na którym oparte jest polecenie (domyślnie najnowsze)
pc-ctl-help-screenshot = zrzut ekranu monitora: gdzie go zapisano
pc-ctl-help-input = mysz i klawiatura z tych gogli (klucz lub nazwa): dozwolone albo nie
pc-ctl-help-count = wliczaj ten komputer do użytkowników (unasked: zapytaj ponownie)
pc-ctl-help-exit-codes = Kody wyjścia: 0 gotowe, 1 błąd, 2 Prostir nie działa lub gogle nie są połączone, 3 brak odpowiedzi na czas, 64 złe argumenty.

## src/cli.rs

# `prostir --help`
pc-cli-about = Wirtualne monitory dla KDE Plasma i Hyprland, przesyłane do Meta Quest 3
pc-cli-about-long =
    Wirtualne monitory dla KDE Plasma i Hyprland, przesyłane do Meta Quest 3.

    Bez polecenia: otwiera okno ustawień, w razie potrzeby uruchamiając Prostir w tle.
pc-cli-serve = Działaj w tle: czekaj na gogle i obsługuj je (tak uruchamiają go autostart i systemd).
pc-cli-ctl = Zapytaj działający Prostir o coś (`prostir ctl help` wypisuje polecenia).
pc-cli-mcp = To samo przez Model Context Protocol na stdin i stdout, dla agenta (`claude mcp add prostir -- prostir mcp`).

## src/platform/mod.rs

# A monitor given as `-m 2560x1440` or `-m 3840x2160@1.5`
pc-spec-expected = Oczekiwano SZEROKOŚĆxWYSOKOŚĆ, np. 2560x1440, lub SZEROKOŚĆxWYSOKOŚĆ@SKALA, np. 3840x2160@1.5
pc-spec-bad-width = Szerokość nie jest liczbą: { $word }
pc-spec-bad-height = Wysokość nie jest liczbą: { $word }
pc-spec-bad-scale = Skala nie jest liczbą: { $word }
# $w, $h (Number): the size in pixels, $scale (Number): the scale, 1 for 100%
pc-spec-out-of-range = Monitor { $w }x{ $h }@{ $scale } jest poza dozwolonym zakresem

## src/control.rs

pc-control-no-headset-is-connected = Gogle nie są połączone
pc-control-headsets-forgotten-not-saved-title = Nie zapisano sparowanych gogli
pc-control-headsets-forgotten-not-saved = Sparowane gogle zostały zapomniane, ale nie jest to jeszcze zapisane: Prostir ponawia próbę i dopóki się nie uda, po ponownym uruchomieniu znów by im zaufał. Sprawdź, czy na dysku jest miejsce i czy do folderu ustawień można zapisywać

## src/main.rs

pc-main-prostir-in-the-hyprland-config = Prostir w konfiguracji Hyprland
pc-main-change-exec-once-prostir-to-exec = Zmień exec-once = prostir na exec-once = prostir serve: samo prostir otwiera teraz okno ustawień.
pc-main-prostir-is-not-running = Prostir nie działa
# $port (Number): the port Prostir listens on
pc-main-port-taken = Port { $port } jest zajęty przez inny program.
# $why: what the window said
pc-main-window-failed = Okno ustawień zatrzymało się: { $why }
pc-main-a-monitor-or-encoder-stopped = Na komputerze zatrzymał się wirtualny monitor lub koder
pc-main-headsets-not-saved-at-quit = Prostir zakończył działanie, zanim zapisał zmianę w sparowanych goglach: po ponownym uruchomieniu zapomniane gogle mogą znów być zaufane albo gogle mogą znów sterować myszą i klawiaturą. Sprawdź je w oknie Prostir, w sekcji Gogle, po następnym uruchomieniu

## src/platform/linux/tray.rs

pc-tray-headset-taken-off-streaming-paused = Gogle zdjęte, przesyłanie wstrzymane
# $via: how it is connected, USB or Wi-Fi
pc-tray-headset-connected = Gogle połączone ({ $via })
pc-tray-waiting-for-the-headset = Oczekiwanie na gogle…
pc-tray-no-virtual-monitors = Brak wirtualnych monitorów
# $n (Number): how many
pc-tray-virtual-monitors = Wirtualne monitory: { $n }
pc-tray-virtual-monitors-mirror = Wirtualne monitory: { $n }, ekran komputera w goglach
# $code: the code to type in the headset
pc-tray-pairing-code = Kod parowania: { $code }
pc-tray-other-headsets = Inne gogle: { $n }
pc-tray-the-desktop-does-not-respond = Pulpit nie odpowiada
pc-tray-no-access-to-the-desktop = Brak dostępu do pulpitu: zobacz okno ustawień
pc-tray-headset-microphone-no-permission = Mikrofon gogli: brak uprawnień
# $percent (Number): 0 to 100
pc-tray-headset-battery = Bateria gogli: { $percent }%
pc-tray-headset-battery-charging = Bateria gogli: { $percent }%, ładowanie
pc-tray-bring-the-monitors-in-front = Monitory przed siebie
pc-tray-no-limits = Bez limitów
pc-tray-video-quality = Jakość wideo
pc-tray-sharper-text-about-2-ms-more = Ostrzejszy tekst (kodowanie ok. 2 ms dłużej)
pc-tray-count-this-pc-among-users = Wliczaj ten komputer do użytkowników
pc-tray-start-with-the-system = Uruchamiaj z systemem
pc-tray-settings = Ustawienia…
pc-tray-stop-pairing = Zakończ parowanie
pc-tray-pair-a-new-headset = Sparuj nowe gogle
pc-tray-forget-paired-headsets = Zapomnij sparowane gogle
pc-tray-quit = Zakończ
pc-tray-allow-input = Zezwól na sterowanie myszą i klawiaturą: { $name }
pc-tray-quality-economy = Ekonomiczna: 15 Mbit/s
pc-tray-quality-normal = Normalna: 30 Mbit/s
pc-tray-quality-high = Wysoka: 50 Mbit/s
pc-tray-quality-usb-large = Przez USB: { $n } Mbit/s dla monitorów 2560x1440 i większych
# $label: the name of a menu item, $state: `on` or `off`
pc-tray-with-state = { $label }: { $state ->
    [on] włączone
   *[off] wyłączone
}

## src/platform/linux/kde/access.rs

pc-kde-needs-wayland = Prostir wymaga sesji Plasma Wayland, a ta działa na X11. Wyloguj się i na ekranie logowania wybierz „Plasma (Wayland)”.
pc-kde-needs-shortcut-installed = KWin nie daje Prostir dostępu do ekranu, bo żaden skrót aplikacji nie wskazuje tego programu. Zainstaluj Prostir z pakietu (w Nix: nix profile install albo dodaj go do konfiguracji systemu), aby jego skrót istniał, potem wyloguj się i zaloguj raz. Jeśli jest już zainstalowany, wyloguj się i zaloguj raz. Plasma 6.8 lub nowsza nie wymaga skrótu.
# $exe: the path of the program that runs
pc-kde-needs-shortcut-built = KWin nie daje tej kopii Prostir dostępu do ekranu, bo żaden skrót aplikacji jej nie wskazuje. W folderze ze źródłami uruchom: scripts/install-kde-shortcut.sh '{ $exe }' i uruchom Prostir ponownie. Jeśli skrót jest już zainstalowany, wyloguj się i zaloguj raz. Plasma 6.8 lub nowsza nie wymaga skrótu.
# $version: KWin's version, like 6.5.6
pc-kde-version = (KWin { $version })
pc-kde-sandboxed = KWin { $version } nie daje Prostir dostępu do ekranu, bo program działa w piaskownicy (Flatpak lub Snap). Uruchom Prostir z pakietu albo z własnej kompilacji, poza piaskownicą.
pc-kde-not-offered = KWin nie udostępnia Prostir swojego interfejsu screencast. Jeśli Plasma została właśnie zaktualizowana, wyloguj się i zaloguj raz.

## src/platform/linux/sway/mod.rs

pc-sway-no-screencopy = Sway nie pozwala Prostir przechwytywać swoich wyjść (wlr-screencopy), więc nie można pokazać ani wirtualnych monitorów, ani ekranów tego komputera.

## src/platform/linux/gnome/mod.rs

pc-gnome-no-windows = W GNOME okna i fokus wymagają rozszerzenia GNOME Shell, którego ta wersja Prostir nie ma.

## src/platform/linux/desktop.rs

# $desktop: the name of the desktop, like Wayfire
pc-desktop-not-supported-yet = Prostir nie obsługuje jeszcze { $desktop }. Działa w KDE Plasma, GNOME, Hyprland i Sway.

## src/platform/linux/dialogs.rs

pc-dialogs-a-headset-wants-to-connect-type =
    Gogle chcą się połączyć.
    Wpisz kod, który pokazują:
pc-dialogs-code-from-the-headset = { "Kod z gogli: " }

## src/platform/linux/autostart.rs

pc-autostart-starting-with-hyprland = Uruchamianie z Hyprland
pc-autostart-for-prostir-to-wait-for-the = Aby Prostir czekał na gogle po zalogowaniu, dodaj tę linię do konfiguracji Hyprland: exec-once = prostir serve
pc-autostart-starting-with-sway = Uruchamianie z Sway
pc-autostart-add-to-the-sway-config = Aby Prostir czekał na gogle po zalogowaniu, dodaj tę linię do konfiguracji Sway: exec prostir serve

## src/platform/windows/audio.rs

pc-windows-no-sound-to-the-headset-yet = Dźwięk komputera nie trafia jeszcze do gogli w systemie Windows
pc-windows-no-microphone-yet = Mikrofon gogli nie dociera jeszcze do systemu Windows

## src/platform/windows/system.rs

pc-windows-does-not-run-yet = Prostir nie działa jeszcze w systemie Windows
pc-windows-no-screenshots-yet = Zrzuty ekranu nie są jeszcze robione w systemie Windows

## src/platform/windows/watcher.rs

pc-windows-no-system-holds-the-sockets = W systemie Windows żadna usługa systemowa nie przechowuje gniazd Prostir
pc-windows-the-watcher-does-not-run-yet = Obserwator gniazd nie działa jeszcze w systemie Windows

## src/platform/local_api.rs

pc-local-api-prostir-is-quitting = Prostir się zamyka

## src/local.rs

# $max (Number): the longest name, in bytes
pc-local-a-profile-s-name-is-too = Nazwa profilu jest za długa: najwyżej { $max } { $max ->
    [one] bajt
    [few] bajty
    [many] bajtów
   *[other] bajta
}
# $why: what the encoder of the command said
pc-local-the-command-does-not-fit = Polecenie się nie mieści: { $why }
pc-local-it-did-not-work = Nie udało się
pc-local-no-headset-is-connected = Gogle nie są połączone
pc-local-commands-from-the-pc-go-to = Polecenia z komputera trafiają do głównych gogli; połączone są gogle gościnne
pc-local-the-code-six-digits = Kod to sześć cyfr
pc-local-no-headset-is-waiting-for-a = Żadne gogle nie czekają na kod
pc-local-a-screenshot-is-taken-while-the = Zrzut ekranu jest robiony, gdy monitory są na pulpicie
pc-local-no-picture-while-a-pairing-code-is-good = Brak obrazu, dopóki kod parowania jest ważny, bo mógłby go pokazać: spróbuj ponownie po jego użyciu albo po 5 minutach
pc-local-the-monitors-left-the-desktop-before = Monitory opuściły pulpit przed zrobieniem zrzutu ekranu
pc-local-quality-5-to-100-mbit-s = Jakość: od 5 do 100 Mbit/s
pc-local-starting-with-the-session-is-not = Uruchamiania z sesją nie ustawia się stąd na tym komputerze
pc-local-the-headset-microphone-is-switched = Mikrofon gogli przełącza się tylko w goglach
pc-local-monitors-are-placed-while-they-are = Monitory są rozmieszczane, gdy są na pulpicie
pc-local-the-headset-s-volume-is-changed = Głośność gogli zmienia się, gdy są połączone
pc-local-this-headset-s-volume-is-not = Głośność tych gogli nie zmienia się z komputera, tylko ich przyciskami
# $which: the key or name that was asked for
pc-local-no-paired-headset = Brak sparowanych gogli: { $which }
pc-local-several-headsets-have-this-name-give = Kilka gogli ma tę samą nazwę: podaj klucz
pc-local-access-line-mistyped = Linia dostępu tych gogli w headsets.txt ma błąd: najpierw go popraw
pc-local-forgetting-not-saved = Gogle zostały zapomniane, ale nie jest to jeszcze zapisane: Prostir ponawia próbę i dopóki się nie uda, po ponownym uruchomieniu znów by im zaufał. Sprawdź, czy na dysku jest miejsce i czy do folderu ustawień można zapisywać
pc-local-input-off-not-saved = Mysz i klawiatura są wyłączone dla tych gogli, ale nie jest to jeszcze zapisane: Prostir ponawia próbę i dopóki się nie uda, po ponownym uruchomieniu znów będą dozwolone. Sprawdź, czy na dysku jest miejsce i czy do folderu ustawień można zapisywać
pc-local-the-headset-s-system-does-not = System gogli nie pozwala im nagrywać mikrofonu
# $pid (Number): the program's process number
pc-local-prostir-is-already-running-pid = Prostir już działa (proces { $pid }), ale nie na tej magistrali sesji: jego okno otwiera się z sesji, w której go uruchomiono
pc-local-prostir-is-already-running = Prostir już działa, ale nie na tej magistrali sesji: jego okno otwiera się z sesji, w której go uruchomiono
pc-local-this-prostir-was-started-by-another = Ten Prostir został uruchomiony przez inny, który nie znalazł działającego: nie uruchamia kolejnego
pc-local-the-headset-does-not-show-its-arrangement = Gogle nie pokazują komputerowi swojego rozmieszczenia
pc-local-give-both-angles-or-neither = Podaj oba kąty, w bok i w górę, albo żadnego
pc-local-an-angle-is-out-of-range = Kąt w bok mieści się w granicach 180 stopni w każdą stronę, kąt w górę w granicach 90
pc-local-a-length-is-a-number-of-metres = Odległość lub szerokość to liczba metrów większa od 0
pc-local-give-the-angles-a-distance-or-a-width = Nie ma nic do zmiany: podaj kąty, odległość lub szerokość
pc-local-the-arrangement-is-not-the-one-this-went-by = Rozmieszczenie nie jest już tym, na którym oparto to żądanie
pc-local-the-distance-is-outside-what-the-headset-allows = Odległość wykracza poza to, na co pozwalają gogle
pc-local-no-monitors-yet = Komputer nie ma jeszcze monitorów
pc-local-volume-0-to-100 = Głośność to liczba od 0 do 100

## src/pairing.rs

pc-pairing-wrong-pairing-codes = Błędne kody parowania
pc-pairing-someone-typed-wrong-codes-several = Ktoś kilka razy wpisał błędne kody. Nowe próby muszą teraz poczekać.
# $n (Number): minutes
pc-pairing-too-many-wrong-codes-try-again = Za dużo błędnych kodów. Spróbuj ponownie za { $n } min.
pc-pairing-another-headset-is-pairing-with-this = Inne gogle właśnie się parują z tym komputerem. Spróbuj ponownie za minutę.
pc-pairing-pairing-is-not-open-on = Parowanie nie jest otwarte na tym komputerze. Na komputerze otwórz menu Prostir i wybierz „Sparuj nowe gogle”, a potem spróbuj ponownie.
pc-pairing-no-code-was-typed-on-the = Na komputerze nie wpisano kodu
pc-pairing-the-pc-has-no-dialog-for = Komputer nie ma okna na kod. Wybierz „Inaczej: kod na komputerze, wpisz go tutaj”.
pc-pairing-headset = Gogle
pc-pairing-headset-paired = Gogle sparowane
# $name: the headset's name
pc-pairing-can-connect-now = { $name } może się teraz połączyć.
pc-pairing-pairing-a-headset = Parowanie gogli
pc-pairing-type-this-code-in-the-headset = Wpisz ten kod w goglach: { $code }
pc-pairing-update-prostir-on-the-pc = Zaktualizuj Prostir na komputerze
# $headset, $pc: the versions of the app in the headset and on the PC
pc-pairing-the-headset-app-is-newer = Aplikacja w goglach jest nowsza: { $headset }, komputer ma { $pc }. prostir.ishawyha.dev
pc-pairing-update-prostir-in-the-headset = Zaktualizuj Prostir w goglach
pc-pairing-the-headset-app-is-older = Aplikacja w goglach jest starsza: { $headset }, komputer ma { $pc }.
# $pc: the version on the PC; the headset did not say its own
pc-pairing-the-headset-app-is-older-unknown = Aplikacja w goglach jest starsza. Komputer ma { $pc }.
pc-pairing-the-headset-and-pc-builds-are = Kompilacje w goglach i na komputerze pochodzą z różnych wersji gałęzi
pc-pairing-the-headset-has = Gogle mają { $headset }, komputer ma { $pc }. Zaktualizuj oba urządzenia.

## src/sessions.rs

pc-sessions-this-pc-no-longer-trusts-this = Ten komputer nie ufa już tym goglom. Sparuj je ponownie.
pc-sessions-another-headset-is-already-connected = Inne gogle są już połączone z tym komputerem.

## src/session/mod.rs

# $percent (Number): 0 to 100
pc-session-headset-battery = Bateria gogli: { $percent }%.
pc-session-the-headset-battery-is-low = Bateria gogli jest słaba
pc-session-the-headset-takes-no-commands = Gogle nie przyjmują poleceń
pc-session-the-headset-does-not-answer = Gogle nie odpowiadają
pc-session-the-headset-disconnected = Gogle się rozłączyły
pc-session-the-desktop-does-not-respond = Pulpit nie odpowiada
pc-deskside-the-desktop-worker-stopped = Praca Prostir z pulpitem na komputerze została zatrzymana: monitorów nie będzie, dopóki Prostir nie uruchomi się ponownie

## src/input/mod.rs

pc-input-not-allowed = Sterowanie myszą z gogli jest zablokowane na tym komputerze. Po ponownym uruchomieniu Prostir można je znów włączyć.
pc-input-unavailable = Pulpit komputera nie mógł otworzyć swojego wejścia. Kliknięcia z gogli na razie nic nie robią.
pc-input-ask-title = Mysz i klawiatura
pc-input-ask = { $name } chce sterować myszą i klawiaturą na tym komputerze. Zezwolić?
pc-input-ask-plain = { $name } chce sterować myszą i klawiaturą na tym komputerze. Można na to zezwolić w oknie Prostir, w sekcji Gogle.
pc-input-ask-allow = Zezwól
pc-input-ask-later = Nie teraz
pc-input-a-headset = Gogle

## src/wake.rs

pc-wake-new-headset-nearby = Nowe gogle w pobliżu
pc-wake-pair-it = Sparować?
pc-wake-pair = Sparuj
pc-wake-to-pair-it-choose-pair-a = Aby sparować, wybierz „Sparuj nowe gogle” w menu Prostir.

## src/errors.rs

pc-errors-the-pc-cannot-do-this = Komputer nie może tego zrobić
pc-errors-this-headset-is-not-allowed-to = Gogle nie mają na to zezwolenia
pc-errors-no-such-display = Nie ma takiego ekranu
# $w, $h (Number): the size in pixels, $scale (Number): the scale in percent
pc-errors-the-pc-does-not-make-a = Komputer nie tworzy monitora { $w }x{ $h } { $scale }%
pc-errors-the-last-monitor-cannot-be-removed = Nie można usunąć ostatniego monitora
pc-errors-no-active-window-on-the-pc = Brak aktywnego okna na komputerze
pc-errors-the-pc-s-desktop-did-not = Pulpit komputera tego nie zrobił
pc-errors-the-encoder-did-not-start = Koder się nie uruchomił
pc-errors-the-picture-could-not-be-taken = Nie udało się przechwycić obrazu
pc-errors-the-sound-could-not-be-switched = Nie udało się przełączyć dźwięku
pc-errors-the-mouse-is-on-none-of = Mysz nie jest na żadnym z ekranów
pc-errors-a-value-out-of-range = Wartość poza zakresem
pc-errors-the-pc-s-screen-is-locked = Ekran komputera jest zablokowany

## src/displays/arrange.rs

pc-displays-arrange-the-order-does-not-match-the = Kolejność nie pasuje do monitorów

## src/displays/encoding.rs

# $n (Number): how many more displays have a note
pc-displays-encoding-more = (+{ $n } więcej)
# $w, $h (Number): the picture's size in pixels, $codec: the codec's name
pc-displays-encoding-is-larger-than-the-headset-decodes = Rozmiar { $w }x{ $h } jest większy, niż gogle dekodują w kodeku { $codec }

## src/displays/parts.rs

# $n (Number): how many it takes
pc-displays-parts-more-streams-than-the-headset-takes = więcej strumieni, niż przyjmują gogle ({ $n })

## src/displays/sound.rs

pc-displays-sound-the-microphone-is-not-ready-yet = Mikrofon nie jest jeszcze gotowy

## src/encoder/choice.rs

# $encoder: the encoder's name, $max (Number): the sessions it opens at most
pc-encoder-choice-already-has = { $encoder }: otwarto już { $max } { $max ->
    [one] sesję
    [few] sesje
    [many] sesji
   *[other] sesji
}, to maksimum
# $encoder: the encoder's name, $why: what it said
pc-encoder-choice-did-not-start = { $encoder }: nie uruchomiono: { $why }
pc-encoder-cannot-turn-over = ta karta graficzna nie potrafi odwrócić obrazu dla gogli
# What a display's encoder is, when it is not the best for it.
# $encoder: its name, with the codec; $cpu, $copies, $reasons: yes or no
# $why: the encoders passed over and why, separated by semicolons
pc-encoder-note = { $encoder }{ $cpu ->
    [yes] , kodowanie na procesorze
   *[no] { "" }
}{ $copies ->
    [yes] , klatki przechodzą przez procesor
   *[no] { "" }
}{ $reasons ->
    [yes] { " " }({ $why })
   *[no] { "" }
}

## src/encoder/probe.rs

pc-encoder-probe-no-video-encoder-on-the-pc = Brak kodera wideo na komputerze. Intel lub AMD: zainstaluj wtyczkę GStreamer VA (gst-plugin-va lub gst-plugins-bad) i sterownik VA. NVIDIA: sterownik NVIDIA i nvcodec z gst-plugins-bad. Dowolna karta graficzna: gst-plugins-ugly (x264, kodowanie na procesorze).

## src/worker/run/encoders.rs

# $n (Number): how many
pc-worker-run-encoders-encoders-do-not-respond-no-more = { $n ->
    [one] { $n } koder nie odpowiada: kolejne nie są uruchamiane
    [few] { $n } kodery nie odpowiadają: kolejne nie są uruchamiane
    [many] { $n } koderów nie odpowiada: kolejne nie są uruchamiane
   *[other] { $n } kodera nie odpowiada: kolejne nie są uruchamiane
}
# $n (Number): how many times
pc-worker-run-encoders-did-not-respond-times = nie odpowiedział { $n } { $n ->
    [one] raz
    [few] razy
    [many] razy
   *[other] raza
}
pc-worker-run-encoders-the-source-of-the-frames-fails = źródło klatek zawodzi
pc-worker-run-encoders-no-encoder-for-this-output = brak kodera dla tego wyjścia
# $number (Number): the monitor's number
pc-worker-run-encoders-another-program-keeps-changing-the = Inny program wciąż zmienia rozmiar monitora { $number }. Udostępnij w nim okno aplikacji zamiast monitora, potem zdejmij gogle i załóż je ponownie.
pc-worker-run-encoders-monitor-size = Rozmiar monitora
# $used, $asked: codec names, like H.264 and HEVC
pc-worker-run-encoders-kept = zachowano { $used }: nie uruchomiono { $asked }

## src/worker/run/outputs.rs

pc-worker-run-outputs-its-output-on-the-desktop-is = jego wyjście na pulpicie zniknęło
# $number (Number): the monitor's number
pc-worker-run-outputs-a-screen-sharing-program-changed-the = Program do udostępniania ekranu zmienił rozmiar monitora { $number }. Rozmiar wrócił, ale udostępniany obraz może skakać. Aby tego uniknąć, udostępnij okno aplikacji zamiast monitora.
pc-worker-run-outputs-screen-sharing = Udostępnianie ekranu

## src/worker/run/tests.rs

pc-worker-run-tests-kept-h-264-hevc-did-not = zachowano H.264: nie uruchomiono HEVC

## src/platform/linux/audio.rs

pc-audio-prostir-headset = Gogle Prostir
pc-audio-prostir-internal = Prostir (wewnętrzne)
pc-audio-prostir-headset-microphone = Mikrofon gogli Prostir

## src/platform/sound.rs

# $name: the driver, $url: where to get it, $device: the device to choose
pc-sound-needs-driver = Wymaga sterownika { $name }: { $url }. Po jego zainstalowaniu wybierz w programach mikrofon „{ $device }”.

### Settings window

## Pages

window-nav-overview = Przegląd
window-nav-monitors = Monitory
window-nav-headsets = Gogle
window-nav-sound = Dźwięk
window-nav-quality = Jakość
window-nav-look = Wygląd
window-quit-prostir = Zakończ Prostir
window-close-note-title = Prostir nadal działa
window-close-note = Prostir nadal działa w zasobniku systemowym. Aby otworzyć go ponownie: ikona Prostir w menu lub w zasobniku.
window-nav-first-run = Pierwsze uruchomienie

## The status line under the pages

window-side-loading = Łączenie z Prostir
window-side-connected = { $name }: połączono
window-side-taken-off = { $name }: zdjęto
window-side-connecting = Łączenie: { $name }
window-side-waiting = Oczekiwanie na gogle
window-side-failed = Nie dodano monitora
window-side-not-running = Prostir nie działa
window-side-silent = Prostir nie odpowiada
window-side-old = Prostir jest starszy niż to okno
window-side-no-headsets = Jeszcze brak gogli

## Overview

window-ov-title = Przegląd
window-ov-connected-title = Gogle połączone
window-ov-connected-wifi = { $name } przez Wi-Fi. Monitory w goglach: { $count }.
window-ov-connected-usb = { $name } przez kabel USB. Monitory w goglach: { $count }.
window-ov-wifi-power-save = Oszczędzanie energii jest włączone dla Wi-Fi tego komputera ({ $interface }). Może opóźniać obraz o dziesiątki milisekund. Pomaga kabel albo wyłączenie oszczędzania energii dla tego połączenia.
window-ov-taken-off-title = Gogle zdjęte
window-ov-taken-off-body = { $name }: wstrzymano. Monitory czekają, aż gogle zostaną ponownie założone.
window-ov-battery = bateria gogli
window-ov-charging = ładowanie
window-ov-fact-sound = Dźwięk komputera
window-ov-fact-mic = Mikrofon gogli
window-ov-fact-profile = Profil
window-ov-profile-none = Brak
window-ov-connecting-title = Łączenie: { $name }
window-ov-connecting-body = Gogle znalazły ten komputer. Nawiązywanie szyfrowanego połączenia.
window-ov-waiting-title = Oczekiwanie na gogle
window-ov-waiting-body = Otwórz Prostir w goglach w pobliżu tego komputera. Gogle same znajdują komputer, gdy oba są w tej samej sieci.
window-ov-failed-title = Nie dodano monitora
window-ov-failed-body = { $name }: { $reason } Pozostałe monitory działają.
window-ov-failed-no-reason = Nie dodano: { $name }. Pozostałe monitory działają.
window-ov-retry = Spróbuj ponownie
window-ov-open-monitors = Przejdź do monitorów
window-ov-no-headsets-title = Sparuj pierwsze gogle
window-ov-no-headsets-body = Ten komputer nie zna jeszcze żadnych gogli. Pierwsze uruchomienie prowadzi przez to w czterech krokach.
window-ov-no-headsets-go = Rozpocznij pierwsze uruchomienie
window-ov-pair-new = Sparuj nowe gogle
window-ov-problems = Wymaga uwagi
window-ov-monitors = Monitory w goglach
window-ov-monitors-empty = Monitory pojawią się tutaj po połączeniu gogli.
window-ov-pc = Ten komputer
window-ov-pc-name = Nazwa w sieci
window-ov-pc-desktop = Pulpit
window-ov-autostart = Uruchamiaj z systemem
window-ov-autostart-desc = Prostir czeka na gogle po zalogowaniu. Wtedy nie otwiera się żadne okno.
window-ov-autostart-here-not = Ustawia się to w środowisku pulpitu tego komputera.
window-ov-counting = Wliczaj ten komputer do użytkowników
window-ov-counting-desc = Raz dziennie jedno żądanie, które mówi tylko tyle, że użyto Prostir: bez nazwy, adresu i ustawień.

## The question about counting, until it is answered

window-count-ask-title = Wliczyć ten komputer do użytkowników Prostir?
window-count-ask-body = Prostir jest darmowy i bez reklam. Liczba komputerów, na których działa, to jedyny sposób, by wiedzieć, czy warto go dalej rozwijać. Raz dziennie wysyła datę i nic więcej; za pierwszym razem podaje też, że Prostir został zainstalowany. Nic o użytkowniku nie jest wysyłane.
window-count-ask-later = Wysyłane przez GoatCounter. Bez odpowiedzi „Tak” nic nie jest wysyłane. Odpowiedź można zmienić w każdej chwili na stronie „Przegląd” lub w zasobniku.
window-count-ask-yes = Tak
window-count-ask-no = Nie
window-count-ask-yes-name = Tak, wliczaj ten komputer
window-count-ask-no-name = Nie, nie wliczaj tego komputera
window-count-ask-privacy = Polityka prywatności
window-count-ask-privacy-url = https://prostir.ishawyha.dev/privacy.html#counting

## How a monitor is doing

window-state-streaming = Przesyłanie
window-state-starting = Uruchamianie
window-state-failed = Nie dodano
window-state-absent = Niepodłączony
window-state-paused = Wstrzymany
window-state-kept = Oczekiwanie na gogle
window-state-shown = Pokazany w goglach
window-state-hidden = Ukryty

## Short values

window-sound-in-headset = W goglach
window-sound-on-pc = Na komputerze
window-on = Włączone
window-off = Wyłączone
window-percent = { $n }%
window-decimal-separator = ,

## Prostir is not running

window-loading-title = Łączenie z Prostir
window-nr-title = Prostir nie działa
window-nr-body = Ustawienia pochodzą z Prostir działającego w tle. Uruchom go, a to okno zaktualizuje się samo.
window-nr-start = Uruchom Prostir
window-nr-starting = Uruchamianie Prostir
window-nr-failed-title = Prostir się nie uruchomił
window-nr-failed-body = Uruchom prostir w terminalu, aby zobaczyć, co go zatrzymuje.
window-nr-no-program = Nie znaleziono programu prostir. Sprawdź, czy Prostir jest zainstalowany.
window-nr-old-title = Ten Prostir jest starszy niż okno
window-nr-old-body = Prostir działa, ale ta wersja nie współpracuje z oknem ustawień. Zaktualizuj Prostir i spróbuj ponownie.
window-nr-retry = Spróbuj ponownie
window-nr-silent-title = Prostir nie odpowiada
window-nr-silent-body = Prostir działa, ale nie odpowiedział temu oknu. Okno zapyta ponownie samo.
window-nr-no-bus = Brak magistrali sesji D-Bus, więc to okno nie może połączyć się z Prostir.

## Monitors

window-mon-title = Monitory
window-mon-sub = Tak, jak widzi je pulpit komputera: mysz przechodzi między monitorami tam, gdzie się stykają.
window-mon-sub-around = Jak monitory stoją wokół ciebie w goglach. Gogle ustawiają każdy tak, by dosięgła go ręka.
window-mon-flat = Płasko
window-mon-arc = Wokół ciebie
window-mon-hint-flat = Przeciągnij monitor albo zaznacz go i przesuń strzałkami. Przykleja się do sąsiada.
window-mon-hint-flat-headset = Gdy gogle są połączone, to one ustalają rozmieszczenie. Aby je zmienić, użyj widoku „Wokół ciebie”.
window-mon-hint-around = Przeciągnij monitor albo zaznacz go i przesuń strzałkami; Shift daje większe kroki. Przykleja się do sąsiada.
window-mon-ahead = Na wprost
window-mon-other-pc = Inny komputer
# $pc (String): the other PC's name; $n (Number): the monitor's place among that PC's monitors
window-mon-other-n = { $pc } { $n }
# $n (String): a distance in metres, such as 1.4
window-mon-metres = { $n } m
# $n (String): a size in inches, such as 43
window-mon-inches = { $n }″
window-mon-distance = Odległość
window-mon-distance-all = Wszystkie monitory razem
window-mon-diagonal = Rozmiar
window-mon-held = Ten monitor jest w goglach trzymany w ręce. Można go przesunąć po puszczeniu.
window-mon-arrange = Rozmieszczenie
window-mon-mode = Układ
window-mon-mode-around = Wokół mnie
window-mon-mode-wall = Ściana
window-mon-mode-lying = Na leżąco
window-mon-curve = Krzywizna
window-mon-curve-flat = Płaska
window-mon-curve-gentle = Łagodna
window-mon-curve-strong = Mocna
window-mon-curve-none = Te gogle nie rysują zakrzywionych monitorów.
window-mon-follow = Podążaj za głową
window-mon-cinema = Kino
window-mon-locked = Zablokowane
window-mon-line-up = Dosuń
window-mon-in-front = Przede mną
window-mon-reset = Resetuj
window-mon-reset-ask = Zresetować rozmieszczenie? Monitory staną z przodu tak, jak układa je wybrany układ, w standardowym rozmiarze.
window-mon-edit-waiting = Pojawi się po połączeniu gogli.
window-mon-edit-lacks = Te gogle nie pozwalają komputerowi zmieniać swojego rozmieszczenia. Zaktualizuj Prostir w goglach.
window-mon-edit-off = Gogle nie są połączone. Rozmieszczenie jest pokazane, ale nie można go zmienić.
window-mon-edit-cinema = Kino jest włączone. Aby przesuwać monitory, wyłącz je.
window-mon-edit-stale = Monitor został właśnie przesunięty w goglach. Widok jest zaktualizowany; spróbuj ponownie.
window-mon-edit-busy = Nie teraz: monitor jest w ręce albo włączone jest kino.
window-mon-edit-slow = Gogle nie odpowiadają.
window-mon-empty = Nie ma jeszcze monitorów do pokazania.
window-mon-selected = Wybrany monitor
window-mon-none = Wybierz monitor na mapie.
window-mon-size = { $w } × { $h }
window-mon-size-scaled = { $w } × { $h }, skala { $scale }%
window-mon-size-at-scale = { $w } × { $h } · { $scale }%
window-mon-scale = Skala
window-mon-scale-auto-desc = Gdy gogle są połączone, wybierają skalę według tego, jak duży pokazują monitor.
window-mon-scale-percent = Skala, %
window-mon-scale-auto = Auto
# $scale (Number): the scale chosen for the monitor, percent
window-mon-scale-auto-at = Auto, { $scale }%
window-mon-main = Monitor główny
window-mon-main-desc = Tu trafiają panel i nowe okna.
window-mon-remove = Usuń monitor
window-mon-remove-named = Usuń { $name }
window-mon-in-headset = W goglach
window-mon-shown = Pokazany
window-mon-hidden = Ukryty
window-mon-laptop = Ekran laptopa
window-mon-pc-screen = Ekran komputera
window-mon-add = Dodaj monitor
window-mon-add-desc = Nowy monitor pojawia się obok pozostałych.
window-mon-placing = { $name }: ustawianie…
window-mon-add-full = Osiągnięto limit. Monitory w goglach: { $max }.
window-mon-add-offline = Monitor pojawi się w goglach po ich połączeniu.
window-mon-failed = Nie dodano: { $reason }
window-mon-kept = Oczekiwanie na gogle
window-mon-kept-desc = Zachowane dla następnych gogli: pojawią się, gdy się połączą.

## Headsets

window-hs-title = Gogle
window-hs-sub = Gogle, którym ufa ten komputer. Nowe gogle potrzebują kodu tylko raz.
# $address (String): the PC's addresses, separated by commas
window-hs-address = Adres tego komputera, dla gogli, które nie znajdują go same: { $address }
window-hs-now = Połączone teraz
window-hs-last = Ostatnio połączone { $when }
window-hs-never = Ostatnio połączone: nieznane
window-hs-app = Prostir { $app }, klucz { $key }
window-hs-key = Klucz { $key }
window-hs-input = Sterowanie myszą i klawiaturą
window-hs-input-desc = Kliknięcia, kółko, dotyk i mysz podążająca za wzrokiem z tych gogli.
window-hs-input-ask = { $name } chce sterować myszą i klawiaturą na tym komputerze. Zezwolić?
window-hs-input-allow = Zezwól
window-hs-input-later = Nie teraz
window-ago-now = przed chwilą
window-ago-minutes = { $n ->
    [one] { $n } minutę temu
    [few] { $n } minuty temu
    [many] { $n } minut temu
   *[other] { $n } minuty temu
}
window-ago-hours = { $n ->
    [one] { $n } godzinę temu
    [few] { $n } godziny temu
    [many] { $n } godzin temu
   *[other] { $n } godziny temu
}
window-ago-days = { $n ->
    [one] { $n } dzień temu
    [few] { $n } dni temu
    [many] { $n } dni temu
   *[other] { $n } dnia temu
}
window-hs-forget = Zapomnij
window-hs-forget-named = Zapomnij { $name }
window-hs-forget-ask = Zapomnieć { $name }? Aby połączyć się ponownie, potrzebny będzie kod.
window-hs-cancel = Anuluj
window-hs-empty-title = Brak sparowanych gogli
window-hs-empty-body = Otwórz Prostir w goglach w pobliżu tego komputera i sparuj je za pomocą kodu.
window-hs-pair-hint = Aby sparować nowe gogle, otwórz w nich Prostir w pobliżu tego komputera: komputer pokaże tutaj kod do wpisania w goglach.
window-hs-guest-name = { $name } (gość)
window-hs-profiles = Profile: { $name }
window-hs-profile-n = Profil { $n }
window-hs-profile-in-use = Używany teraz
window-hs-profile-rename = Zmień nazwę
window-hs-profile-rename-named = Zmień nazwę: { $name }
window-hs-profile-name = Nowa nazwa: { $name }
window-hs-profile-save = Zapisz
window-hs-profile-number = Nazwa nie może być samą liczbą: liczba oznacza miejsce profilu.
window-hs-profiles-note = Nazwa pokazuje się w menu gogli. Pusta nazwa przywraca numer.

## Pairing

window-pair-title = Parowanie jest otwarte
window-pair-left = Pozostało { $time }
window-pair-wait = Otwórz Prostir w nowych goglach w pobliżu tego komputera. Gogle znajdą komputer i pokażą kod albo poproszą o kod stąd.
window-pair-waiting = Oczekiwanie na nowe gogle
window-pair-type = { $name } pokazuje kod. Wpisz go tutaj:
window-pair-pc-code = Wpisz ten kod w goglach:
window-pair-code = Kod z gogli
window-pair-go = Sparuj
window-pair-checking = Sprawdzanie kodu
window-pair-stop = Zakończ parowanie
window-pair-attempt = { $name } paruje się teraz.
window-pair-stop-attempt = Zakończ tę próbę
window-pair-wrong = Kod się nie zgadza. Sprawdź cyfry w goglach i wpisz go ponownie.
window-pair-done = Sparowano: { $name }. Od teraz połączenie nawiązuje się automatycznie.
window-pair-expired = Czas parowania minął. Otwórz parowanie ponownie, gdy gogle będą w pobliżu.
window-pair-reopen = Otwórz ponownie
window-pair-close = Zamknij
# $address (String): the PC's addresses, separated by commas
window-pair-address = Jeśli gogle nie znajdują komputera same, wpisz w nich adres komputera: { $address }
window-pair-firewall = Gogle nie widzą komputera? Zezwól na porty 47830/tcp i 47831/udp w zaporze.

## Sound

window-snd-title = Dźwięk
window-snd-sub = Dźwięk komputera i mikrofon gogli.
window-snd-where = Gdzie gra dźwięk komputera
window-snd-where-desc = W goglach: głośniki komputera milkną, gdy gogle są połączone.
window-snd-volume = Głośność
window-snd-volume-desc = Taka sama jak na przyciskach gogli i w systemie.
window-snd-volume-off = Głośność można zmieniać, gdy gogle są połączone.
window-snd-volume-headset = Zmieniana przyciskami gogli.
window-snd-mic = Mikrofon gogli na komputerze
window-snd-mic-desc = Programy na komputerze widzą go jako mikrofon „Prostir”.
window-snd-mic-ready = Mikrofon „Prostir” jest gotowy
window-snd-mic-off = Wyłączony: programy na komputerze nie widzą mikrofonu gogli
window-snd-mic-in-headset = Włączany i wyłączany w goglach.
window-snd-mic-waiting = Mikrofon pojawi się po połączeniu gogli.
window-snd-mic-not-allowed = Gogle nie zezwoliły na użycie mikrofonu. Zezwól na to dla Prostir w ustawieniach gogli, wśród uprawnień aplikacji.
window-snd-mic-failed = Nie udało się utworzyć mikrofonu: { $reason }

## Quality

window-q-title = Jakość
window-q-sub = Jak monitory są kodowane dla gogli.
window-q-bitrate = Bitrate
window-q-bitrate-desc = Obecnie { $n } Mbit/s na monitor. Więcej daje ostrzejszy obraz, ale wymaga szybszej sieci.
window-q-bitrate-desc-large = Obecnie { $n } Mbit/s na monitor, { $large } dla monitorów 2560x1440 i większych przez USB. Więcej daje ostrzejszy obraz, ale wymaga szybszej sieci.
window-q-mbit = { $n }
window-q-sharp = Ostrzejszy tekst
window-q-sharp-desc = Wolniejsze ustawienie kodera, które zachowuje wyraźniejszy drobny tekst.
window-q-sharp-desc-by-size = Wolniejsze ustawienie kodera, które zachowuje wyraźniejszy drobny tekst. Domyślnie włączone dla każdego monitora; ten, którego nie da się z nim zakodować na czas, używa szybszego ustawienia.
window-q-sharp-slowed = Komputer nie zdążył zakodować niektórych monitorów z ostrzejszym tekstem, więc używają szybszego ustawienia.
window-q-codec = Kodek
window-q-codec-desc = HEVC, jeśli komputer i gogle to obsługują, w przeciwnym razie H.264.
window-q-cpu = Koduj na procesorze
window-q-cpu-desc = Nawet tam, gdzie mogłaby karta graficzna.
window-q-using-gpu = Teraz: { $codec } na karcie graficznej
window-q-using-cpu = Teraz: { $codec } na procesorze
window-q-using-none = Uruchamia się razem z monitorami.

## Look

window-look-title = Wygląd
window-look-sub = Motyw, paleta i język tego okna.
window-look-theme = Motyw
window-look-system = Jak w systemie
window-look-light = Jasny
window-look-dark = Ciemny
window-look-now-light = System jest teraz jasny.
window-look-now-dark = System jest teraz ciemny.
window-look-now-none = System nie podaje, który woli: pokazany jest ciemny.
window-look-palette = Paleta
window-look-palette-ink = Prostir
window-look-palette-graphite = Neutralna
window-look-palette-desc = Prostir ma odrobinę błękitu. Neutralna jest tylko szara, więc nic nie zabarwia monitorów.
window-look-lang = Język
window-look-lang-more = Więcej języków: umieść plik .ftl w { $dir }
window-look-lang-credit = Tłumaczenie: { $names }
window-look-local = Prostir nie działa: wybór obowiązuje, dopóki to okno jest otwarte.
window-look-file = Plik motywu
window-look-file-ok = W użyciu. Zmiany w pliku są widoczne od razu, bez ponownego uruchamiania.
window-look-file-none = Brak pliku: używany jest wbudowany motyw. Utwórz plik, aby zmienić kolory lub rozmiary.
window-look-file-issues = Tych wartości nie odczytano; zamiast nich używane są wbudowane:
window-look-file-contrast = Za mały kontrast (tekst i krawędzie kontrolek):
window-look-create = Utwórz plik
window-look-open = Otwórz folder
window-issue-not-toml = Plik nie daje się odczytać jako TOML: { $why }
window-issue-format = format = { $value }: to okno czyta tylko format 1, więc nic z pliku nie jest używane.
window-issue-bad = { $at } = { $value } tu nie pasuje
window-issue-unknown = { $at } nie jest znanym kluczem
window-issue-font = { $at }: nie można odczytać czcionki ({ $why })
window-issue-unreadable = Nie można odczytać pliku: { $why }
window-contrast-line = { $scheme }: { $fg } na { $bg } to { $ratio }:1, wymagane { $need }:1
window-scheme-light = Jasny
window-scheme-dark = Ciemny

## First run

window-fr-title = Pierwsze uruchomienie
window-fr-step = Krok { $n } z { $total }
window-fr-back = Wstecz
window-fr-next = Dalej
window-fr-done = Gotowe
window-fr-1-title = Zainstaluj Prostir w goglach
window-fr-1-body = Włącz tryb dewelopera w goglach, podłącz je kablem USB i zainstaluj prostir.apk z tego samego wydania co Prostir na tym komputerze.
window-fr-1-link = Otwórz stronę wydań
window-fr-2-title = Otwórz Prostir w goglach w pobliżu tego komputera
window-fr-2-body = Gogle i komputer muszą być w tej samej sieci Wi-Fi. Gogle same znajdują ten komputer.
window-fr-2-looking = Szukanie gogli w sieci
window-fr-2-found = { $name } widzi ten komputer
window-fr-2-closed = Parowanie jest zamknięte, więc nowe gogle nie mogą znaleźć tego komputera.
window-fr-2-asks = Gogle poproszą o kod, gdy tylko znajdą ten komputer.
window-fr-3-title = Sparuj za pomocą kodu
window-fr-3-body = Kod jest potrzebny tylko raz: potem te gogle łączą się same.
window-fr-3-wait = Gdy gogle poproszą o kod, komputer pokaże go tutaj.
window-fr-4-title = Uruchamiać Prostir z systemem?
window-fr-4-body = Wtedy gogle znajdą komputer zaraz po zalogowaniu. Bez okien i dodatkowej pracy: gdy nie ma gogli, Prostir tylko czeka.

## Messages after an action

window-notice-failed = Nie udało się: { $why }
window-notice-timeout = Prostir nie odpowiedział na czas. Spróbuj ponownie.
window-notice-not-running = Prostir nie działa, więc zmiana nie została zapisana.
window-notice-broken = Prostir odpowiedział czymś, czego to okno nie rozumie: { $why }
window-notice-close = Zamknij komunikat

### Headset app

## Words used in many places

headset-off = Wył.
headset-on = Wł.
headset-show = Pokaż
headset-hide = Ukryj
headset-cancel = Anuluj
headset-connect = Połącz
headset-menu = Menu
headset-focus = Skupienie
headset-cinema = Kino
headset-line-up = Dosuń
# $value (Number): a percentage, 40 to 100
headset-percent = { $value }%

## The header and the tabs

headset-status-update-needed = Wymagana aktualizacja
headset-status-pairing = Parowanie…
# $pc (String): the PC's name
headset-status-connected = Połączono z { $pc }
headset-status-searching = Szukanie komputera…
headset-change-pc = Zmień komputer
headset-tab-quick = Szybkie
headset-tab-monitors = Monitory
headset-tab-profiles = Profile
headset-tab-settings = Ustawienia

## The palm menu

headset-wrist-in-front = Przede mną
headset-wrist-mouse = Gdzie mysz?
headset-wrist-screenshot = Zrzut ekranu
# $percent (Number): the headset's battery, 0 to 100
headset-battery-level = { $percent }%
# $percent (Number): the headset's battery, 0 to 100
headset-battery-charging = { $percent }% · ładowanie

## Before a PC: the welcome and the PCs found

headset-welcome-title = Prostir pokazuje monitory komputera
# $site (String): Prostir's site, where the PCs it runs on are listed
headset-welcome-pc-app = Obsługiwane komputery: { $site }
headset-welcome-install = Zainstaluj Prostir na komputerze
headset-welcome-start = Uruchom go
headset-welcome-start-note = Ikona Prostir pojawi się w zasobniku.
headset-welcome-finds = Gogle znajdują komputer
headset-welcome-finds-wifi = W tej samej sieci Wi-Fi.
headset-welcome-finds-wifi-usb = W tej samej sieci Wi-Fi lub przez kabel USB.
headset-connect-searching = Szukanie komputerów w sieci…
headset-connect-found = Znaleziono
headset-found-cable = kabel
headset-connect-blocked = jest w sieci, ale połączenie jest blokowane.
headset-connect-allow-port = Zezwól na port TCP 47830 w zaporze komputera.
headset-connect-type-ip = Wpisz adres IP
headset-connect-new-title = Nie znaleziono komputera z Prostir
headset-connect-new-pair = Na komputerze otwórz menu Prostir i wybierz „Sparuj nowe gogle”.
headset-connect-or-type = Albo wpisz adres komputera: pokazuje go okno Prostir na komputerze.
headset-connect-or-usb = Albo podłącz gogle do komputera kablem USB.
headset-connect-silent-title = Komputer nie odpowiada
headset-connect-silent-check = Sprawdź, czy Prostir działa na komputerze i czy komputer jest w tej samej sieci.
# Shown after a PC's name in the list of PCs found
headset-connect-pairing-open = parowanie otwarte
headset-key-delete = Usuń
headset-key-done = Gotowe

## Pairing

# $pc (String): the PC's name
headset-pairing-with = Parowanie z { $pc }
headset-pairing-failed = Kod się nie zgadza. Spróbuj ponownie
headset-pairing-busy = Inne gogle parują się z tym komputerem. Ponowna próba za chwilę.
headset-pairing-type-on-pc = Wpisz ten kod w oknie Prostir na komputerze:
headset-pairing-once = To jest potrzebne tylko raz dla każdego komputera.
headset-pairing-other-way-type-here = Inaczej: kod na komputerze, wpisz go tutaj
headset-pairing-type-pc-code = Wpisz kod pokazany na komputerze
headset-pairing-where-pc-code = (powiadomienie lub ikona Prostir w zasobniku):
headset-pairing-other-way-type-on-pc = Inaczej: kod w goglach, wpisz go na komputerze
headset-offer-new = Nowy komputer
headset-offer-wrong-codes = Kod kilka razy się nie zgadzał
headset-offer-forgotten = Komputer już nie zna tych gogli
headset-offer-pc-refused = Parowanie nie rozpoczęło się na komputerze
headset-offer-own-pc = Paruj gogle tylko z własnym komputerem.
headset-offer-code = Kod z jednego urządzenia wpisuje się w drugim.
headset-offer-pair = Sparuj
headset-offer-try-again = Spróbuj ponownie
headset-offer-pair-again = Sparuj ponownie
headset-offer-not-now = Nie teraz

## Versions that cannot connect

headset-update-headset = Zaktualizuj aplikację w goglach
headset-update-pc = Zaktualizuj Prostir na komputerze
# $pc (String): the PC app's version; $headset (String): this app's version
headset-update-versions = Komputer ma { $pc }, gogle mają { $headset }.
headset-update-versions-differ = Różne wersje nie mogą się połączyć.
headset-update-pc-from = Pobierz nową wersję na komputer z
headset-update-connects-by-itself = Gogle połączą się same, gdy wersje będą zgodne.
headset-store-update-library = Zaktualizuj Prostir w bibliotece gogli:
headset-store-update-apk = Zainstaluj nowy APK z
# $store (String): the name of the store this build comes from
headset-store-not-confirmed = Nie udało się potwierdzić, że Prostir pochodzi z { $store }

## The first-run tips

headset-intro-title = Monitory są już tutaj. Kilka wskazówek:
headset-intro-menu = Menu
headset-intro-menu-text = Okrągły przycisk pod głównym monitorem albo przycisk menu lub X na lewym kontrolerze.
headset-intro-move = Przesuń monitor
headset-intro-move-text = Przytrzymaj grip i wskaż. Rękami: szczypnięcie i przytrzymanie przez pół sekundy.
headset-intro-line-up = Dosuń
headset-intro-line-up-text = Przycisk A zamyka szczeliny między monitorami. Monitor puszczony obok innego przykleja się do niego.
headset-intro-finger = Palcem
headset-intro-finger-text = Gdy ręce są w polu widzenia, wystarczy dotknąć menu jak tabletu.
headset-intro-off = Gogle zdjęte
headset-intro-off-text = Po 10 s okna, dźwięk i mikrofon wracają na komputer.
headset-intro-done = Rozumiem

## Quick

headset-profiles = Profile
headset-profile-n = Profil { $n }
headset-profiles-all = Wszystkie profile
headset-profiles-none-short = Jeszcze brak profili
headset-layout-lying = Na leżąco
headset-quick-in-front = Przede mną
headset-quick-in-front-state = Wszystko ku mnie
headset-keyboard-window = Okno klawiatury
headset-pc-sound = Dźwięk komputera
headset-sound-in-headset = W goglach
headset-sound-on-pc = Na komputerze
headset-microphone = Mikrofon
headset-quick-mic-headset = Gogli
headset-quick-mic-pc = Komputera
headset-quick-detach = Odłącz okno
headset-quick-detach-full = Już trzy: zamknij jedno
headset-quick-detach-state = Aktywne okno komputera osobno
headset-quick-window-here = Okno tutaj
headset-quick-window-here-state = Na monitor z przodu
headset-quick-screenshot = Zrzut ekranu
headset-quick-screenshot-state = Monitora z przodu

## Monitors

# $n (String): the monitor's number, as the PC's display settings show it
headset-monitor-n = Monitor { $n }
# $n (Number): the window panel's number, from 1
headset-window-n = Okno { $n }
headset-place-left = po lewej
headset-place-middle = pośrodku
headset-place-right = po prawej
headset-place-above = powyżej
headset-place-below = poniżej
headset-monitor-remove-confirm = Usunąć? Naciśnij ponownie
headset-monitor-primary = Główny
headset-monitor-make-primary = Ustaw jako główny
headset-pc-display = Ekran komputera
# $name (String): the PC's name for its display (HDMI-A-1)
headset-pc-display-named = Ekran { $name }
headset-laptop-screen = Ekran laptopa
headset-pc-display-not-connected = niepodłączony
headset-pc-display-shown = Pokazany
headset-pc-display-hidden = Ukryty
headset-pc-displays = Ekrany komputera
headset-pc-display-limit = osiągnięto limit komputera
headset-pc-input-off = Sterowanie myszą jest wyłączone na komputerze. Włącz je w oknie Prostir na komputerze, w sekcji Gogle.
# $page (Number): the page shown; $pages (Number): how many pages there are
headset-page-of = Strona { $page } z { $pages }
headset-scale = Skala
headset-scale-auto = Auto
headset-monitors-line-up = Dosuń: zamknij szczeliny (przycisk A)
headset-add-monitor = Dodaj monitor
# $count (Number): how many monitors the PC makes at most
headset-monitors-at-most =
    { $count ->
        [one] Najwyżej { $count } monitor
        [few] Najwyżej { $count } monitory
        [many] Najwyżej { $count } monitorów
       *[other] Najwyżej { $count } monitora
    }
headset-layout = Układ
headset-layout-reset = Resetuj
headset-layout-reset-confirm = Zresetować? Naciśnij ponownie
headset-layout-around = Wokół mnie
headset-layout-wall = Ściana
headset-curve = Krzywizna
headset-curve-flat = Płaska
headset-curve-gentle = Łagodna
headset-curve-strong = Mocna
headset-follow-head = Podążaj za głową
headset-magnet = Przyklejanie
headset-drag = Przeciąganie
headset-drag-one = Jeden monitor
headset-drag-row = Rząd
headset-drag-all = Wszystkie razem
headset-drag-locked = Zablokowane
headset-cinema-screen = Ekran kinowy
headset-profile-replace = Zastąpić?

## Profiles

headset-profile-new = Nowy profil
headset-profile-save-here = Zapisz tutaj
headset-profile-delete-confirm = Naciśnij ponownie, aby usunąć
headset-profiles-none = Rozmieść monitory i naciśnij „Nowy profil”: rozmieszczenie zostanie zapamiętane i będzie dostępne jednym naciśnięciem.
# $count (Number): how many profiles there can be
headset-profiles-at-most =
    { $count ->
        [one] Najwyżej { $count } profil
        [few] Najwyżej { $count } profile
        [many] Najwyżej { $count } profili
       *[other] Najwyżej { $count } profilu
    }
headset-profiles-rename-hint = Nazwę profilu można zmienić w oknie Prostir na komputerze.
# $name (String): the profile, as the menu named it ("Profile 2")
headset-note-profile-deleted = Usunięto profil „{ $name }”
# $count (Number): how many profiles there can be
headset-note-profiles-full =
    { $count ->
        [one] Jest już { $count } profil: najpierw usuń jeden
        [few] Są już { $count } profile: najpierw usuń jeden
        [many] Jest już { $count } profili: najpierw usuń jeden
       *[other] Jest już { $count } profilu: najpierw usuń jeden
    }

## Settings

headset-section-look = Wygląd
headset-section-controls = Sterowanie
headset-section-sound = Dźwięk
headset-section-language = Język
headset-section-pc = Komputer
headset-section-paired = Sparowane komputery
headset-section-help = Pomoc

## Settings: look

headset-background = Tło
headset-background-black = Czarne
headset-background-room = Pokój
headset-background-dimmed = Przyciemnione
headset-background-own = Własne zdjęcie
headset-background-own-where = Własne zdjęcie: obraz 360° zapisany jako
headset-sky-night = Noc
headset-sky-sunset = Zachód słońca
headset-sky-space = Kosmos
headset-sky-aurora = Zorza
headset-focus-dim-others = Przyciemnij pozostałe
headset-focus-note = Monitory bez myszy ciemnieją.
headset-keyboard-window-note = Pokazuje prawdziwe biurko. Umieść je nad klawiaturą.
headset-keyboard-window-note-tracked = Pokazuje prawdziwe biurko. Przesuwa się z klawiaturą, dopóki gogle ją widzą.
headset-keyboard-window-follows = Leży nad klawiaturą i przesuwa się razem z nią.
headset-rest = Przypomnienia o odpoczynku
headset-rest-every-20 = Co 20 min
headset-rest-hourly = Co godzinę
headset-brightness = Jasność monitorów

## Settings: controls

headset-hands = Ręce
headset-hands-use = Pokazuj i używaj
headset-gaze-mouse = Mysz podąża za wzrokiem
headset-gaze-mouse-note = Spójrz na inny monitor, a mysz przeniesie się tam.
headset-gaze-mouse-unavailable = Ten komputer nie pozwala przesuwać myszy.
headset-menu-size = Rozmiar menu
headset-menu-size-normal = Normalny
headset-menu-size-large = Duży
headset-palm-menu = Menu na dłoni
headset-palm-menu-left = Lewa ręka
headset-palm-menu-right = Prawa ręka
headset-display-rate = Częstotliwość odświeżania gogli
headset-display-rate-normal = { $hz } Hz
headset-display-rate-saver = { $hz } Hz, dłuższa praca
headset-display-rate-note = Wideo działa w 60 klatkach na sekundę, więc { $hz } Hz zachowuje je wszystkie.
headset-display-rate-now = Ekran wyświetla teraz { $hz } Hz.
headset-menu-button = Okrągły przycisk menu przy monitorze

## Settings: sound

headset-sound-plays = Dźwięk komputera gra
headset-sound-apps-hear = Aplikacje komputera słyszą
headset-sound-mic-headset = Mikrofon gogli
headset-sound-mic-pc = Mikrofon komputera
headset-sound-mic-denied-1 = Prostir nie może używać mikrofonu. Zezwól na to w
headset-sound-mic-denied-2 = ustawieniach gogli (uprawnienia aplikacji).
headset-sound-ask-again = Zapytaj ponownie
headset-sound-from-screen = Dźwięk z ekranu
headset-sound-from-screen-note = Dźwięk dochodzi z monitora z oknem, które go odtwarza.
headset-sound-about-1 = Gdy gogle są połączone, dźwięk komputera gra w nich
headset-sound-about-2 = a aplikacje komputera słyszą mikrofon gogli.
headset-sound-about-3 = Mikrofon włącza się tylko wtedy, gdy aplikacja nagrywa.
headset-sound-about-4 = Zdejmij gogle, a oba wrócą na komputer.

## Settings: language, time and date

headset-language-title = Język menu · Language
headset-language-like-pc = Jak na komputerze
headset-language-like-system = Jak w systemie
headset-language-more = Więcej…
# $language (String): the language's code (de, pt-BR)
headset-language-problems = Niektórych wierszy pliku języka { $language } nie udało się odczytać: pokazują się po angielsku
# $language (String): the language's code (de, pt-BR)
headset-language-missing = Brak pliku dla języka { $language }: menu pozostaje po angielsku
headset-time = Czas
headset-date = Data
headset-date-like-menu = Jak w menu

## Settings: the PC

headset-pc-not-connected = Dostępne, gdy komputer jest połączony.
headset-pc-quality = Jakość wideo
headset-pc-quality-economy = Ekonomiczna
headset-pc-quality-normal = Normalna
headset-pc-quality-high = Wysoka
headset-pc-encoding-on = Kodowanie na
headset-pc-gpu = Karta graficzna
headset-pc-cpu = Procesor
headset-pc-codec = Kodek
headset-pc-codec-note = HEVC: najostrzejszy tekst. H.264: mniej pamięci na komputerze.
headset-pc-sharp = Ostrzejszy tekst (+2 ms)
headset-pc-notifications = Powiadomienia komputera w goglach
headset-no-limits = Bez limitów
headset-no-limits-note = Więcej monitorów i ekranów, niż zaleca Prostir. Klatki mogą być pomijane, a gogle mogą się nagrzewać i szybciej rozładowywać.
headset-streams-at-most = { $count ->
    [one] Te gogle pokazują naraz najwyżej { $count } ekran
    [few] Te gogle pokazują naraz najwyżej { $count } ekrany
    [many] Te gogle pokazują naraz najwyżej { $count } ekranów
   *[other] Te gogle pokazują naraz najwyżej { $count } ekranu
}
headset-add-limit-together = { $count ->
    [one] Do { $count } monitora lub ekranu komputera
    [few] Do { $count } monitorów i ekranów komputera
    [many] Do { $count } monitorów i ekranów komputera
   *[other] Do { $count } monitora i ekranu komputera
}
headset-paired-pcs = Sparowane komputery
headset-paired-none = Brak
headset-paired-forget-confirm = Zapomnieć? Jeszcze raz
headset-paired-forget = Zapomnij
# $count (Number): how many more paired PCs there are
headset-paired-more = I { $count } więcej

## Settings: help

headset-hint-finger = Palec: dotknij przycisku albo przeciągnij menu za puste miejsce
headset-hint-hand = Ręka z daleka: szczypnięcie naciska, szczypnięcie z przytrzymaniem przesuwa
headset-hint-rest = Dłoń w dół: ręka odpoczywa i nie wskazuje. Dłoń bokiem: ręka wskazuje.
headset-hint-controller = Kontroler: spust naciska, grip przesuwa
headset-hint-stick = Drążek podczas trzymania: odległość i rozmiar. A: dosuń
headset-help-show-tips = Pokaż wskazówki ponownie
headset-help-translators = Tłumaczenie: { $names }

## Around the monitors

headset-attach = Dołącz
headset-adding-monitor = Dodawanie monitora…

## Messages

headset-ask-waiting = Przetwarzanie…
headset-rest-eyes = Odpocznij oczami: patrz w dal przez 20 sekund
headset-rest-hour = Godzina w goglach: czas na krótką przerwę
# $path (String): where the PC saved the picture
headset-toast-screenshot-saved = Zapisano zrzut ekranu: { $path }
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-saved = Zapisano w „{ $name }”
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-switched = Przełączono na „{ $name }”
# $error (String): what went wrong, as the system says it
headset-error-send = Nie udało się wysłać do komputera: { $error }
headset-error-not-connected = Brak połączenia z komputerem
# $name (String): the display's name; $size (String): its size, 5120×1440;
# $codec (String): H264 or H265
headset-error-too-big = { $name }: { $size } ({ $codec }) to za dużo dla tych gogli
# $error (String): what went wrong, as the system says it
headset-error-cameras = Kamery niedostępne: { $error }
headset-error-cameras-lost = Kamery przestały działać: „Pokój” i „Przyciemnione” wrócą po ponownym uruchomieniu aplikacji.
headset-error-keyboard-window = Nie można teraz pokazać okna klawiatury: próba zostanie ponowiona przy następnym uruchomieniu aplikacji.
# $count (Number): how many monitors are hidden, 1 or more
headset-layers-hidden = { $count ->
    [one] Za dużo do pokazania naraz: najdalszy monitor jest na razie ukryty
    [few] Za dużo do pokazania naraz: { $count } najdalsze monitory są na razie ukryte
    [many] Za dużo do pokazania naraz: { $count } najdalszych monitorów jest na razie ukrytych
   *[other] Za dużo do pokazania naraz: { $count } najdalszych monitorów jest na razie ukrytych
}
## A monitor's picture, under its name in the menu
headset-video-trouble = Brak obrazu, trwa odzyskiwanie…
headset-display-paused = Wstrzymany
headset-picture-no-room = Teraz się nie mieści
headset-display-paused-locked = Wstrzymany: ekran komputera jest zablokowany
headset-display-paused-secure = Wstrzymany: komputer prosi o zgodę na swoim ekranie
# $codec (String): the video's codec, H.264 or H.265
headset-video-no-decoder = te gogle nie mają dekodera { $codec }
# $codec (String): H.264 or H.265; $size (String): the picture's size, 7680 × 2160
headset-video-bad-size = te gogle nie dekodują { $codec } w rozmiarze { $size }
headset-video-no-surface = gogle nie mogły pokazać tego obrazu
headset-video-stopped = dekoder wideo zatrzymał się
headset-video-undecodable = gogle nie mogły zdekodować tego obrazu
# $reason (String): why, one of the lines above
headset-video-not-shown = Nie pokazano: { $reason }
# $name (String): the monitor, as the menu names it ("Monitor 2"); $reason (String): why, one of the lines above
headset-video-failed = Nie pokazano { $name }: { $reason }
# $typed (String): what was typed
headset-error-not-ip = „{ $typed }” to nie jest adres IP
# $error (String): what went wrong, as the system says it
headset-error-save-settings = Nie udało się zapisać ustawień: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-desk = Nie udało się zapisać rozmieszczenia: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-profiles = Nie udało się zapisać profili: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-keyboard = Nie udało się zapisać miejsca okna klawiatury: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-files = Nie udało się zapisać zmian: { $error }
# Said after "Could not save ...: " when the file is left as it is (made by a newer version of the app, or unreadable)
headset-save-left = plik pochodzi z innej wersji albo jest nieczytelny, pozostawiono go bez zmian
headset-pc-usb = Komputer (USB)
headset-bye-pc-quit = Aplikacja na komputerze została zamknięta
headset-bye-forgotten = Komputer już nie zna tych gogli. Sparuj je ponownie
headset-bye-pc-ended = Komputer zakończył połączenie
headset-bye-stopped-on-pc = Udostępnianie ekranu zatrzymano na komputerze
headset-bye-silence = Brak połączenia z komputerem

## Under the button pressed in the menu

headset-note-monitor-added = Dodano monitor
headset-note-monitor-removed = Usunięto monitor
headset-note-window-closed = Okno wróciło na monitory
headset-note-primary = Teraz to monitor główny
headset-note-display-shown = Ekran komputera jest pokazany
headset-note-display-hidden = Ekran komputera jest ukryty
headset-note-scale = Zmieniono skalę
headset-note-scale-auto = Skala podąża za rozmiarem monitora
headset-note-no-limits-on = Dozwolone więcej monitorów i ekranów
headset-note-no-limits-off = Zalecane limity znów włączone
headset-note-sound-headset = Dźwięk komputera gra w goglach
headset-note-sound-pc = Dźwięk komputera gra na komputerze
headset-note-encoding = Zastosowano ustawienia wideo
headset-note-window-detached = Okno odłączone
headset-note-window-here = Okno przeniesione tutaj
headset-note-layout = Monitory rozmieszczone ponownie
headset-note-lined-up = Szczeliny zamknięte
headset-note-in-front = Wszystko jest z przodu
headset-note-reset = Monitory stoją tak, jak układa je układ
headset-note-locked = Rozmieszczenie jest zablokowane. Aby przesuwać monitory, w menu: Przeciąganie, Jeden monitor
headset-note-keyboard-untracked = Gogle nie śledzą klawiatury: okno zostaje tam, gdzie je umieszczono.
headset-note-mic-headset = Aplikacje komputera słyszą mikrofon gogli
headset-note-mic-pc = Aplikacje komputera słyszą mikrofon komputera
headset-note-mic-ask = System zapyta o dostęp do mikrofonu
headset-note-mic-allowed = Zezwolono na dostęp do mikrofonu
headset-note-mic-denied = Brak dostępu do mikrofonu
headset-note-language = Zmieniono język menu
# $pc (String): the PC's name
headset-note-pc-forgotten = { $pc }: usunięto ze sparowanych komputerów
# $pc (String): the PC's name
headset-note-paired = Sparowano z { $pc }
headset-note-no-monitor-in-front = Brak monitora z przodu

## What the PC answered when a request failed

headset-failure-not-connected = Brak połączenia z komputerem
headset-failure-disconnected = Połączenie z komputerem zostało przerwane
headset-failure-timed-out = Komputer nie odpowiada
headset-failure-unsupported = Komputer nie może tego zrobić
headset-failure-not-allowed = Niedozwolone dla tych gogli
headset-failure-unknown-display = Tego ekranu już nie ma
headset-failure-limit = Osiągnięto limit
headset-failure-bad-size = Rozmiar, którego komputer nie tworzy albo gogle nie mogą pokazać
headset-failure-last-display = Ostatni monitor zostaje
headset-failure-no-window = Brak aktywnego okna na komputerze
headset-failure-desktop = Pulpit komputera tego nie zrobił
headset-failure-encoder = Koder komputera się nie uruchomił
headset-failure-capture = Nie udało się przechwycić obrazu
headset-failure-sound = Nie udało się przełączyć dźwięku
headset-failure-not-on-displays = Mysz nie jest na monitorach
headset-failure-no-such-profile = Nie ma takiego profilu
headset-failure-bad-argument = Wartość poza zakresem
headset-failure-other = Nie udało się

## The palm menu's date and the 12-hour clock

# $weekday (String): weekday-0 to weekday-6; $day (Number): the day of the month;
# $month (String): month-0 to month-11
headset-date-format = { $weekday }, { $day } { $month }
headset-weekday-0 = niedz.
headset-weekday-1 = pon.
headset-weekday-2 = wt.
headset-weekday-3 = śr.
headset-weekday-4 = czw.
headset-weekday-5 = pt.
headset-weekday-6 = sob.
headset-month-0 = sty
headset-month-1 = lut
headset-month-2 = mar
headset-month-3 = kwi
headset-month-4 = maj
headset-month-5 = cze
headset-month-6 = lip
headset-month-7 = sie
headset-month-8 = wrz
headset-month-9 = paź
headset-month-10 = lis
headset-month-11 = gru
# $time (String): 2:05; $half: am or pm
headset-time-12h =
    { $half ->
        [am] { $time } AM
       *[pm] { $time } PM
    }
