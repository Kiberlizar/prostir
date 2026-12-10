# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# Część „Dla deweloperów” w goglach, tylko w ich kompilacji preview
# (prostir-lang z cechą `preview` dodaje ten plik do lang/pl.ftl).

## Ustawienia: dla deweloperów

headset-section-dev = Dla deweloperów
headset-dev-size = Rozmiar monitora
headset-dev-size-standard = Standardowy
headset-dev-size-one = 1:1
headset-dev-size-main = 1:1 główny
headset-dev-size-85 = 0,85
headset-dev-reset = Resetuj rozmiar
headset-dev-unknown = Ten model gogli nie jest znany: tylko rozmiar standardowy.
headset-dev-super-sampling = Wygładzanie warstw
headset-dev-sharpening = Wyostrzanie warstw
headset-dev-auto = Auto
headset-dev-auto-line = Auto: k co najmniej
headset-dev-line-85 = 0,85
headset-dev-line-90 = 0,9
headset-dev-line-100 = 1,0
headset-dev-metrics = Liczby przy monitorze
# $rate (Number): megabits a second
headset-dev-mbit = { $rate } Mbit/s
# $scale (String): headset pixels per monitor pixel, such as 0.98
headset-dev-metrics-scale = { $scale } px gogli na px monitora
# $rate (String): megabits a second, such as 31.5
headset-dev-metrics-rate = { $rate } Mbit/s
# $size (Number): kilobytes
headset-dev-metrics-keyframe = klatka kluczowa { $size } KB

## Ustawienia: ręce, próba sterowania dłońmi (dotykanie i szczypanie monitorów)

headset-section-dev-hands = Ręce (próba)
headset-dev-monitors = Monitory
headset-dev-monitors-on = Dotyk i kliknięcie
headset-dev-monitors-note = Przy dotyku i kliknięciu monitory przyjmują dotyk czubka palca, szczypnięcie i spust, a każda ręka przełącza się między dotykiem a promieniem zależnie od tego, jak blisko jest czubek palca. Kliknięcia, dotknięcia i przewijanie docierają do komputera, który przyjmuje wejście z gogli; na każdym innym za promieniem podąża tylko wskaźnik.
headset-dev-take = Chwytaj monitor
headset-dev-take-fist = Pięścią
headset-dev-take-middle = Środkowym szczypnięciem
headset-dev-take-hold = Przytrzymanym szczypnięciem
headset-dev-move = Monitor w ręce porusza się
headset-dev-move-as-now = Wzdłuż promienia
# $power (Number): the power of the reach (1, 2, 3)
headset-dev-move-sphere = Sfera, p = { $power }
headset-dev-hand-look = Wygląd rąk
headset-dev-hand-standard = Standardowe
# $percent (Number): how opaque, in percent
headset-dev-hand-percent = { $percent }%
headset-dev-hand-tips = Czubki palców
headset-dev-models = Ręce i kontrolery
headset-dev-models-runtime = Modele systemowe
headset-dev-models-own = Kulki
headset-dev-fx = Efekty
headset-dev-fx-thin = Cienkie
headset-dev-fx-standard = Standardowe
headset-dev-fx-bold = Wyraziste
headset-dev-record = Nagraj wejście, 30 s
# $seconds (Number): seconds of the recording left
headset-dev-recording = Nagrywanie: { $seconds } s
headset-dev-read-feel = Odczytaj feel.txt ponownie
headset-dev-feel-none = Brak feel.txt: liczby standardowe.
# $changed (Number): numbers that differ from the standard ones; $skipped (Number): lines not taken
headset-dev-feel-read = feel.txt: zmieniono liczb: { $changed }, pominięto linii: { $skipped }.
