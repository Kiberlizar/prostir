# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# Parte «Per sviluppatori» del visore, solo nella sua build preview
# (prostir-lang con la feature `preview` aggiunge questo file a lang/it.ftl).

## Impostazioni: per sviluppatori

headset-section-dev = Per sviluppatori
headset-dev-size = Dimensione dei monitor
headset-dev-size-standard = Standard
headset-dev-size-one = 1:1
headset-dev-size-main = 1:1 principale
headset-dev-size-85 = 0,85
headset-dev-reset = Ripristina dimensione
headset-dev-unknown = Questo modello di visore non è noto: solo la dimensione standard.
headset-dev-super-sampling = Smussamento del livello
headset-dev-sharpening = Nitidezza del livello
headset-dev-auto = Auto
headset-dev-auto-line = Auto: k almeno
headset-dev-line-85 = 0,85
headset-dev-line-90 = 0,9
headset-dev-line-100 = 1,0
headset-dev-metrics = Valori accanto al monitor
# $rate (Number): megabits a second
headset-dev-mbit = { $rate } Mbit/s
# $scale (String): headset pixels per monitor pixel, such as 0.98
headset-dev-metrics-scale = { $scale } px del visore per px del monitor
# $rate (String): megabits a second, such as 31.5
headset-dev-metrics-rate = { $rate } Mbit/s
# $size (Number): kilobytes
headset-dev-metrics-keyframe = fotogramma chiave { $size } KB

## Impostazioni: mani, una prova di controllo con le mani (toccare e pizzicare i monitor)

headset-section-dev-hands = Mani (prova)
headset-dev-monitors = Monitor
headset-dev-monitors-on = Tocco e clic
headset-dev-monitors-note = Con tocco e clic, i monitor accettano il tocco di un dito, un pizzico e il grilletto, e ogni mano passa tra tocco e raggio in base alla vicinanza del dito. Clic, tocchi e scorrimenti arrivano a un PC che accetta l'input dal visore; su un altro solo il puntatore segue il raggio.
headset-dev-take = Prendi un monitor con
headset-dev-take-fist = Pugno
headset-dev-take-middle = Pizzico medio
headset-dev-take-hold = Pizzico prolungato
headset-dev-move = Un monitor in mano si sposta
headset-dev-move-as-now = Lungo il raggio
# $power (Number): the power of the reach (1, 2, 3)
headset-dev-move-sphere = Sfera, p = { $power }
headset-dev-hand-look = Aspetto delle mani
headset-dev-hand-standard = Standard
# $percent (Number): how opaque, in percent
headset-dev-hand-percent = { $percent }%
headset-dev-hand-tips = Punte delle dita
headset-dev-models = Mani e controller
headset-dev-models-runtime = Modelli di sistema
headset-dev-models-own = Palline
headset-dev-fx = Effetti
headset-dev-fx-thin = Sottili
headset-dev-fx-standard = Standard
headset-dev-fx-bold = Marcati
headset-dev-record = Registra l'input, 30 s
# $seconds (Number): seconds of the recording left
headset-dev-recording = Registrazione: { $seconds } s
headset-dev-read-feel = Rileggi feel.txt
headset-dev-feel-none = Nessun feel.txt: i numeri standard.
# $changed (Number): numbers that differ from the standard ones; $skipped (Number): lines not taken
headset-dev-feel-read = feel.txt: { $changed } numeri cambiati, { $skipped } righe non prese.
