# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# La parte «Para desarrollo» del visor, solo en su compilación preview
# (prostir-lang con la característica `preview` añade este archivo a lang/es.ftl).

## Ajustes: para desarrollo

headset-section-dev = Para desarrollo
headset-dev-size = Tamaño de los monitores
headset-dev-size-standard = Estándar
headset-dev-size-one = 1:1
headset-dev-size-main = 1:1 principal
headset-dev-size-85 = 0,85
headset-dev-reset = Restablecer tamaño
headset-dev-unknown = Este modelo de visor no se conoce: solo el tamaño estándar.
headset-dev-super-sampling = Suavizado de capas
headset-dev-sharpening = Nitidez de capas
headset-dev-auto = Auto
headset-dev-auto-line = Auto: k mínimo
headset-dev-line-85 = 0,85
headset-dev-line-90 = 0,9
headset-dev-line-100 = 1,0
headset-dev-metrics = Números por monitor
# $rate (Number): megabits a second
headset-dev-mbit = { $rate } Mbit/s
# $scale (String): headset pixels per monitor pixel, such as 0.98
headset-dev-metrics-scale = { $scale } px del visor por px del monitor
# $rate (String): megabits a second, such as 31.5
headset-dev-metrics-rate = { $rate } Mbit/s
# $size (Number): kilobytes
headset-dev-metrics-keyframe = fotograma clave { $size } KB

## Ajustes: manos, una prueba de control con las manos (tocar y pellizcar monitores)

headset-section-dev-hands = Manos (prueba)
headset-dev-monitors = Monitores
headset-dev-monitors-on = Tocar y hacer clic
headset-dev-monitors-note = Con tocar y hacer clic, los monitores aceptan el toque de la yema de un dedo, un pellizco y el gatillo, y cada mano cambia entre el toque y su rayo según lo cerca que esté la yema. Los clics, toques y desplazamientos llegan a un PC que acepta entrada del visor; en cualquier otro solo el puntero sigue al rayo.
headset-dev-take = Tomar un monitor con
headset-dev-take-fist = Puño
headset-dev-take-middle = Pellizco con dedo medio
headset-dev-take-hold = Pellizco sostenido
headset-dev-move = Un monitor en la mano se mueve
headset-dev-move-as-now = A lo largo del rayo
# $power (Number): the power of the reach (1, 2, 3)
headset-dev-move-sphere = Esfera, p = { $power }
headset-dev-hand-look = Aspecto de las manos
headset-dev-hand-standard = Estándar
# $percent (Number): how opaque, in percent
headset-dev-hand-percent = { $percent } %
headset-dev-hand-tips = Yemas de los dedos
headset-dev-models = Manos y mandos
headset-dev-models-runtime = Modelos del sistema
headset-dev-models-own = Esferas
headset-dev-fx = Efectos
headset-dev-fx-thin = Fino
headset-dev-fx-standard = Estándar
headset-dev-fx-bold = Grueso
headset-dev-record = Grabar la entrada, 30 s
# $seconds (Number): seconds of the recording left
headset-dev-recording = Grabando: { $seconds } s
headset-dev-read-feel = Leer feel.txt de nuevo
headset-dev-feel-none = No hay feel.txt: se usan los números estándar.
# $changed (Number): numbers that differ from the standard ones; $skipped (Number): lines not taken
headset-dev-feel-read = feel.txt: { $changed } números cambiados, { $skipped } líneas no tomadas.
