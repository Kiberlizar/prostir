# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# Testi di Prostir in italiano: un unico file per l'app sul PC, la finestra delle
# impostazioni e l'app nel visore. Ciò che manca qui viene preso da en.ftl.

language-name = Italiano

### PC app

## Testi con un numero: la parola prende la forma che il numero richiede

pc-limit-monitors = Al massimo { $n } { $n ->
    [one] monitor
    [many] di monitor
   *[other] monitor
}
pc-limit-windows = Al massimo { $n } { $n ->
    [one] finestra
    [many] di finestre
   *[other] finestre
}
pc-limit-physical = Al massimo { $n } { $n ->
    [one] schermo del PC
    [many] di schermi del PC
   *[other] schermi del PC
}
pc-quality-custom = Personalizzata: { $n } Mbit/s
pc-limit-streams = Al massimo { $n } { $n ->
    [one] schermo
    [many] di schermi
   *[other] schermi
} in tutto

## src/ctl.rs

pc-ctl-waiting-for-the-headset-asleep = In attesa del visore (in sospensione)
# $port (Number): the port Prostir listens on
pc-ctl-port-taken = Non attivo: la porta { $port } è usata da un altro programma
pc-ctl-not-running = Non attivo
# $why: what the system said
pc-ctl-no-session-bus = Nessun bus di sessione: { $why }
pc-ctl-prostir-is-not-running = Prostir non è in esecuzione
pc-ctl-no-answer-in-time = Nessuna risposta in tempo
# $path: the file the picture is in
pc-ctl-saved-whole = Salvato: { $path } (tutto il desktop)
pc-ctl-saved = Salvato: { $path }
# $id (Number): the new monitor's id
pc-ctl-added-id = Aggiunto, ID { $id }
# $n (Number): seconds left
pc-ctl-pairing-is-open-for = L'abbinamento è aperto per { $n } s
pc-ctl-done = Fatto
pc-ctl-yes = sì
pc-ctl-no = no
pc-ctl-not-asked-yet = non ancora chiesto
pc-ctl-unknown = sconosciuto
pc-ctl-not-available = non disponibile
pc-ctl-on = attivo
pc-ctl-off = disattivo
# $name: the headset's name, $via: USB or Wi-Fi, $n (Number): its virtual monitors
pc-ctl-connected = Connesso: { $name } ({ $via }), monitor: { $n }
pc-ctl-connected-taken-off = Connesso: { $name } ({ $via }, tolto), monitor: { $n }
# $n (Number): the virtual monitors kept
pc-ctl-waiting-for-the-headset-monitors = In attesa del visore, monitor conservati: { $n }
pc-ctl-waiting-for-a-headset = In attesa di un visore
# $interface: the network interface, like wlp3s0
pc-ctl-power-saving-is-on-for-this = Il risparmio energetico è attivo per il Wi-Fi di questo PC ({ $interface }): può ritardare l'immagine di decine di ms. Aiuta un cavo, oppure `nmcli connection modify <connection> 802-11-wireless.powersave 2`
pc-ctl-monitor = monitor
pc-ctl-pc-display = schermo del PC
pc-ctl-window = finestra
# The state of a display in `monitor list`.
# $state: starting, running, failed, absent, kept, paused or other
# $shown: yes or no for a display of the PC, none for any other
# $primary: yes or no
pc-ctl-display-state = { $state ->
    [starting] in avvio
    [running] in esecuzione
    [failed] non riuscito
    [absent] non connesso
    [kept] conservato per il visore
    [paused] in pausa
   *[other] { "" }
}{ $shown ->
    [yes] , mostrato
    [no] , nascosto
   *[none] { "" }
}{ $primary ->
    [yes] , principale
   *[no] { "" }
}
# What a display's encoder made, in `monitor list`; each a number with one decimal.
# $fps: frames a second, $repeats: of them repeated, $mbit: the bitrate, $encode: the time to encode a frame, $max: the longest
pc-ctl-stats = { $fps } fotogrammi/s ({ $repeats } ripetuti), { $mbit } Mbit/s, encoder { $encode } ms (max { $max })
# A headset in `headsets`.
# $role: guest or main, $input: yes or no (the mouse and keyboard are allowed), $connected: yes or no
pc-ctl-headset-state = { $role ->
    [guest] ospite
   *[main] principale
}{ $input ->
    [yes] , mouse e tastiera
   *[no] { "" }
}{ $connected ->
    [yes] , connesso
   *[no] { "" }
}
pc-ctl-prostir-is-not-running-waiting = Prostir non è in esecuzione, in attesa
pc-ctl-prostir-is-running = Prostir è in esecuzione
# $name: the headset's name, $headset: its key, $via: how it connected
pc-ctl-headset-connected = Visore connesso: { $name } ({ $headset }, { $via })
# $headset: its key, $reason: why it left
pc-ctl-headset-disconnected = Visore disconnesso: { $headset } ({ $reason })
pc-ctl-headset-put-on = Visore indossato: { $headset }
pc-ctl-headset-taken-off = Visore tolto: { $headset }
pc-ctl-prostir-did-not-come-on-the = Prostir non è comparso sul bus in tempo
# $how: how it ended, like exit status: 1
pc-ctl-prostir-ended-before-it-started = Prostir è terminato prima di avviarsi ({ $how })
# A mistake in the words after `prostir ctl`.
# $what: what was expected, one of the keys below
# $given: yes when $word, what came instead (in quotes), is said, else no
pc-ctl-error-expected = Atteso: { $what ->
    [on-off] on oppure off
    [preset] un numero di preset
    [preset-range] un preset da 0 a 255
    [display] l'ID di uno schermo
    [mbit] il bitrate in Mbit/s
    [metres] un numero di metri
    [monitor] l'ID di un monitor
    [yaw] l'angolo orizzontale, in gradi
    [pitch] l'angolo verticale, in gradi
    [distance] una distanza in metri
    [width] una larghezza in metri
    [pc] il numero del PC
    [range-of-pc] un numero di PC da 0 a 255
    [seen] il numero della disposizione
    [profile] il nome del profilo, o il suo numero come lo elenca il menu del visore
    [profile-rename] il numero o il nome del profilo, poi il nuovo nome
    [curve] curve flat, gentle o strong
    [monitor-size] WxH
    [monitor-size-scale] WxH, WxH@1.25 o WxH@125%
    [monitor-command] monitor list, add WxH, remove ID, retry ID o primary ID
    [screen] screen show ID o screen hide ID
    [codec] codec h264, hevc o auto
    [sound] sound headset o sound pc
    [forget] un visore (la sua chiave o il nome) oppure --all
    [input] input on|off HEADSET (la sua chiave o il nome)
    [count] yes, no, unasked o status
   *[place] YAW PITCH, distance METRES o width METRES
}{ $given ->
    [yes] , non { $word }
   *[no] { "" }
}
# $word: what came, in quotes
pc-ctl-error-unexpected = Non previsto: { $word }
pc-ctl-error-no-command = Nessun comando { $word }
pc-ctl-error-twice = { $word } è indicato due volte
pc-ctl-error-flags = --cpu funziona solo con codec, --all solo con forget
# The help of `prostir ctl`: what each command does, beside the command, which stays as it is.
pc-ctl-help-status = cosa sta facendo Prostir
pc-ctl-help-watch = cosa succede, una riga per evento, fino a Ctrl+C
pc-ctl-help-profile = un profilo del visore: il suo numero come lo elenca il menu, o il suo nome
pc-ctl-help-profile-rename = dà al profilo N (il suo numero, o un nome di una parola) il nome NEW NAME; senza nome, torna il numero
pc-ctl-help-curve = la curva dei monitor nel visore
pc-ctl-help-distance = la distanza dell'intera disposizione
pc-ctl-help-place = mette il monitor ID nel visore: il suo centro a YAW gradi in orizzontale (a destra oltre 0) e a PITCH gradi in alto, la sua distanza e larghezza in metri; pc N: un monitor di un altro PC, come lo numera `ctl status --json`; seen N: il numero della disposizione a cui si riferisce (di default la più recente)
pc-ctl-help-screenshot = un'immagine di un monitor: dove è stata salvata
pc-ctl-help-input = mouse e tastiera da quel visore (la sua chiave o il nome), consentiti o no
pc-ctl-help-count = conta questo PC tra gli utenti (unasked: chiedi di nuovo)
pc-ctl-help-exit-codes = Codici di uscita: 0 fatto, 1 non riuscito, 2 Prostir non in esecuzione o nessun visore connesso, 3 nessuna risposta in tempo, 64 argomenti errati.

## src/cli.rs

# `prostir --help`
pc-cli-about = Monitor virtuali per KDE Plasma e Hyprland, trasmessi a un Meta Quest 3
pc-cli-about-long =
    Monitor virtuali per KDE Plasma e Hyprland, trasmessi a un Meta Quest 3.

    Senza comando: apre la finestra delle impostazioni e, se serve, avvia Prostir in background.
pc-cli-serve = Esegui in background: attendi il visore e servilo (l'avvio automatico e systemd lo avviano così).
pc-cli-ctl = Chiedi qualcosa a Prostir in esecuzione (`prostir ctl help` elenca i comandi).
pc-cli-mcp = Lo stesso tramite il Model Context Protocol su stdin e stdout, per un agente (`claude mcp add prostir -- prostir mcp`).

## src/platform/mod.rs

# A monitor given as `-m 2560x1440` or `-m 3840x2160@1.5`
pc-spec-expected = Atteso LARGHEZZAxALTEZZA, come 2560x1440, oppure LARGHEZZAxALTEZZA@SCALA, come 3840x2160@1.5
pc-spec-bad-width = La larghezza non è un numero: { $word }
pc-spec-bad-height = L'altezza non è un numero: { $word }
pc-spec-bad-scale = La scala non è un numero: { $word }
# $w, $h (Number): the size in pixels, $scale (Number): the scale, 1 for 100%
pc-spec-out-of-range = Il monitor { $w }x{ $h }@{ $scale } è fuori intervallo

## src/control.rs

pc-control-no-headset-is-connected = Nessun visore connesso
pc-control-headsets-forgotten-not-saved-title = Visori abbinati non salvati
pc-control-headsets-forgotten-not-saved = I visori abbinati sono dimenticati, ma la modifica non è ancora salvata: Prostir continua a provare e, finché non ci riesce, un riavvio tornerebbe a fidarsi di loro. Controlla che il disco abbia spazio e che nella cartella delle impostazioni si possa scrivere

## src/main.rs

pc-main-prostir-in-the-hyprland-config = Prostir nella configurazione di Hyprland
pc-main-change-exec-once-prostir-to-exec = Cambia exec-once = prostir in exec-once = prostir serve: ora prostir da solo apre la finestra delle impostazioni.
pc-main-prostir-is-not-running = Prostir non è in esecuzione
# $port (Number): the port Prostir listens on
pc-main-port-taken = La porta { $port } è usata da un altro programma.
# $why: what the window said
pc-main-window-failed = La finestra delle impostazioni si è fermata: { $why }
pc-main-a-monitor-or-encoder-stopped = Un monitor virtuale o un encoder si è fermato sul PC
pc-main-headsets-not-saved-at-quit = Prostir si è chiuso prima di salvare una modifica ai visori abbinati: dopo un riavvio, un visore dimenticato potrebbe tornare affidabile, o un visore potrebbe riavere mouse e tastiera. Controllali nella finestra di Prostir, in Visori, dopo il prossimo avvio

## src/platform/linux/tray.rs

pc-tray-headset-taken-off-streaming-paused = Visore tolto, trasmissione in pausa
# $via: how it is connected, USB or Wi-Fi
pc-tray-headset-connected = Visore connesso ({ $via })
pc-tray-waiting-for-the-headset = In attesa del visore…
pc-tray-no-virtual-monitors = Nessun monitor virtuale
# $n (Number): how many
pc-tray-virtual-monitors = Monitor virtuali: { $n }
pc-tray-virtual-monitors-mirror = Monitor virtuali: { $n }, uno schermo del PC nel visore
# $code: the code to type in the headset
pc-tray-pairing-code = Codice di abbinamento: { $code }
pc-tray-other-headsets = Altri visori: { $n }
pc-tray-the-desktop-does-not-respond = Il desktop non risponde
pc-tray-no-access-to-the-desktop = Nessun accesso al desktop: vedi le impostazioni
pc-tray-headset-microphone-no-permission = Microfono del visore: nessuna autorizzazione
# $percent (Number): 0 to 100
pc-tray-headset-battery = Batteria del visore: { $percent }%
pc-tray-headset-battery-charging = Batteria del visore: { $percent }%, in carica
pc-tray-bring-the-monitors-in-front = Porta i monitor davanti a me
pc-tray-no-limits = Nessun limite
pc-tray-video-quality = Qualità video
pc-tray-sharper-text-about-2-ms-more = Testo più nitido (circa 2 ms di codifica in più)
pc-tray-count-this-pc-among-users = Conta questo PC tra gli utenti
pc-tray-start-with-the-system = Avvia con il sistema
pc-tray-settings = Impostazioni…
pc-tray-stop-pairing = Interrompi abbinamento
pc-tray-pair-a-new-headset = Abbina un nuovo visore
pc-tray-forget-paired-headsets = Dimentica i visori abbinati
pc-tray-quit = Esci
pc-tray-allow-input = Consenti a { $name } di controllare mouse e tastiera
pc-tray-quality-economy = Economica: 15 Mbit/s
pc-tray-quality-normal = Normale: 30 Mbit/s
pc-tray-quality-high = Alta: 50 Mbit/s
pc-tray-quality-usb-large = Via USB: { $n } Mbit/s per monitor da 2560x1440 in su
# $label: the name of a menu item, $state: `on` or `off`
pc-tray-with-state = { $label }: { $state ->
    [on] attivo
   *[off] disattivo
}

## src/platform/linux/kde/access.rs

pc-kde-needs-wayland = Prostir richiede una sessione Plasma Wayland, e questa usa X11. Esci e scegli «Plasma (Wayland)» nella schermata di accesso.
pc-kde-needs-shortcut-installed = KWin non dà a Prostir l'accesso allo schermo, perché nessuna scorciatoia di applicazione nomina questo programma. Installa Prostir dal suo pacchetto (su Nix: nix profile install, oppure aggiungilo alla configurazione del sistema), così la scorciatoia esiste, poi esci e rientra una volta. Se è già installato, esci e rientra una volta. Con Plasma 6.8 o successivo non serve nessuna scorciatoia.
# $exe: the path of the program that runs
pc-kde-needs-shortcut-built = KWin non dà a questa copia di Prostir l'accesso allo schermo, perché nessuna scorciatoia di applicazione la nomina. Nella cartella dei sorgenti, esegui: scripts/install-kde-shortcut.sh '{ $exe }' e avvia di nuovo Prostir. Se una scorciatoia è già installata, esci e rientra una volta. Con Plasma 6.8 o successivo non serve nessuna scorciatoia.
# $version: KWin's version, like 6.5.6
pc-kde-version = (KWin { $version })
pc-kde-sandboxed = KWin { $version } non dà a Prostir l'accesso allo schermo, perché il programma gira in una sandbox (Flatpak o Snap). Esegui Prostir dal suo pacchetto o da una build, fuori da una sandbox.
pc-kde-not-offered = KWin non offre a Prostir la sua interfaccia di screencast. Se Plasma è stato appena aggiornato, esci e rientra una volta.

## src/platform/linux/sway/mod.rs

pc-sway-no-screencopy = Sway non consente a Prostir di catturare le sue uscite (wlr-screencopy), quindi non si possono mostrare né monitor virtuali né gli schermi di questo PC.

## src/platform/linux/gnome/mod.rs

pc-gnome-no-windows = In GNOME, finestre e focus richiedono un'estensione di GNOME Shell, che questa versione di Prostir non ha.

## src/platform/linux/desktop.rs

# $desktop: the name of the desktop, like Wayfire
pc-desktop-not-supported-yet = Prostir non supporta ancora { $desktop }. Funziona con KDE Plasma, GNOME, Hyprland e Sway.

## src/platform/linux/dialogs.rs

pc-dialogs-a-headset-wants-to-connect-type =
    Un visore vuole connettersi.
    Digita il codice che mostra:
pc-dialogs-code-from-the-headset = { "Codice dal visore: " }

## src/platform/linux/autostart.rs

pc-autostart-starting-with-hyprland = Avvio con Hyprland
pc-autostart-for-prostir-to-wait-for-the = Perché Prostir attenda il visore dopo l'accesso, aggiungi questa riga alla configurazione di Hyprland: exec-once = prostir serve
pc-autostart-starting-with-sway = Avvio con Sway
pc-autostart-add-to-the-sway-config = Perché Prostir attenda il visore dopo l'accesso, aggiungi questa riga alla configurazione di Sway: exec prostir serve

## src/platform/windows/audio.rs

pc-windows-no-sound-to-the-headset-yet = Su Windows l'audio del PC non va ancora al visore
pc-windows-no-microphone-yet = Su Windows il microfono del visore non arriva ancora

## src/platform/windows/system.rs

pc-windows-does-not-run-yet = Prostir non funziona ancora su Windows
pc-windows-no-screenshots-yet = Su Windows gli screenshot non si fanno ancora

## src/platform/windows/watcher.rs

pc-windows-no-system-holds-the-sockets = Su Windows nessun servizio di sistema tiene i socket di Prostir
pc-windows-the-watcher-does-not-run-yet = Il controllo dei socket non funziona ancora su Windows

## src/platform/local_api.rs

pc-local-api-prostir-is-quitting = Prostir si sta chiudendo

## src/local.rs

# $max (Number): the longest name, in bytes
pc-local-a-profile-s-name-is-too = Il nome di un profilo è troppo lungo: al massimo { $max } { $max ->
    [one] byte
    [many] di byte
   *[other] byte
}
# $why: what the encoder of the command said
pc-local-the-command-does-not-fit = Il comando è troppo grande: { $why }
pc-local-it-did-not-work = Non ha funzionato
pc-local-no-headset-is-connected = Nessun visore connesso
pc-local-commands-from-the-pc-go-to = I comandi dal PC vanno al visore principale; è connesso un ospite
pc-local-the-code-six-digits = Il codice: sei cifre
pc-local-no-headset-is-waiting-for-a = Nessun visore attende un codice
pc-local-a-screenshot-is-taken-while-the = Lo screenshot si fa mentre i monitor sono sul desktop
pc-local-no-picture-while-a-pairing-code-is-good = Nessuna immagine finché un codice di abbinamento è valido, perché potrebbe mostrare il codice: riprova quando è stato usato o dopo 5 minuti
pc-local-the-monitors-left-the-desktop-before = I monitor hanno lasciato il desktop prima dello screenshot
pc-local-quality-5-to-100-mbit-s = Qualità: da 5 a 100 Mbit/s
pc-local-starting-with-the-session-is-not = L'avvio con la sessione non si imposta da qui su questo PC
pc-local-the-headset-microphone-is-switched = Il microfono del visore si attiva solo dal visore
pc-local-monitors-are-placed-while-they-are = I monitor si posizionano mentre sono sul desktop
pc-local-the-headset-s-volume-is-changed = Il volume del visore si cambia mentre è connesso
pc-local-this-headset-s-volume-is-not = Il volume di questo visore non si cambia dal PC, solo con i suoi pulsanti
# $which: the key or name that was asked for
pc-local-no-paired-headset = Nessun visore abbinato: { $which }
pc-local-several-headsets-have-this-name-give = Più visori hanno questo nome: indica la chiave
pc-local-access-line-mistyped = La riga di accesso di questo visore in headsets.txt contiene un errore: correggila prima
pc-local-forgetting-not-saved = Il visore è dimenticato, ma la modifica non è ancora salvata: Prostir continua a provare e, finché non ci riesce, un riavvio tornerebbe a fidarsi del visore. Controlla che il disco abbia spazio e che nella cartella delle impostazioni si possa scrivere
pc-local-input-off-not-saved = Mouse e tastiera sono disattivati per questo visore, ma la modifica non è ancora salvata: Prostir continua a provare e, finché non ci riesce, un riavvio li consentirebbe di nuovo. Controlla che il disco abbia spazio e che nella cartella delle impostazioni si possa scrivere
pc-local-the-headset-s-system-does-not = Il sistema del visore non gli consente di registrare con il microfono
# $pid (Number): the program's process number
pc-local-prostir-is-already-running-pid = Prostir è già in esecuzione (processo { $pid }), ma non su questo bus di sessione: la sua finestra si apre dalla sessione in cui è stato avviato
pc-local-prostir-is-already-running = Prostir è già in esecuzione, ma non su questo bus di sessione: la sua finestra si apre dalla sessione in cui è stato avviato
pc-local-this-prostir-was-started-by-another = Questo Prostir è stato avviato da un altro, che non ne ha trovati in esecuzione: non ne avvia altri
pc-local-the-headset-does-not-show-its-arrangement = Il visore non mostra al PC la sua disposizione
pc-local-give-both-angles-or-neither = Indica entrambi gli angoli, orizzontale e verticale, oppure nessuno
pc-local-an-angle-is-out-of-range = L'angolo orizzontale è entro 180 gradi per lato, quello verticale entro 90
pc-local-a-length-is-a-number-of-metres = Una distanza o una larghezza è un numero di metri maggiore di 0
pc-local-give-the-angles-a-distance-or-a-width = Niente da cambiare: indica gli angoli, una distanza o una larghezza
pc-local-the-arrangement-is-not-the-one-this-went-by = La disposizione non è più quella a cui si riferiva questa richiesta
pc-local-the-distance-is-outside-what-the-headset-allows = La distanza è fuori da ciò che il visore consente
pc-local-no-monitors-yet = Il PC non ha ancora monitor
pc-local-volume-0-to-100 = Il volume è un numero da 0 a 100

## src/pairing.rs

pc-pairing-wrong-pairing-codes = Codici di abbinamento errati
pc-pairing-someone-typed-wrong-codes-several = Qualcuno ha digitato più volte codici errati. I nuovi tentativi ora devono attendere.
# $n (Number): minutes
pc-pairing-too-many-wrong-codes-try-again = Troppi codici errati. Riprova tra { $n } min.
pc-pairing-another-headset-is-pairing-with-this = Un altro visore si sta abbinando a questo PC in questo momento. Riprova tra un minuto.
pc-pairing-pairing-is-not-open-on = L'abbinamento non è aperto su questo PC. Sul PC, apri il menu di Prostir e scegli «Abbina un nuovo visore», poi riprova.
pc-pairing-no-code-was-typed-on-the = Nessun codice è stato digitato sul PC
pc-pairing-the-pc-has-no-dialog-for = Il PC non ha una finestra per il codice. Scegli «L'altro modo: codice sul PC, digitalo qui».
pc-pairing-headset = Visore
pc-pairing-headset-paired = Visore abbinato
# $name: the headset's name
pc-pairing-can-connect-now = { $name } ora può connettersi.
pc-pairing-pairing-a-headset = Abbinamento di un visore
pc-pairing-type-this-code-in-the-headset = Digita questo codice nel visore: { $code }
pc-pairing-update-prostir-on-the-pc = Aggiorna Prostir sul PC
# $headset, $pc: the versions of the app in the headset and on the PC
pc-pairing-the-headset-app-is-newer = L'app del visore è più recente: { $headset }, il PC ha { $pc }. prostir.ishawyha.dev
pc-pairing-update-prostir-in-the-headset = Aggiorna Prostir nel visore
pc-pairing-the-headset-app-is-older = L'app del visore è meno recente: { $headset }, il PC ha { $pc }.
# $pc: the version on the PC; the headset did not say its own
pc-pairing-the-headset-app-is-older-unknown = L'app del visore è meno recente. Il PC ha { $pc }.
pc-pairing-the-headset-and-pc-builds-are = Le build del visore e del PC sono di versioni diverse del ramo
pc-pairing-the-headset-has = Il visore ha { $headset }, il PC ha { $pc }. Aggiorna entrambi.

## src/sessions.rs

pc-sessions-this-pc-no-longer-trusts-this = Questo PC non si fida più di questo visore. Abbinali di nuovo.
pc-sessions-another-headset-is-already-connected = Un altro visore è già connesso a questo PC.

## src/session/mod.rs

# $percent (Number): 0 to 100
pc-session-headset-battery = Batteria del visore: { $percent }%.
pc-session-the-headset-battery-is-low = La batteria del visore è scarica
pc-session-the-headset-takes-no-commands = Il visore non accetta comandi
pc-session-the-headset-does-not-answer = Il visore non risponde
pc-session-the-headset-disconnected = Il visore si è disconnesso
pc-session-the-desktop-does-not-respond = Il desktop non risponde
pc-deskside-the-desktop-worker-stopped = Il lavoro di Prostir con il desktop si è fermato sul PC: i monitor non ci sono finché Prostir non si avvia di nuovo

## src/input/mod.rs

pc-input-not-allowed = Il controllo del mouse dal visore non è consentito su questo PC. Si può consentire di nuovo dopo il riavvio di Prostir.
pc-input-unavailable = Il desktop del PC non ha potuto aprire il suo input. Per ora i clic dal visore non fanno nulla.
pc-input-ask-title = Mouse e tastiera
pc-input-ask = { $name } vuole controllare mouse e tastiera di questo PC. Consentire?
pc-input-ask-plain = { $name } vuole controllare mouse e tastiera di questo PC. Puoi consentirlo nella finestra di Prostir, in Visori.
pc-input-ask-allow = Consenti
pc-input-ask-later = Non ora
pc-input-a-headset = Visore

## src/wake.rs

pc-wake-new-headset-nearby = Nuovo visore nelle vicinanze
pc-wake-pair-it = Abbinarlo?
pc-wake-pair = Abbina
pc-wake-to-pair-it-choose-pair-a = Per abbinarlo, scegli «Abbina un nuovo visore» nel menu di Prostir.

## src/errors.rs

pc-errors-the-pc-cannot-do-this = Il PC non può farlo
pc-errors-this-headset-is-not-allowed-to = Questo visore non è autorizzato a farlo
pc-errors-no-such-display = Schermo inesistente
# $w, $h (Number): the size in pixels, $scale (Number): the scale in percent
pc-errors-the-pc-does-not-make-a = Il PC non crea un monitor di { $w }x{ $h } { $scale }%
pc-errors-the-last-monitor-cannot-be-removed = L'ultimo monitor non si può rimuovere
pc-errors-no-active-window-on-the-pc = Nessuna finestra attiva sul PC
pc-errors-the-pc-s-desktop-did-not = Il desktop del PC non l'ha eseguito
pc-errors-the-encoder-did-not-start = L'encoder non si è avviato
pc-errors-the-picture-could-not-be-taken = Non è stato possibile acquisire l'immagine
pc-errors-the-sound-could-not-be-switched = Non è stato possibile cambiare l'audio
pc-errors-the-mouse-is-on-none-of = Il mouse non è su nessuno degli schermi
pc-errors-a-value-out-of-range = Valore fuori intervallo
pc-errors-the-pc-s-screen-is-locked = Lo schermo del PC è bloccato

## src/displays/arrange.rs

pc-displays-arrange-the-order-does-not-match-the = L'ordine non corrisponde ai monitor

## src/displays/encoding.rs

# $n (Number): how many more displays have a note
pc-displays-encoding-more = (+{ $n } altri)
# $w, $h (Number): the picture's size in pixels, $codec: the codec's name
pc-displays-encoding-is-larger-than-the-headset-decodes = { $w }x{ $h } è più grande di ciò che il visore decodifica in { $codec }

## src/displays/parts.rs

# $n (Number): how many it takes
pc-displays-parts-more-streams-than-the-headset-takes = più flussi di quanti ne accetta il visore ({ $n })

## src/displays/sound.rs

pc-displays-sound-the-microphone-is-not-ready-yet = Il microfono non è ancora pronto

## src/encoder/choice.rs

# $encoder: the encoder's name, $max (Number): the sessions it opens at most
pc-encoder-choice-already-has = { $encoder }: ha già { $max } { $max ->
    [one] sessione aperta
    [many] di sessioni aperte
   *[other] sessioni aperte
}, il massimo che apre
# $encoder: the encoder's name, $why: what it said
pc-encoder-choice-did-not-start = { $encoder }: non si è avviato: { $why }
pc-encoder-cannot-turn-over = questa scheda grafica non può capovolgere l'immagine per il visore
# What a display's encoder is, when it is not the best for it.
# $encoder: its name, with the codec; $cpu, $copies, $reasons: yes or no
# $why: the encoders passed over and why, separated by semicolons
pc-encoder-note = { $encoder }{ $cpu ->
    [yes] , codifica sulla CPU
   *[no] { "" }
}{ $copies ->
    [yes] , i fotogrammi passano per la CPU
   *[no] { "" }
}{ $reasons ->
    [yes] { " " }({ $why })
   *[no] { "" }
}

## src/encoder/probe.rs

pc-encoder-probe-no-video-encoder-on-the-pc = Nessun encoder video sul PC. Intel o AMD: installa il plugin VA di GStreamer (gst-plugin-va o gst-plugins-bad) e un driver VA. NVIDIA: il driver NVIDIA e nvcodec da gst-plugins-bad. Qualsiasi scheda grafica: gst-plugins-ugly (x264, codifica sulla CPU).

## src/worker/run/encoders.rs

# $n (Number): how many
pc-worker-run-encoders-encoders-do-not-respond-no-more = { $n ->
    [one] { $n } encoder non risponde: non ne vengono avviati altri
    [many] { $n } di encoder non rispondono: non ne vengono avviati altri
   *[other] { $n } encoder non rispondono: non ne vengono avviati altri
}
# $n (Number): how many times
pc-worker-run-encoders-did-not-respond-times = non ha risposto { $n } { $n ->
    [one] volta
    [many] di volte
   *[other] volte
}
pc-worker-run-encoders-the-source-of-the-frames-fails = la sorgente dei fotogrammi non funziona
pc-worker-run-encoders-no-encoder-for-this-output = nessun encoder per questa uscita
# $number (Number): the monitor's number
pc-worker-run-encoders-another-program-keeps-changing-the = Un altro programma continua a cambiare le dimensioni del monitor { $number }. Condividi la finestra di un'app invece del monitor, poi togli e rimetti il visore.
pc-worker-run-encoders-monitor-size = Dimensione del monitor
# $used, $asked: codec names, like H.264 and HEVC
pc-worker-run-encoders-kept = mantenuto { $used }: { $asked } non si è avviato

## src/worker/run/outputs.rs

pc-worker-run-outputs-its-output-on-the-desktop-is = la sua uscita sul desktop non c'è più
# $number (Number): the monitor's number
pc-worker-run-outputs-a-screen-sharing-program-changed-the = Un programma di condivisione dello schermo ha cambiato le dimensioni del monitor { $number }. Sono ripristinate, ma la condivisione può saltare. Per evitarlo, condividi una finestra invece del monitor.
pc-worker-run-outputs-screen-sharing = Condivisione dello schermo

## src/worker/run/tests.rs

pc-worker-run-tests-kept-h-264-hevc-did-not = mantenuto H.264: HEVC non si è avviato

## src/platform/linux/audio.rs

pc-audio-prostir-headset = Visore Prostir
pc-audio-prostir-internal = Prostir (interno)
pc-audio-prostir-headset-microphone = Microfono del visore Prostir

## src/platform/sound.rs

# $name: the driver, $url: where to get it, $device: the device to choose
pc-sound-needs-driver = Richiede il driver { $name }: { $url }. Dopo l'installazione, scegli «{ $device }» come microfono nei programmi.

### Settings window

## Pagine

window-nav-overview = Panoramica
window-nav-monitors = Monitor
window-nav-headsets = Visori
window-nav-sound = Audio
window-nav-quality = Qualità
window-nav-look = Aspetto
window-quit-prostir = Esci da Prostir
window-close-note-title = Prostir resta in esecuzione
window-close-note = Prostir resta in esecuzione nell'area di notifica. Per riaprire la finestra: l'icona di Prostir nel menu o nell'area di notifica.
window-nav-first-run = Primo avvio

## La riga di stato sotto le pagine

window-side-loading = Connessione a Prostir
window-side-connected = { $name } connesso
window-side-taken-off = { $name } tolto
window-side-connecting = Connessione di { $name }
window-side-waiting = In attesa di un visore
window-side-failed = Un monitor non è stato aggiunto
window-side-not-running = Prostir non è in esecuzione
window-side-silent = Prostir non risponde
window-side-old = Prostir è più vecchio di questa finestra
window-side-no-headsets = Ancora nessun visore

## Panoramica

window-ov-title = Panoramica
window-ov-connected-title = Visore connesso
window-ov-connected-wifi = { $name } via Wi-Fi. Monitor nel visore: { $count }.
window-ov-connected-usb = { $name } via cavo USB. Monitor nel visore: { $count }.
window-ov-wifi-power-save = Il risparmio energetico è attivo per il Wi-Fi di questo PC ({ $interface }). Può ritardare l'immagine di decine di millisecondi. Aiuta un cavo, oppure disattivare il risparmio energetico per questa connessione.
window-ov-taken-off-title = Visore tolto
window-ov-taken-off-body = { $name } è in pausa: i monitor attendono che il visore sia di nuovo indossato.
window-ov-battery = batteria del visore
window-ov-charging = in carica
window-ov-fact-sound = Audio del PC
window-ov-fact-mic = Microfono del visore
window-ov-fact-profile = Profilo
window-ov-profile-none = Nessuno
window-ov-connecting-title = Connessione di { $name }
window-ov-connecting-body = Il visore ha trovato questo PC. Creazione di una connessione cifrata.
window-ov-waiting-title = In attesa di un visore
window-ov-waiting-body = Apri Prostir nel visore vicino a questo PC. Il visore trova il PC da solo quando entrambi sono sulla stessa rete.
window-ov-failed-title = Un monitor non è stato aggiunto
window-ov-failed-body = { $name }: { $reason } Gli altri monitor funzionano.
window-ov-failed-no-reason = { $name } non è stato aggiunto. Gli altri monitor funzionano.
window-ov-retry = Riprova
window-ov-open-monitors = Vai ai monitor
window-ov-no-headsets-title = Abbina il primo visore
window-ov-no-headsets-body = Questo PC non conosce ancora nessun visore. Il primo avvio ti guida in quattro passi.
window-ov-no-headsets-go = Inizia
window-ov-pair-new = Abbina un nuovo visore
window-ov-problems = Richiede attenzione
window-ov-monitors = Monitor nel visore
window-ov-monitors-empty = I monitor compaiono qui quando un visore si connette.
window-ov-pc = Questo PC
window-ov-pc-name = Nome in rete
window-ov-pc-desktop = Desktop
window-ov-autostart = Avvia con il sistema
window-ov-autostart-desc = Prostir attende il visore dopo l'accesso. Non si apre nessuna finestra.
window-ov-autostart-here-not = Si imposta dal desktop su questo PC.
window-ov-counting = Conta questo PC tra gli utenti
window-ov-counting-desc = Una volta al giorno una richiesta che dice soltanto che Prostir è stato usato: nessun nome, indirizzo o impostazione.

## La domanda sul conteggio, finché non c'è risposta

window-count-ask-title = Contare questo PC tra gli utenti di Prostir?
window-count-ask-body = Prostir è gratuito e senza pubblicità. Il numero di PC su cui funziona è l'unico modo per sapere se vale la pena svilupparlo ancora. Una volta al giorno invia la data e nient'altro; la prima volta dice anche che Prostir è stato installato. Non viene inviato nulla su di te.
window-count-ask-later = Inviato tramite GoatCounter. Non viene inviato nulla se non rispondi Sì. La risposta si può cambiare in qualsiasi momento nella pagina Panoramica o nell'area di notifica.
window-count-ask-yes = Sì
window-count-ask-no = No
window-count-ask-yes-name = Sì, conta questo PC
window-count-ask-no-name = No, non contare questo PC
window-count-ask-privacy = Informativa sulla privacy
window-count-ask-privacy-url = https://prostir.ishawyha.dev/privacy.html#counting

## Come sta andando un monitor

window-state-streaming = In trasmissione
window-state-starting = In avvio
window-state-failed = Non aggiunto
window-state-absent = Non connesso
window-state-paused = In pausa
window-state-kept = In attesa del visore
window-state-shown = Mostrato nel visore
window-state-hidden = Nascosto

## Valori brevi

window-sound-in-headset = Nel visore
window-sound-on-pc = Sul PC
window-on = Attivo
window-off = Disattivo
window-percent = { $n }%
window-decimal-separator = ,

## Prostir non è in esecuzione

window-loading-title = Connessione a Prostir
window-nr-title = Prostir non è in esecuzione
window-nr-body = Le impostazioni provengono da Prostir in esecuzione in background. Avvialo e questa finestra si aggiorna da sola.
window-nr-start = Avvia Prostir
window-nr-starting = Avvio di Prostir
window-nr-failed-title = Prostir non si è avviato
window-nr-failed-body = Esegui prostir in un terminale per vedere cosa lo ferma.
window-nr-no-program = Il programma prostir non è stato trovato. Verifica che Prostir sia installato.
window-nr-old-title = Questo Prostir è più vecchio della finestra
window-nr-old-body = Prostir è in esecuzione, ma questa versione non funziona con la finestra delle impostazioni. Aggiorna Prostir, poi riprova.
window-nr-retry = Riprova
window-nr-silent-title = Prostir non risponde
window-nr-silent-body = Prostir è in esecuzione ma non ha risposto a questa finestra. La finestra riprova da sola.
window-nr-no-bus = Non c'è un bus di sessione D-Bus, quindi questa finestra non può raggiungere Prostir.

## Monitor

window-mon-title = Monitor
window-mon-sub = Come li vede il desktop del PC: il mouse si sposta tra i monitor dove si toccano.
window-mon-sub-around = Come i monitor sono disposti intorno a te nel visore. Il visore mette ognuno dove una mano può arrivare.
window-mon-flat = Piatta
window-mon-arc = Intorno a te
window-mon-hint-flat = Trascina un monitor, oppure selezionalo e spostalo con i tasti freccia. Si aggancia al monitor vicino.
window-mon-hint-flat-headset = Il visore imposta la disposizione finché è connesso. Per cambiarla, usa la vista Intorno a te.
window-mon-hint-around = Trascina un monitor, oppure selezionalo e spostalo con i tasti freccia; Maiusc fa passi più grandi. Si aggancia al monitor vicino.
window-mon-ahead = Dritto davanti
window-mon-other-pc = Un altro PC
# $pc (String): the other PC's name; $n (Number): the monitor's place among that PC's monitors
window-mon-other-n = { $pc } { $n }
# $n (String): a distance in metres, such as 1.4
window-mon-metres = { $n } m
# $n (String): a size in inches, such as 43
window-mon-inches = { $n }″
window-mon-distance = Distanza
window-mon-distance-all = Tutti i monitor insieme
window-mon-diagonal = Dimensione
window-mon-held = Questo monitor è in mano nel visore. Si potrà spostare quando viene lasciato.
window-mon-arrange = Disposizione
window-mon-mode = Layout
window-mon-mode-around = Intorno a me
window-mon-mode-wall = Parete
window-mon-mode-lying = Sdraiato
window-mon-curve = Curvatura
window-mon-curve-flat = Piatta
window-mon-curve-gentle = Leggera
window-mon-curve-strong = Forte
window-mon-curve-none = Questo visore non disegna monitor curvi.
window-mon-follow = Segui la testa
window-mon-cinema = Cinema
window-mon-locked = Bloccato
window-mon-line-up = Allinea
window-mon-in-front = Davanti a me
window-mon-reset = Ripristina
window-mon-reset-ask = Ripristinare la disposizione? I monitor si metteranno davanti a te come li dispone il layout, nella dimensione standard.
window-mon-edit-waiting = Compare quando il visore si connette.
window-mon-edit-lacks = Questo visore non permette al PC di cambiare la sua disposizione. Aggiorna Prostir nel visore.
window-mon-edit-off = Il visore non è connesso. La disposizione è mostrata, ma non si può cambiare.
window-mon-edit-cinema = Cinema è attivo. Per spostare i monitor, disattivalo.
window-mon-edit-stale = Un monitor è appena stato spostato nel visore. La vista è aggiornata: riprova.
window-mon-edit-busy = Non ora: un monitor è in mano, oppure Cinema è attivo.
window-mon-edit-slow = Il visore non risponde.
window-mon-empty = Nessun monitor da mostrare per ora.
window-mon-selected = Monitor selezionato
window-mon-none = Seleziona un monitor sulla mappa.
window-mon-size = { $w } × { $h }
window-mon-size-scaled = { $w } × { $h }, scala { $scale }%
window-mon-size-at-scale = { $w } × { $h } · { $scale }%
window-mon-scale = Scala
window-mon-scale-auto-desc = Finché il visore è connesso, sceglie la scala in base alla grandezza con cui mostra il monitor.
window-mon-scale-percent = Scala, %
window-mon-scale-auto = Auto
# $scale (Number): the scale chosen for the monitor, percent
window-mon-scale-auto-at = Auto, { $scale }%
window-mon-main = Monitor principale
window-mon-main-desc = Il pannello e le nuove finestre vanno qui.
window-mon-remove = Rimuovi monitor
window-mon-remove-named = Rimuovi { $name }
window-mon-in-headset = Nel visore
window-mon-shown = Mostrato
window-mon-hidden = Nascosto
window-mon-laptop = Schermo del portatile
window-mon-pc-screen = Schermo del PC
window-mon-add = Aggiungi un monitor
window-mon-add-desc = Un nuovo monitor compare accanto agli altri.
window-mon-placing = { $name }: posizionamento…
window-mon-add-full = Limite raggiunto. Monitor nel visore: { $max }.
window-mon-add-offline = Il monitor compare nel visore quando si connette.
window-mon-failed = Non aggiunto: { $reason }
window-mon-kept = In attesa del visore
window-mon-kept-desc = Conservati per il prossimo visore: compaiono quando si connette.

## Visori

window-hs-title = Visori
window-hs-sub = Visori di cui questo PC si fida. Un nuovo visore richiede un codice una sola volta.
# $address (String): the PC's addresses, separated by commas
window-hs-address = Indirizzo di questo PC, per un visore che non lo trova da solo: { $address }
window-hs-now = Connesso ora
window-hs-last = Ultima connessione { $when }
window-hs-never = Ultima connessione: non nota
window-hs-app = Prostir { $app }, chiave { $key }
window-hs-key = Chiave { $key }
window-hs-input = Controllo di mouse e tastiera
window-hs-input-desc = Clic, rotellina, tocchi e mouse che segue lo sguardo da questo visore.
window-hs-input-ask = { $name } vuole controllare mouse e tastiera di questo PC. Consentire?
window-hs-input-allow = Consenti
window-hs-input-later = Non ora
window-ago-now = adesso
window-ago-minutes = { $n ->
    [one] { $n } minuto fa
    [many] { $n } di minuti fa
   *[other] { $n } minuti fa
}
window-ago-hours = { $n ->
    [one] { $n } ora fa
    [many] { $n } di ore fa
   *[other] { $n } ore fa
}
window-ago-days = { $n ->
    [one] { $n } giorno fa
    [many] { $n } di giorni fa
   *[other] { $n } giorni fa
}
window-hs-forget = Dimentica
window-hs-forget-named = Dimentica { $name }
window-hs-forget-ask = Dimenticare { $name }? Per riconnetterlo servirà un codice.
window-hs-cancel = Annulla
window-hs-empty-title = Ancora nessun visore abbinato
window-hs-empty-body = Apri Prostir nel visore vicino a questo PC e abbinali con un codice.
window-hs-pair-hint = Per abbinare un nuovo visore, apri Prostir al suo interno vicino a questo PC: il PC mostra qui un codice da digitare nel visore.
window-hs-guest-name = { $name } (ospite)
window-hs-profiles = Profili in { $name }
window-hs-profile-n = Profilo { $n }
window-hs-profile-in-use = In uso ora
window-hs-profile-rename = Rinomina
window-hs-profile-rename-named = Rinomina { $name }
window-hs-profile-name = Nuovo nome per { $name }
window-hs-profile-save = Salva
window-hs-profile-number = Un nome non può essere solo un numero: un numero indica la posizione del profilo.
window-hs-profiles-note = Il nome compare nel menu del visore. Un nome vuoto ripristina il numero.

## Abbinamento

window-pair-title = Abbinamento aperto
window-pair-left = Restano { $time }
window-pair-wait = Apri Prostir nel nuovo visore vicino a questo PC. Il visore trova il PC e mostra un codice o ne chiede uno da qui.
window-pair-waiting = In attesa del nuovo visore
window-pair-type = { $name } mostra un codice. Digitalo qui:
window-pair-pc-code = Digita questo codice nel visore:
window-pair-code = Codice dal visore
window-pair-go = Abbina
window-pair-checking = Controllo del codice
window-pair-stop = Interrompi abbinamento
window-pair-attempt = { $name } si sta abbinando ora.
window-pair-stop-attempt = Interrompi questo tentativo
window-pair-wrong = Il codice non corrisponde. Controlla le cifre sul visore e digitalo di nuovo.
window-pair-done = { $name } è abbinato. Da ora si connette da solo.
window-pair-expired = Il tempo per l'abbinamento è scaduto. Riaprilo quando il visore è vicino.
window-pair-reopen = Riapri
window-pair-close = Chiudi
# $address (String): the PC's addresses, separated by commas
window-pair-address = Se il visore non trova il PC da solo, digita al suo interno l'indirizzo del PC: { $address }
window-pair-firewall = Il visore non vede il PC? Consenti le porte 47830/tcp e 47831/udp nel firewall.

## Audio

window-snd-title = Audio
window-snd-sub = L'audio del PC e il microfono del visore.
window-snd-where = Dove suona l'audio del PC
window-snd-where-desc = Nel visore: gli altoparlanti del PC restano muti finché il visore è connesso.
window-snd-volume = Volume
window-snd-volume-desc = Lo stesso dei pulsanti del visore e del sistema.
window-snd-volume-off = Il volume si può cambiare mentre un visore è connesso.
window-snd-volume-headset = Si cambia con i pulsanti del visore.
window-snd-mic = Microfono del visore sul PC
window-snd-mic-desc = I programmi sul PC lo vedono come microfono «Prostir».
window-snd-mic-ready = Il microfono «Prostir» è pronto
window-snd-mic-off = Disattivo: i programmi sul PC non vedono il microfono del visore
window-snd-mic-in-headset = Si attiva e si disattiva nel visore.
window-snd-mic-waiting = Il microfono compare quando un visore si connette.
window-snd-mic-not-allowed = Il visore non ha consentito il microfono. Consentilo per Prostir nelle impostazioni del visore, tra le autorizzazioni delle app.
window-snd-mic-failed = Non è stato possibile creare il microfono: { $reason }

## Qualità

window-q-title = Qualità
window-q-sub = Come i monitor vengono codificati per il visore.
window-q-bitrate = Bitrate
window-q-bitrate-desc = { $n } Mbit/s per ogni monitor ora. Più alto è più nitido e richiede una rete più veloce.
window-q-bitrate-desc-large = { $n } Mbit/s per ogni monitor ora, { $large } per monitor da 2560x1440 in su via USB. Più alto è più nitido e richiede una rete più veloce.
window-q-mbit = { $n }
window-q-sharp = Testo più nitido
window-q-sharp-desc = Un'impostazione dell'encoder più lenta che mantiene più chiaro il testo piccolo.
window-q-sharp-desc-by-size = Un'impostazione dell'encoder più lenta che mantiene più chiaro il testo piccolo. Attiva di default su ogni monitor; uno che con essa non si riesce a codificare in tempo usa l'impostazione più veloce.
window-q-sharp-slowed = Il PC non è riuscito a codificare in tempo alcuni monitor con il testo più nitido, quindi usano l'impostazione più veloce.
window-q-codec = Codec
window-q-codec-desc = HEVC dove il PC e il visore possono, altrimenti H.264.
window-q-cpu = Codifica con il processore
window-q-cpu-desc = Anche dove potrebbe la scheda grafica.
window-q-using-gpu = Ora: { $codec } sulla scheda grafica
window-q-using-cpu = Ora: { $codec } sul processore
window-q-using-none = Parte con i monitor.

## Aspetto

window-look-title = Aspetto
window-look-sub = Tema, tavolozza e lingua di questa finestra.
window-look-theme = Tema
window-look-system = Come nel sistema
window-look-light = Chiaro
window-look-dark = Scuro
window-look-now-light = Il sistema ora è chiaro.
window-look-now-dark = Il sistema ora è scuro.
window-look-now-none = Il sistema non dice quale preferisce: si mostra lo scuro.
window-look-palette = Tavolozza
window-look-palette-ink = Prostir
window-look-palette-graphite = Neutra
window-look-palette-desc = Prostir ha una punta di blu. Neutra è solo grigia, così nulla tinge i monitor.
window-look-lang = Lingua
window-look-lang-more = Altre lingue: metti un file .ftl in { $dir }
window-look-lang-credit = Traduzione: { $names }
window-look-local = Prostir non è in esecuzione: la scelta vale finché questa finestra resta aperta.
window-look-file = File del tema
window-look-file-ok = In uso. Le modifiche al file si vedono subito, senza riavvio.
window-look-file-none = Non c'è nessun file: è in uso il tema integrato. Creane uno per cambiare colori o dimensioni.
window-look-file-issues = Questi valori non sono stati letti; al loro posto si usano quelli integrati:
window-look-file-contrast = Contrasto troppo basso (testo e bordi dei controlli):
window-look-create = Crea il file
window-look-open = Apri la cartella
window-issue-not-toml = Il file non è leggibile come TOML: { $why }
window-issue-format = format = { $value }: questa finestra legge solo il formato 1, quindi nessuna parte del file viene usata.
window-issue-bad = { $at } = { $value } non è valido qui
window-issue-unknown = { $at } non è una chiave nota
window-issue-font = { $at }: il carattere non si può leggere ({ $why })
window-issue-unreadable = Il file non si può leggere: { $why }
window-contrast-line = { $scheme }: { $fg } su { $bg } è { $ratio }:1, serve { $need }:1
window-scheme-light = Chiaro
window-scheme-dark = Scuro

## Primo avvio

window-fr-title = Primo avvio
window-fr-step = Passo { $n } di { $total }
window-fr-back = Indietro
window-fr-next = Avanti
window-fr-done = Fine
window-fr-1-title = Installa Prostir nel visore
window-fr-1-body = Attiva la modalità sviluppatore nel visore, collegalo con un cavo USB e installa prostir.apk della stessa release di Prostir su questo PC.
window-fr-1-link = Apri la pagina delle release
window-fr-2-title = Apri Prostir nel visore vicino a questo PC
window-fr-2-body = Il visore e il PC devono essere sulla stessa rete Wi-Fi. Il visore trova questo PC da solo.
window-fr-2-looking = Ricerca del visore in rete
window-fr-2-found = { $name } vede questo PC
window-fr-2-closed = L'abbinamento è chiuso, quindi un nuovo visore non può trovare questo PC.
window-fr-2-asks = Il visore chiede un codice appena trova questo PC.
window-fr-3-title = Abbina con un codice
window-fr-3-body = Il codice serve una sola volta: dopo, questo visore si connette da solo.
window-fr-3-wait = Quando il visore chiede un codice, il PC lo mostra qui.
window-fr-4-title = Avviare Prostir con il sistema?
window-fr-4-body = Così il visore trova il PC subito dopo l'accesso. Nessuna finestra e nessun lavoro in più: finché non c'è un visore, Prostir resta in attesa.

## Messaggi dopo un'azione

window-notice-failed = Non ha funzionato: { $why }
window-notice-timeout = Prostir non ha risposto in tempo. Riprova.
window-notice-not-running = Prostir non è in esecuzione, quindi la modifica non è stata salvata.
window-notice-broken = Prostir ha risposto qualcosa che questa finestra non capisce: { $why }
window-notice-close = Chiudi il messaggio

### Headset app

## Parole usate in molti punti

headset-off = Off
headset-on = On
headset-show = Mostra
headset-hide = Nascondi
headset-cancel = Annulla
headset-connect = Connetti
headset-menu = Menu
headset-focus = Focus
headset-cinema = Cinema
headset-line-up = Allinea
# $value (Number): a percentage, 40 to 100
headset-percent = { $value }%

## L'intestazione e le schede

headset-status-update-needed = Da aggiornare
headset-status-pairing = Abbinamento…
# $pc (String): the PC's name
headset-status-connected = Connesso a { $pc }
headset-status-searching = Ricerca di un PC…
headset-change-pc = Cambia PC
headset-tab-quick = Rapide
headset-tab-monitors = Monitor
headset-tab-profiles = Profili
headset-tab-settings = Impostazioni

## Il menu sul palmo

headset-wrist-in-front = Davanti
headset-wrist-mouse = Mouse?
headset-wrist-screenshot = Screenshot
# $percent (Number): the headset's battery, 0 to 100
headset-battery-level = { $percent }%
# $percent (Number): the headset's battery, 0 to 100
headset-battery-charging = { $percent }% · in carica

## Prima di un PC: il benvenuto e i PC trovati

headset-welcome-title = Prostir mostra i monitor del tuo PC
# $site (String): Prostir's site, where the PCs it runs on are listed
headset-welcome-pc-app = Quali PC funzionano: { $site }
headset-welcome-install = Installa Prostir sul PC
headset-welcome-start = Avvialo
headset-welcome-start-note = L'icona di Prostir compare nell'area di notifica.
headset-welcome-finds = Il visore trova il PC
headset-welcome-finds-wifi = Sulla stessa rete Wi-Fi.
headset-welcome-finds-wifi-usb = Sulla stessa rete Wi-Fi, oppure con un cavo USB.
headset-connect-searching = Ricerca di PC in rete…
headset-connect-found = Trovato
headset-found-cable = cavo
headset-connect-blocked = è in rete, ma la connessione è bloccata.
headset-connect-allow-port = Consenti la porta TCP 47830 nel firewall del PC.
headset-connect-type-ip = Digita un indirizzo IP
headset-connect-new-title = Nessun PC con Prostir trovato
headset-connect-new-pair = Sul PC, apri il menu di Prostir e scegli «Abbina un nuovo visore».
headset-connect-or-type = Oppure digita l'indirizzo del PC: lo mostra la finestra di Prostir sul PC.
headset-connect-or-usb = Oppure collega il visore al PC con un cavo USB.
headset-connect-silent-title = Il PC non risponde
headset-connect-silent-check = Verifica che Prostir sia in esecuzione sul PC e che il PC sia sulla stessa rete.
# Shown after a PC's name in the list of PCs found
headset-connect-pairing-open = abbinamento aperto
headset-key-delete = Elimina
headset-key-done = Fine

## Abbinamento

# $pc (String): the PC's name
headset-pairing-with = Abbinamento con { $pc }
headset-pairing-failed = Il codice non corrisponde. Riprova
headset-pairing-busy = Un altro visore si sta abbinando a questo PC. Nuovo tentativo tra un momento.
headset-pairing-type-on-pc = Digita questo codice nella finestra di Prostir sul PC:
headset-pairing-once = Serve una sola volta per PC.
headset-pairing-other-way-type-here = L'altro modo: codice sul PC, digitalo qui
headset-pairing-type-pc-code = Digita il codice mostrato dal PC
headset-pairing-where-pc-code = (notifica o icona di Prostir nell'area di notifica):
headset-pairing-other-way-type-on-pc = L'altro modo: codice nel visore, digitalo sul PC
headset-offer-new = Un nuovo PC
headset-offer-wrong-codes = Il codice non corrispondeva più volte
headset-offer-forgotten = Il PC non conosce più questo visore
headset-offer-pc-refused = L'abbinamento non è partito sul PC
headset-offer-own-pc = Abbina il visore solo al tuo PC.
headset-offer-code = Digiterai un codice da un dispositivo nell'altro.
headset-offer-pair = Abbina
headset-offer-try-again = Riprova
headset-offer-pair-again = Abbina di nuovo
headset-offer-not-now = Non ora

## Versioni che non possono connettersi

headset-update-headset = Aggiorna l'app nel visore
headset-update-pc = Aggiorna Prostir sul PC
# $pc (String): the PC app's version; $headset (String): this app's version
headset-update-versions = Il PC ha { $pc }, il visore ha { $headset }.
headset-update-versions-differ = Versioni diverse non possono connettersi.
headset-update-pc-from = Scarica la nuova versione per PC da
headset-update-connects-by-itself = Il visore si connette da solo quando le versioni coincidono.
headset-store-update-library = Aggiorna Prostir nella libreria del visore:
headset-store-update-apk = Installa il nuovo APK da
# $store (String): the name of the store this build comes from
headset-store-not-confirmed = Impossibile confermare che Prostir provenga da { $store }

## I consigli del primo avvio

headset-intro-title = I tuoi monitor sono qui. Alcuni consigli:
headset-intro-menu = Menu
headset-intro-menu-text = Il pulsante tondo sotto il monitor principale, o il pulsante menu o X sul controller sinistro.
headset-intro-move = Sposta un monitor
headset-intro-move-text = Tieni premuto il grip e punta. Con le mani: pizzica e tieni per mezzo secondo.
headset-intro-line-up = Allinea
headset-intro-line-up-text = Il pulsante A chiude gli spazi tra i monitor. Uno lasciato accanto a un altro vi si aggancia.
headset-intro-finger = Con un dito
headset-intro-finger-text = Con le mani in vista, tocca il menu come un tablet.
headset-intro-off = Visore tolto
headset-intro-off-text = Dopo 10 s, finestre, audio e microfono tornano al PC.
headset-intro-done = Capito

## Rapide

headset-profiles = Profili
headset-profile-n = Profilo { $n }
headset-profiles-all = Tutti i profili
headset-profiles-none-short = Ancora nessun profilo
headset-layout-lying = Sdraiato
headset-quick-in-front = Davanti a me
headset-quick-in-front-state = Gira tutto verso di me
headset-keyboard-window = Finestra tastiera
headset-pc-sound = Audio del PC
headset-sound-in-headset = Nel visore
headset-sound-on-pc = Sul PC
headset-microphone = Microfono
headset-quick-mic-headset = Del visore
headset-quick-mic-pc = Del PC
headset-quick-detach = Stacca finestra
headset-quick-detach-full = Già tre: chiudine una
headset-quick-detach-state = La finestra attiva del PC a parte
headset-quick-window-here = Finestra qui
headset-quick-window-here-state = Sul monitor davanti
headset-quick-screenshot = Screenshot
headset-quick-screenshot-state = Del monitor davanti

## Monitor

# $n (String): the monitor's number, as the PC's display settings show it
headset-monitor-n = Monitor { $n }
# $n (Number): the window panel's number, from 1
headset-window-n = Finestra { $n }
headset-place-left = sinistra
headset-place-middle = centro
headset-place-right = destra
headset-place-above = sopra
headset-place-below = sotto
headset-monitor-remove-confirm = Rimuovere? Premi di nuovo
headset-monitor-primary = Principale
headset-monitor-make-primary = Rendi principale
headset-pc-display = Schermo del PC
# $name (String): the PC's name for its display (HDMI-A-1)
headset-pc-display-named = Schermo { $name }
headset-laptop-screen = Schermo del portatile
headset-pc-display-not-connected = non connesso
headset-pc-display-shown = Mostrato
headset-pc-display-hidden = Nascosto
headset-pc-displays = Schermi del PC
headset-pc-display-limit = limite del PC raggiunto
headset-pc-input-off = Il controllo del mouse è disattivato sul PC. Attivalo nella finestra di Prostir sul PC, in Visori.
# $page (Number): the page shown; $pages (Number): how many pages there are
headset-page-of = Pagina { $page } di { $pages }
headset-scale = Scala
headset-scale-auto = Auto
headset-monitors-line-up = Allinea: chiudi gli spazi (pulsante A)
headset-add-monitor = Aggiungi monitor
# $count (Number): how many monitors the PC makes at most
headset-monitors-at-most =
    { $count ->
        [one] Al massimo { $count } monitor
        [many] Al massimo { $count } di monitor
       *[other] Al massimo { $count } monitor
    }
headset-layout = Layout
headset-layout-reset = Ripristina
headset-layout-reset-confirm = Ripristinare? Premi di nuovo
headset-layout-around = Intorno a me
headset-layout-wall = Parete
headset-curve = Curvatura
headset-curve-flat = Piatta
headset-curve-gentle = Leggera
headset-curve-strong = Forte
headset-follow-head = Segui la testa
headset-magnet = Aggancio
headset-drag = Trascina
headset-drag-one = Un monitor
headset-drag-row = Riga
headset-drag-all = Tutti insieme
headset-drag-locked = Bloccato
headset-cinema-screen = Schermo cinema
headset-profile-replace = Sostituire?

## Profili

headset-profile-new = Nuovo profilo
headset-profile-save-here = Salva qui
headset-profile-delete-confirm = Premi di nuovo per eliminare
headset-profiles-none = Disponi i monitor e premi «Nuovo profilo»: la disposizione viene conservata, a una pressione di distanza.
# $count (Number): how many profiles there can be
headset-profiles-at-most =
    { $count ->
        [one] Al massimo { $count } profilo
        [many] Al massimo { $count } di profili
       *[other] Al massimo { $count } profili
    }
headset-profiles-rename-hint = Il nome di un profilo si può cambiare nella finestra di Prostir sul PC.
# $name (String): the profile, as the menu named it ("Profile 2")
headset-note-profile-deleted = Profilo «{ $name }» eliminato
# $count (Number): how many profiles there can be
headset-note-profiles-full =
    { $count ->
        [one] Già { $count } profilo: eliminane uno prima
        [many] Già { $count } di profili: eliminane uno prima
       *[other] Già { $count } profili: eliminane uno prima
    }

## Impostazioni

headset-section-look = Aspetto
headset-section-controls = Controlli
headset-section-sound = Audio
headset-section-language = Lingua
headset-section-pc = PC
headset-section-paired = PC abbinati
headset-section-help = Aiuto

## Impostazioni: aspetto

headset-background = Sfondo
headset-background-black = Nero
headset-background-room = Stanza
headset-background-dimmed = Attenuato
headset-background-own = Foto propria
headset-background-own-where = Foto propria: un'immagine a 360° salvata come
headset-sky-night = Notte
headset-sky-sunset = Tramonto
headset-sky-space = Spazio
headset-sky-aurora = Aurora
headset-focus-dim-others = Oscura gli altri
headset-focus-note = I monitor senza il mouse si scuriscono.
headset-keyboard-window-note = Mostra la scrivania reale. Posizionala sopra la tastiera.
headset-keyboard-window-note-tracked = Mostra la scrivania reale. Si muove con la tastiera finché il visore la vede.
headset-keyboard-window-follows = Si posa sopra la tastiera e si muove con essa.
headset-rest = Promemoria di pausa
headset-rest-every-20 = Ogni 20 min
headset-rest-hourly = Ogni ora
headset-brightness = Luminosità dei monitor

## Impostazioni: controlli

headset-hands = Mani
headset-hands-use = Mostra e usa
headset-gaze-mouse = Il mouse segue lo sguardo
headset-gaze-mouse-note = Guarda un altro monitor e il mouse si sposta lì.
headset-gaze-mouse-unavailable = Questo PC non permette di spostare il mouse.
headset-menu-size = Dimensione menu
headset-menu-size-normal = Normale
headset-menu-size-large = Grande
headset-palm-menu = Menu sul palmo
headset-palm-menu-left = Mano sinistra
headset-palm-menu-right = Mano destra
headset-display-rate = Frequenza del visore
headset-display-rate-normal = { $hz } Hz
headset-display-rate-saver = { $hz } Hz, più autonomia
headset-display-rate-note = Il video va a 60 fotogrammi al secondo: { $hz } Hz li mantiene tutti.
headset-display-rate-now = Lo schermo ora mostra { $hz } Hz.
headset-menu-button = Pulsante tondo del menu vicino al monitor

## Impostazioni: audio

headset-sound-plays = L'audio del PC suona
headset-sound-apps-hear = Le app del PC sentono
headset-sound-mic-headset = Il mic del visore
headset-sound-mic-pc = Il mic del PC
headset-sound-mic-denied-1 = Prostir non può usare il microfono. Consentilo nelle
headset-sound-mic-denied-2 = impostazioni del visore (autorizzazioni delle app).
headset-sound-ask-again = Chiedi di nuovo
headset-sound-from-screen = Audio dallo schermo
headset-sound-from-screen-note = L'audio arriva dal monitor con la finestra che lo riproduce.
headset-sound-about-1 = Finché il visore è connesso, l'audio del PC suona al suo interno
headset-sound-about-2 = e le app del PC sentono il microfono del visore.
headset-sound-about-3 = Il microfono si attiva solo mentre un'app registra.
headset-sound-about-4 = Se togli il visore, entrambi tornano al PC.

## Impostazioni: lingua, ora e data

headset-language-title = Lingua del menu · Language
headset-language-like-pc = Come il PC
headset-language-like-system = Come il sistema
headset-language-more = Altre…
# $language (String): the language's code (de, pt-BR)
headset-language-problems = Alcune righe del file della lingua { $language } non si sono potute leggere: appaiono in inglese
# $language (String): the language's code (de, pt-BR)
headset-language-missing = Nessun file per la lingua { $language }: il menu resta in inglese
headset-time = Ora
headset-date = Data
headset-date-like-menu = Come il menu

## Impostazioni: il PC

headset-pc-not-connected = Disponibile mentre un PC è connesso.
headset-pc-quality = Qualità video
headset-pc-quality-economy = Economica
headset-pc-quality-normal = Normale
headset-pc-quality-high = Alta
headset-pc-encoding-on = Codifica su
headset-pc-gpu = Scheda grafica
headset-pc-cpu = Processore
headset-pc-codec = Codec
headset-pc-codec-note = HEVC: il testo più nitido. H.264: meno memoria sul PC.
headset-pc-sharp = Testo più nitido (+2 ms)
headset-pc-notifications = Notifiche del PC nel visore
headset-no-limits = Nessun limite
headset-no-limits-note = Più monitor e schermi di quelli consigliati da Prostir. Possono saltare dei fotogrammi e il visore può scaldarsi e scaricarsi più in fretta.
headset-streams-at-most = { $count ->
    [one] Questo visore mostra al massimo { $count } schermo alla volta
    [many] Questo visore mostra al massimo { $count } di schermi alla volta
   *[other] Questo visore mostra al massimo { $count } schermi alla volta
}
headset-add-limit-together = { $count ->
    [one] Fino a { $count } monitor o schermo del PC
    [many] Fino a { $count } di monitor e schermi del PC
   *[other] Fino a { $count } monitor e schermi del PC
}
headset-paired-pcs = PC abbinati
headset-paired-none = Nessuno
headset-paired-forget-confirm = Dimenticare? Di nuovo
headset-paired-forget = Dimentica
# $count (Number): how many more paired PCs there are
headset-paired-more = E altri { $count }

## Impostazioni: aiuto

headset-hint-finger = Dito: tocca un pulsante, o trascina il menu da un punto vuoto
headset-hint-hand = Mano da lontano: pizzica per premere, pizzica e tieni per spostare
headset-hint-rest = Palmo in giù: la mano riposa e non punta. Palmo di lato: la mano punta.
headset-hint-controller = Controller: il grilletto preme, il grip sposta
headset-hint-stick = Levetta mentre tieni: distanza e dimensione. A: allinea
headset-help-show-tips = Mostra di nuovo i consigli
headset-help-translators = Traduzione: { $names }

## Intorno ai monitor

headset-attach = Attacca
headset-adding-monitor = Aggiunta di un monitor…

## Messaggi

headset-ask-waiting = In corso…
headset-rest-eyes = Riposa gli occhi: guarda in lontananza per 20 secondi
headset-rest-hour = Un'ora nel visore: è il momento di una breve pausa
# $path (String): where the PC saved the picture
headset-toast-screenshot-saved = Screenshot salvato: { $path }
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-saved = Salvato in «{ $name }»
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-switched = Passato a «{ $name }»
# $error (String): what went wrong, as the system says it
headset-error-send = Impossibile inviare al PC: { $error }
headset-error-not-connected = Non connesso a un PC
# $name (String): the display's name; $size (String): its size, 5120×1440;
# $codec (String): H264 or H265
headset-error-too-big = { $name }: { $size } ({ $codec }) è troppo grande perché questo visore lo mostri
# $error (String): what went wrong, as the system says it
headset-error-cameras = Fotocamere non disponibili: { $error }
headset-error-cameras-lost = Le fotocamere hanno smesso di funzionare: «Stanza» e «Attenuato» tornano quando l'app riparte.
headset-error-keyboard-window = La finestra tastiera non si può mostrare ora: si riprova al prossimo avvio dell'app.
# $count (Number): how many monitors are hidden, 1 or more
headset-layers-hidden = { $count ->
    [one] Troppo da mostrare insieme: per ora il monitor più lontano è nascosto
    [many] Troppo da mostrare insieme: per ora i { $count } di monitor più lontani sono nascosti
   *[other] Troppo da mostrare insieme: per ora i { $count } monitor più lontani sono nascosti
}
## L'immagine di un monitor, sotto il suo nome nel menu
headset-video-trouble = Nessuna immagine, ripristino…
headset-display-paused = In pausa
headset-picture-no-room = Per ora non entra
headset-display-paused-locked = In pausa: lo schermo del PC è bloccato
headset-display-paused-secure = In pausa: il PC chiede un permesso sul proprio schermo
# $codec (String): the video's codec, H.264 or H.265
headset-video-no-decoder = questo visore non ha un decoder { $codec }
# $codec (String): H.264 or H.265; $size (String): the picture's size, 7680 × 2160
headset-video-bad-size = questo visore non decodifica { $codec } a { $size }
headset-video-no-surface = il visore non ha potuto mostrare questa immagine
headset-video-stopped = il decoder video si è fermato
headset-video-undecodable = il visore non ha potuto decodificare questa immagine
# $reason (String): why, one of the lines above
headset-video-not-shown = Non mostrato: { $reason }
# $name (String): the monitor, as the menu names it ("Monitor 2"); $reason (String): why, one of the lines above
headset-video-failed = { $name } non è mostrato: { $reason }
# $typed (String): what was typed
headset-error-not-ip = «{ $typed }» non è un indirizzo IP
# $error (String): what went wrong, as the system says it
headset-error-save-settings = Impossibile salvare le impostazioni: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-desk = Impossibile salvare la disposizione: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-profiles = Impossibile salvare i profili: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-keyboard = Impossibile salvare dove si trova la finestra tastiera: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-files = Impossibile salvare le modifiche: { $error }
# Said after "Could not save ...: " when the file is left as it is (made by a newer version of the app, or unreadable)
headset-save-left = il file è di un'altra versione o illeggibile, lasciato com'è
headset-pc-usb = PC (USB)
headset-bye-pc-quit = L'app del PC è stata chiusa
headset-bye-forgotten = Il PC non conosce più questo visore. Abbinali di nuovo
headset-bye-pc-ended = Il PC ha terminato la connessione
headset-bye-stopped-on-pc = Condivisione dello schermo interrotta sul PC
headset-bye-silence = Nessuna connessione al PC

## Sotto il pulsante premuto nel menu

headset-note-monitor-added = Monitor aggiunto
headset-note-monitor-removed = Monitor rimosso
headset-note-window-closed = La finestra è tornata sui monitor
headset-note-primary = Ora è il monitor principale
headset-note-display-shown = Lo schermo del PC è mostrato
headset-note-display-hidden = Lo schermo del PC è nascosto
headset-note-scale = Scala cambiata
headset-note-scale-auto = La scala segue le dimensioni del monitor
headset-note-no-limits-on = Consentiti più monitor e schermi
headset-note-no-limits-off = Limiti consigliati di nuovo attivi
headset-note-sound-headset = L'audio del PC suona nel visore
headset-note-sound-pc = L'audio del PC suona sul PC
headset-note-encoding = Impostazioni video applicate
headset-note-window-detached = Finestra staccata
headset-note-window-here = Finestra spostata qui
headset-note-layout = Monitor disposti di nuovo
headset-note-lined-up = Spazi chiusi
headset-note-in-front = Tutto è davanti a te
headset-note-reset = I monitor sono disposti come previsto dal layout
headset-note-locked = La disposizione è bloccata. Per spostare i monitor, nel menu: Trascina, Un monitor
headset-note-keyboard-untracked = Il visore non traccia la tastiera: la finestra resta dove è stata posizionata.
headset-note-mic-headset = Le app del PC sentono il microfono del visore
headset-note-mic-pc = Le app del PC sentono il microfono del PC
headset-note-mic-ask = Il sistema chiederà l'accesso al microfono
headset-note-mic-allowed = Accesso al microfono consentito
headset-note-mic-denied = Nessun accesso al microfono
headset-note-language = Lingua del menu cambiata
# $pc (String): the PC's name
headset-note-pc-forgotten = { $pc } rimosso dai PC abbinati
# $pc (String): the PC's name
headset-note-paired = Abbinato a { $pc }
headset-note-no-monitor-in-front = Nessun monitor davanti a te

## Cosa ha risposto il PC quando una richiesta è fallita

headset-failure-not-connected = Nessuna connessione al PC
headset-failure-disconnected = La connessione al PC si è interrotta
headset-failure-timed-out = Il PC non risponde
headset-failure-unsupported = Il PC non può farlo
headset-failure-not-allowed = Non consentito a questo visore
headset-failure-unknown-display = Quello schermo non c'è più
headset-failure-limit = Limite raggiunto
headset-failure-bad-size = Una dimensione che il PC non crea o che il visore non può mostrare
headset-failure-last-display = L'ultimo monitor resta
headset-failure-no-window = Nessuna finestra attiva sul PC
headset-failure-desktop = Il desktop del PC non l'ha eseguito
headset-failure-encoder = L'encoder del PC non si è avviato
headset-failure-capture = Impossibile acquisire l'immagine
headset-failure-sound = Non è stato possibile cambiare l'audio
headset-failure-not-on-displays = Il mouse non è sui monitor
headset-failure-no-such-profile = Profilo inesistente
headset-failure-bad-argument = Valore fuori intervallo
headset-failure-other = Non ha funzionato

## La data del menu sul palmo e l'orologio a 12 ore

# $weekday (String): weekday-0 to weekday-6; $day (Number): the day of the month;
# $month (String): month-0 to month-11
headset-date-format = { $weekday } { $day } { $month }
headset-weekday-0 = dom
headset-weekday-1 = lun
headset-weekday-2 = mar
headset-weekday-3 = mer
headset-weekday-4 = gio
headset-weekday-5 = ven
headset-weekday-6 = sab
headset-month-0 = gen
headset-month-1 = feb
headset-month-2 = mar
headset-month-3 = apr
headset-month-4 = mag
headset-month-5 = giu
headset-month-6 = lug
headset-month-7 = ago
headset-month-8 = set
headset-month-9 = ott
headset-month-10 = nov
headset-month-11 = dic
# $time (String): 2:05; $half: am or pm
headset-time-12h =
    { $half ->
        [am] { $time } AM
       *[pm] { $time } PM
    }
