# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# La partie « Pour le développement » du casque, uniquement dans sa version preview
# (prostir-lang avec la fonctionnalité `preview` ajoute ce fichier à lang/fr.ftl).

## Paramètres : pour le développement

headset-section-dev = Pour le développement
headset-dev-size = Taille des écrans
headset-dev-size-standard = Standard
headset-dev-size-one = 1:1
headset-dev-size-main = 1:1 principal
headset-dev-size-85 = 0,85
headset-dev-reset = Réinitialiser la taille
headset-dev-unknown = Ce modèle de casque n'est pas connu : seulement la taille standard.
headset-dev-super-sampling = Lissage de couche
headset-dev-sharpening = Netteté de couche
headset-dev-auto = Auto
headset-dev-auto-line = Auto : k au moins
headset-dev-line-85 = 0,85
headset-dev-line-90 = 0,9
headset-dev-line-100 = 1,0
headset-dev-metrics = Chiffres par écran
# $rate (Number): megabits a second
headset-dev-mbit = { $rate } Mbit/s
# $scale (String): headset pixels per monitor pixel, such as 0.98
headset-dev-metrics-scale = { $scale } px casque par px écran
# $rate (String): megabits a second, such as 31.5
headset-dev-metrics-rate = { $rate } Mbit/s
# $size (Number): kilobytes
headset-dev-metrics-keyframe = image clé { $size } Ko

## Paramètres : mains, un essai de commande avec les mains (toucher et pincer les écrans)

headset-section-dev-hands = Mains (essai)
headset-dev-monitors = Écrans
headset-dev-monitors-on = Toucher et clic
headset-dev-monitors-note = Avec toucher et clic, les écrans réagissent au toucher d'un bout de doigt, à un pincement et à la gâchette, et chaque main passe du toucher à son rayon selon la distance du bout du doigt. Les clics, touchers et défilements arrivent sur un PC qui accepte les entrées du casque ; sur tout autre, seul le pointeur suit le rayon.
headset-dev-take = Prendre un écran avec
headset-dev-take-fist = Poing
headset-dev-take-middle = Pincement du majeur
headset-dev-take-hold = Pincement maintenu
headset-dev-move = Un écran en main se déplace
headset-dev-move-as-now = Le long du rayon
# $power (Number): the power of the reach (1, 2, 3)
headset-dev-move-sphere = Sphère, p = { $power }
headset-dev-hand-look = Aspect des mains
headset-dev-hand-standard = Standard
# $percent (Number): how opaque, in percent
headset-dev-hand-percent = { $percent } %
headset-dev-hand-tips = Bouts des doigts
headset-dev-models = Mains et contrôleurs
headset-dev-models-runtime = Modèles du système
headset-dev-models-own = Boules
headset-dev-fx = Effets
headset-dev-fx-thin = Fin
headset-dev-fx-standard = Standard
headset-dev-fx-bold = Épais
headset-dev-record = Enregistrer les entrées, 30 s
# $seconds (Number): seconds of the recording left
headset-dev-recording = Enregistrement : { $seconds } s
headset-dev-read-feel = Relire feel.txt
headset-dev-feel-none = Pas de feel.txt : valeurs standard.
# $changed (Number): numbers that differ from the standard ones; $skipped (Number): lines not taken
headset-dev-feel-read = feel.txt : { $changed } valeurs modifiées, { $skipped } lignes ignorées.
