# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# Textes de Prostir en français : un seul fichier pour l'application du PC, la fenêtre
# des paramètres et l'application du casque. Ce qui manque ici est repris de en.ftl,
# message par message.
#
# Un identifiant de message commence par le programme qui l'affiche : `pc-` (application
# du PC), `window-` (fenêtre des paramètres), `headset-` (application du casque). Un
# commentaire `# $nom` au-dessus d'un message dit ce que sont ses variables. Les pluriels
# suivent les règles du français : one (0 et 1), many (les millions entiers, comme
# 1 000 000 d'écrans) et other, qui reste la forme par défaut.

language-name = Français

### PC app

## Textes avec un nombre : le mot prend la forme du pluriel que le nombre demande

pc-limit-monitors = Maximum : { $n } { $n ->
    [one] écran
    [many] d'écrans
   *[other] écrans
}
pc-limit-windows = Maximum : { $n } { $n ->
    [one] fenêtre
    [many] de fenêtres
   *[other] fenêtres
}
pc-limit-physical = Maximum : { $n } { $n ->
    [one] écran du PC
    [many] d'écrans du PC
   *[other] écrans du PC
}
pc-quality-custom = Personnalisée : { $n } Mbit/s
pc-limit-streams = Maximum : { $n } { $n ->
    [one] écran
    [many] d'écrans
   *[other] écrans
} au total

## src/ctl.rs

pc-ctl-waiting-for-the-headset-asleep = En attente du casque (en veille)
# $port (Number): the port Prostir listens on
pc-ctl-port-taken = Non lancé : le port { $port } est utilisé par un autre programme
pc-ctl-not-running = Non lancé
# $why: what the system said
pc-ctl-no-session-bus = Pas de bus de session : { $why }
pc-ctl-prostir-is-not-running = Prostir n'est pas lancé
pc-ctl-no-answer-in-time = Pas de réponse à temps
# $path: the file the picture is in
pc-ctl-saved-whole = Enregistré : { $path } (tout le bureau)
pc-ctl-saved = Enregistré : { $path }
# $id (Number): the new monitor's id
pc-ctl-added-id = Ajouté, id { $id }
# $n (Number): seconds left
pc-ctl-pairing-is-open-for = Association ouverte pendant { $n } s
pc-ctl-done = Terminé
pc-ctl-yes = oui
pc-ctl-no = non
pc-ctl-not-asked-yet = pas encore demandé
pc-ctl-unknown = inconnu
pc-ctl-not-available = indisponible
pc-ctl-on = activé
pc-ctl-off = désactivé
# $name: the headset's name, $via: USB or Wi-Fi, $n (Number): its virtual monitors
pc-ctl-connected = Connecté : { $name } ({ $via }), écrans : { $n }
pc-ctl-connected-taken-off = Connecté : { $name } ({ $via }, retiré), écrans : { $n }
# $n (Number): the virtual monitors kept
pc-ctl-waiting-for-the-headset-monitors = En attente du casque, écrans conservés : { $n }
pc-ctl-waiting-for-a-headset = En attente d'un casque
# $interface: the network interface, like wlp3s0
pc-ctl-power-saving-is-on-for-this = L'économie d'énergie est activée sur le Wi-Fi de ce PC ({ $interface }) : elle peut retarder l'image de plusieurs dizaines de ms. Un câble aide, ou `nmcli connection modify <connexion> 802-11-wireless.powersave 2`
pc-ctl-monitor = écran
pc-ctl-pc-display = écran du PC
pc-ctl-window = fenêtre
# The state of a display in `monitor list`.
# $state: starting, running, failed, absent, kept, paused or other
# $shown: yes or no for a display of the PC, none for any other
# $primary: yes or no
pc-ctl-display-state = { $state ->
    [starting] démarrage
    [running] actif
    [failed] échec
    [absent] non connecté
    [kept] gardé pour le casque
    [paused] en pause
   *[other] { "" }
}{ $shown ->
    [yes] , affiché
    [no] , masqué
   *[none] { "" }
}{ $primary ->
    [yes] , principal
   *[no] { "" }
}
# What a display's encoder made, in `monitor list`; each a number with one decimal.
# $fps: frames a second, $repeats: of them repeated, $mbit: the bitrate, $encode: the time to encode a frame, $max: the longest
pc-ctl-stats = { $fps } images/s ({ $repeats } répétées), { $mbit } Mbit/s, encodeur { $encode } ms (max { $max })
# A headset in `headsets`.
# $role: guest or main, $input: yes or no (the mouse and keyboard are allowed), $connected: yes or no
pc-ctl-headset-state = { $role ->
    [guest] invité
   *[main] principal
}{ $input ->
    [yes] , souris et clavier
   *[no] { "" }
}{ $connected ->
    [yes] , connecté
   *[no] { "" }
}
pc-ctl-prostir-is-not-running-waiting = Prostir n'est pas lancé, en attente
pc-ctl-prostir-is-running = Prostir est lancé
# $name: the headset's name, $headset: its key, $via: how it connected
pc-ctl-headset-connected = Casque connecté : { $name } ({ $headset }, { $via })
# $headset: its key, $reason: why it left
pc-ctl-headset-disconnected = Casque déconnecté : { $headset } ({ $reason })
pc-ctl-headset-put-on = Casque mis : { $headset }
pc-ctl-headset-taken-off = Casque retiré : { $headset }
pc-ctl-prostir-did-not-come-on-the = Prostir n'est pas apparu sur le bus à temps
# $how: how it ended, like exit status: 1
pc-ctl-prostir-ended-before-it-started = Prostir s'est arrêté avant de démarrer ({ $how })
# A mistake in the words after `prostir ctl`.
# $what: what was expected, one of the keys below
# $given: yes when $word, what came instead (in quotes), is said, else no
pc-ctl-error-expected = Attendu : { $what ->
    [on-off] on ou off
    [preset] un numéro de préréglage
    [preset-range] un préréglage de 0 à 255
    [display] l'id d'un écran
    [mbit] le débit en Mbit/s
    [metres] un nombre de mètres
    [monitor] l'id d'un écran
    [yaw] l'angle latéral, en degrés
    [pitch] l'angle vers le haut, en degrés
    [distance] une distance en mètres
    [width] une largeur en mètres
    [pc] le numéro du PC
    [range-of-pc] un numéro de PC de 0 à 255
    [seen] le numéro de la disposition
    [profile] le nom du profil, ou son numéro comme dans le menu du casque
    [profile-rename] le numéro ou le nom du profil, puis son nouveau nom
    [curve] curve flat, gentle ou strong
    [monitor-size] WxH
    [monitor-size-scale] WxH, WxH@1.25 ou WxH@125%
    [monitor-command] monitor list, add WxH, remove ID, retry ID ou primary ID
    [screen] screen show ID ou screen hide ID
    [codec] codec h264, hevc ou auto
    [sound] sound headset ou sound pc
    [forget] un casque (sa clé ou son nom) ou --all
    [input] input on|off HEADSET (sa clé ou son nom)
    [count] yes, no, unasked ou status
   *[place] YAW PITCH, distance METRES ou width METRES
}{ $given ->
    [yes] , pas { $word }
   *[no] { "" }
}
# $word: what came, in quotes
pc-ctl-error-unexpected = Inattendu : { $word }
pc-ctl-error-no-command = Aucune commande { $word }
pc-ctl-error-twice = { $word } est donné deux fois
pc-ctl-error-flags = --cpu ne fonctionne qu'avec codec, --all qu'avec forget
# The help of `prostir ctl`: what each command does, beside the command, which stays as it is.
pc-ctl-help-status = ce que fait Prostir
pc-ctl-help-watch = ce qui se passe, une ligne chacun, jusqu'à Ctrl+C
pc-ctl-help-profile = un profil du casque : son numéro comme dans son menu, ou son nom
pc-ctl-help-profile-rename = donne au profil N (son numéro, ou un nom d'un seul mot) le nom NEW NAME ; sans nom, redonne son numéro
pc-ctl-help-curve = la courbure des écrans dans le casque
pc-ctl-help-distance = la distance de toute la disposition
pc-ctl-help-place = place l'écran ID dans le casque : son centre à YAW degrés sur le côté (à droite au-dessus de 0) et à PITCH degrés vers le haut, sa distance et sa largeur en mètres ; pc N : un écran d'un autre PC, numéroté comme dans `ctl status --json` ; seen N : le numéro de la disposition utilisée (la plus récente par défaut)
pc-ctl-help-screenshot = une image d'un écran : où elle a été enregistrée
pc-ctl-help-input = la souris et le clavier de ce casque (sa clé ou son nom), autorisés ou non
pc-ctl-help-count = compter ce PC parmi les utilisateurs (unasked : redemander)
pc-ctl-help-exit-codes = Codes de sortie : 0 terminé, 1 échec, 2 Prostir non lancé ou aucun casque connecté, 3 pas de réponse à temps, 64 arguments incorrects.

## src/cli.rs

# `prostir --help`
pc-cli-about = Écrans virtuels pour KDE Plasma et Hyprland, diffusés vers un Meta Quest 3
pc-cli-about-long =
    Écrans virtuels pour KDE Plasma et Hyprland, diffusés vers un Meta Quest 3.

    Sans commande : ouvre la fenêtre des paramètres, en lançant Prostir en arrière-plan s'il n'est pas lancé.
pc-cli-serve = Fonctionner en arrière-plan : attendre le casque et le servir (le démarrage automatique et systemd le lancent ainsi).
pc-cli-ctl = Interroger le Prostir en cours (`prostir ctl help` liste les commandes).
pc-cli-mcp = La même chose via le Model Context Protocol sur stdin et stdout, pour un agent (`claude mcp add prostir -- prostir mcp`).

## src/platform/mod.rs

# A monitor given as `-m 2560x1440` or `-m 3840x2160@1.5`
pc-spec-expected = Attendu : LARGEURxHAUTEUR, comme 2560x1440, ou LARGEURxHAUTEUR@ÉCHELLE, comme 3840x2160@1.5
pc-spec-bad-width = La largeur n'est pas un nombre : { $word }
pc-spec-bad-height = La hauteur n'est pas un nombre : { $word }
pc-spec-bad-scale = L'échelle n'est pas un nombre : { $word }
# $w, $h (Number): the size in pixels, $scale (Number): the scale, 1 for 100%
pc-spec-out-of-range = L'écran { $w }x{ $h }@{ $scale } est hors limites

## src/control.rs

pc-control-no-headset-is-connected = Aucun casque n'est connecté
pc-control-headsets-forgotten-not-saved-title = Casques associés non enregistrés
pc-control-headsets-forgotten-not-saved = Les casques associés sont oubliés, mais ce n'est pas encore enregistré : Prostir continue d'essayer et, tant qu'il n'y arrive pas, un redémarrage leur ferait de nouveau confiance. Vérifiez que le disque a de la place et que le dossier des paramètres est accessible en écriture

## src/main.rs

pc-main-prostir-in-the-hyprland-config = Prostir dans la configuration de Hyprland
pc-main-change-exec-once-prostir-to-exec = Remplacez exec-once = prostir par exec-once = prostir serve : un simple prostir ouvre maintenant la fenêtre des paramètres.
pc-main-prostir-is-not-running = Prostir n'est pas lancé
# $port (Number): the port Prostir listens on
pc-main-port-taken = Le port { $port } est utilisé par un autre programme.
# $why: what the window said
pc-main-window-failed = La fenêtre des paramètres s'est arrêtée : { $why }
pc-main-a-monitor-or-encoder-stopped = Un écran virtuel ou un encodeur s'est arrêté sur le PC
pc-main-headsets-not-saved-at-quit = Prostir s'est fermé avant d'enregistrer une modification des casques associés : après un redémarrage, un casque oublié pourrait de nouveau être approuvé, ou un casque pourrait retrouver la souris et le clavier. Vérifiez-les dans la fenêtre Prostir, sous Casques, après le prochain démarrage

## src/platform/linux/tray.rs

pc-tray-headset-taken-off-streaming-paused = Casque retiré, diffusion en pause
# $via: how it is connected, USB or Wi-Fi
pc-tray-headset-connected = Casque connecté ({ $via })
pc-tray-waiting-for-the-headset = En attente du casque…
pc-tray-no-virtual-monitors = Aucun écran virtuel
# $n (Number): how many
pc-tray-virtual-monitors = Écrans virtuels : { $n }
pc-tray-virtual-monitors-mirror = Écrans virtuels : { $n }, un écran du PC dans le casque
# $code: the code to type in the headset
pc-tray-pairing-code = Code d'association : { $code }
pc-tray-other-headsets = Autres casques : { $n }
pc-tray-the-desktop-does-not-respond = Le bureau ne répond pas
pc-tray-no-access-to-the-desktop = Pas d'accès au bureau : voir la fenêtre des paramètres
pc-tray-headset-microphone-no-permission = Micro du casque : pas d'autorisation
# $percent (Number): 0 to 100
pc-tray-headset-battery = Batterie du casque : { $percent } %
pc-tray-headset-battery-charging = Batterie du casque : { $percent } %, en charge
pc-tray-bring-the-monitors-in-front = Ramener les écrans devant moi
pc-tray-no-limits = Sans limites
pc-tray-video-quality = Qualité vidéo
pc-tray-sharper-text-about-2-ms-more = Texte plus net (environ 2 ms d'encodage en plus)
pc-tray-count-this-pc-among-users = Compter ce PC parmi les utilisateurs
pc-tray-start-with-the-system = Lancer avec le système
pc-tray-settings = Paramètres…
pc-tray-stop-pairing = Arrêter l'association
pc-tray-pair-a-new-headset = Associer un nouveau casque
pc-tray-forget-paired-headsets = Oublier les casques associés
pc-tray-quit = Quitter
pc-tray-allow-input = Laisser { $name } contrôler souris et clavier
pc-tray-quality-economy = Économique : 15 Mbit/s
pc-tray-quality-normal = Normale : 30 Mbit/s
pc-tray-quality-high = Élevée : 50 Mbit/s
pc-tray-quality-usb-large = Par USB : { $n } Mbit/s pour les écrans de 2560x1440 et plus
# $label: the name of a menu item, $state: `on` or `off`
pc-tray-with-state = { $label } : { $state ->
    [on] activé
   *[off] désactivé
}

## src/platform/linux/kde/access.rs

pc-kde-needs-wayland = Prostir a besoin d'une session Plasma Wayland, et celle-ci utilise X11. Déconnectez-vous et choisissez « Plasma (Wayland) » sur l'écran de connexion.
pc-kde-needs-shortcut-installed = KWin ne donne pas à Prostir l'accès à l'écran, car aucun raccourci d'application ne désigne ce programme. Installez Prostir depuis son paquet (sous Nix : nix profile install, ou ajoutez-le à la configuration du système) pour que son raccourci existe, puis déconnectez-vous et reconnectez-vous une fois. S'il est déjà installé, déconnectez-vous et reconnectez-vous une fois. Plasma 6.8 ou plus récent n'a pas besoin de raccourci.
# $exe: the path of the program that runs
pc-kde-needs-shortcut-built = KWin ne donne pas à cette copie de Prostir l'accès à l'écran, car aucun raccourci d'application ne la désigne. Dans le dossier des sources, lancez : scripts/install-kde-shortcut.sh '{ $exe }' puis relancez Prostir. Si un raccourci est déjà installé, déconnectez-vous et reconnectez-vous une fois. Plasma 6.8 ou plus récent n'a pas besoin de raccourci.
# $version: KWin's version, like 6.5.6
pc-kde-version = (KWin { $version })
pc-kde-sandboxed = KWin { $version } ne donne pas à Prostir l'accès à l'écran, car le programme s'exécute dans un bac à sable (Flatpak ou Snap). Lancez Prostir depuis son paquet ou depuis une compilation, hors d'un bac à sable.
pc-kde-not-offered = KWin ne propose pas son interface de capture d'écran à Prostir. Si Plasma vient d'être mis à jour, déconnectez-vous et reconnectez-vous une fois.

## src/platform/linux/sway/mod.rs

pc-sway-no-screencopy = Sway ne laisse pas Prostir capturer ses sorties (wlr-screencopy), donc ni les écrans virtuels ni les écrans de ce PC ne peuvent être affichés.

## src/platform/linux/gnome/mod.rs

pc-gnome-no-windows = Sous GNOME, les fenêtres et le focus demandent une extension de GNOME Shell, que cette version de Prostir n'a pas.

## src/platform/linux/desktop.rs

# $desktop: the name of the desktop, like Wayfire
pc-desktop-not-supported-yet = Prostir ne prend pas encore en charge { $desktop }. Il fonctionne avec KDE Plasma, GNOME, Hyprland et Sway.

## src/platform/linux/dialogs.rs

pc-dialogs-a-headset-wants-to-connect-type =
    Un casque veut se connecter.
    Saisissez le code qu'il affiche :
pc-dialogs-code-from-the-headset = { "Code du casque : " }

## src/platform/linux/autostart.rs

pc-autostart-starting-with-hyprland = Lancement avec Hyprland
pc-autostart-for-prostir-to-wait-for-the = Pour que Prostir attende le casque après la connexion, ajoutez cette ligne à la configuration de Hyprland : exec-once = prostir serve
pc-autostart-starting-with-sway = Lancement avec Sway
pc-autostart-add-to-the-sway-config = Pour que Prostir attende le casque après la connexion, ajoutez cette ligne à la configuration de Sway : exec prostir serve

## src/platform/windows/audio.rs

pc-windows-no-sound-to-the-headset-yet = Le son du PC ne va pas encore vers le casque sous Windows
pc-windows-no-microphone-yet = Le micro du casque n'arrive pas encore dans Windows

## src/platform/windows/system.rs

pc-windows-does-not-run-yet = Prostir ne fonctionne pas encore sous Windows
pc-windows-no-screenshots-yet = Les captures d'écran ne sont pas encore disponibles sous Windows

## src/platform/windows/watcher.rs

pc-windows-no-system-holds-the-sockets = Sous Windows, aucun service système ne garde les sockets de Prostir
pc-windows-the-watcher-does-not-run-yet = Le surveillant des sockets ne fonctionne pas encore sous Windows

## src/platform/local_api.rs

pc-local-api-prostir-is-quitting = Prostir se ferme

## src/local.rs

# $max (Number): the longest name, in bytes
pc-local-a-profile-s-name-is-too = Le nom d'un profil est trop long : { $max } { $max ->
    [one] octet
    [many] d'octets
   *[other] octets
} au plus
# $why: what the encoder of the command said
pc-local-the-command-does-not-fit = La commande ne tient pas : { $why }
pc-local-it-did-not-work = L'opération a échoué
pc-local-no-headset-is-connected = Aucun casque n'est connecté
pc-local-commands-from-the-pc-go-to = Les commandes du PC vont au casque principal ; un invité est connecté
pc-local-the-code-six-digits = Le code : six chiffres
pc-local-no-headset-is-waiting-for-a = Aucun casque n'attend de code
pc-local-a-screenshot-is-taken-while-the = Une capture est prise tant que les écrans sont sur le bureau
pc-local-no-picture-while-a-pairing-code-is-good = Pas d'image tant qu'un code d'association est valide, car elle pourrait le montrer : réessayez quand il est utilisé ou après 5 minutes
pc-local-the-monitors-left-the-desktop-before = Les écrans ont quitté le bureau avant la capture
pc-local-quality-5-to-100-mbit-s = Qualité : de 5 à 100 Mbit/s
pc-local-starting-with-the-session-is-not = Le lancement avec la session ne se règle pas d'ici sur ce PC
pc-local-the-headset-microphone-is-switched = Le micro du casque s'active et se désactive uniquement dans le casque
pc-local-monitors-are-placed-while-they-are = Les écrans sont placés tant qu'ils sont sur le bureau
pc-local-the-headset-s-volume-is-changed = Le volume du casque se règle tant qu'il est connecté
pc-local-this-headset-s-volume-is-not = Le volume de ce casque ne se règle pas depuis le PC, seulement avec ses boutons
# $which: the key or name that was asked for
pc-local-no-paired-headset = Aucun casque associé : { $which }
pc-local-several-headsets-have-this-name-give = Plusieurs casques ont ce nom : indiquez sa clé
pc-local-access-line-mistyped = La ligne d'accès de ce casque dans headsets.txt contient une erreur : corrigez-la d'abord
pc-local-forgetting-not-saved = Le casque est oublié, mais ce n'est pas encore enregistré : Prostir continue d'essayer et, tant qu'il n'y arrive pas, un redémarrage lui ferait de nouveau confiance. Vérifiez que le disque a de la place et que le dossier des paramètres est accessible en écriture
pc-local-input-off-not-saved = La souris et le clavier sont désactivés pour ce casque, mais ce n'est pas encore enregistré : Prostir continue d'essayer et, tant qu'il n'y arrive pas, un redémarrage les autoriserait de nouveau. Vérifiez que le disque a de la place et que le dossier des paramètres est accessible en écriture
pc-local-the-headset-s-system-does-not = Le système du casque ne lui permet pas d'enregistrer son micro
# $pid (Number): the program's process number
pc-local-prostir-is-already-running-pid = Prostir est déjà lancé (processus { $pid }), mais pas sur ce bus de session : sa fenêtre s'ouvre depuis la session où il a démarré
pc-local-prostir-is-already-running = Prostir est déjà lancé, mais pas sur ce bus de session : sa fenêtre s'ouvre depuis la session où il a démarré
pc-local-this-prostir-was-started-by-another = Ce Prostir a été lancé par un autre, qui n'en a trouvé aucun en cours : il n'en lance pas d'autre
pc-local-the-headset-does-not-show-its-arrangement = Le casque ne montre pas sa disposition au PC
pc-local-give-both-angles-or-neither = Donnez les deux angles, latéral et vertical, ou aucun
pc-local-an-angle-is-out-of-range = L'angle latéral va jusqu'à 180 degrés de chaque côté, l'angle vertical jusqu'à 90
pc-local-a-length-is-a-number-of-metres = Une distance ou une largeur est un nombre de mètres supérieur à 0
pc-local-give-the-angles-a-distance-or-a-width = Rien à changer : donnez les angles, une distance ou une largeur
pc-local-the-arrangement-is-not-the-one-this-went-by = La disposition n'est plus celle sur laquelle cette demande reposait
pc-local-the-distance-is-outside-what-the-headset-allows = La distance est hors de ce que le casque permet
pc-local-no-monitors-yet = Le PC n'a pas encore d'écrans
pc-local-volume-0-to-100 = Le volume est un nombre de 0 à 100

## src/pairing.rs

pc-pairing-wrong-pairing-codes = Codes d'association incorrects
pc-pairing-someone-typed-wrong-codes-several = Des codes incorrects ont été saisis plusieurs fois. Les nouvelles tentatives doivent maintenant attendre.
# $n (Number): minutes
pc-pairing-too-many-wrong-codes-try-again = Trop de codes incorrects. Réessayez dans { $n } min.
pc-pairing-another-headset-is-pairing-with-this = Un autre casque s'associe à ce PC en ce moment. Réessayez dans une minute.
pc-pairing-pairing-is-not-open-on = L'association n'est pas ouverte sur ce PC. Sur le PC, ouvrez le menu Prostir et choisissez « Associer un nouveau casque », puis réessayez.
pc-pairing-no-code-was-typed-on-the = Aucun code n'a été saisi sur le PC
pc-pairing-the-pc-has-no-dialog-for = Le PC n'a pas de boîte de dialogue pour le code. Choisissez « L'autre méthode : code sur le PC, à saisir ici ».
pc-pairing-headset = Casque
pc-pairing-headset-paired = Casque associé
# $name: the headset's name
pc-pairing-can-connect-now = { $name } peut maintenant se connecter.
pc-pairing-pairing-a-headset = Association d'un casque
pc-pairing-type-this-code-in-the-headset = Saisissez ce code dans le casque : { $code }
pc-pairing-update-prostir-on-the-pc = Mettre à jour Prostir sur le PC
# $headset, $pc: the versions of the app in the headset and on the PC
pc-pairing-the-headset-app-is-newer = L'application du casque est plus récente : { $headset }, le PC a { $pc }. prostir.ishawyha.dev
pc-pairing-update-prostir-in-the-headset = Mettre à jour Prostir dans le casque
pc-pairing-the-headset-app-is-older = L'application du casque est plus ancienne : { $headset }, le PC a { $pc }.
# $pc: the version on the PC; the headset did not say its own
pc-pairing-the-headset-app-is-older-unknown = L'application du casque est plus ancienne. Le PC a { $pc }.
pc-pairing-the-headset-and-pc-builds-are = Les compilations du casque et du PC viennent de versions différentes de la branche
pc-pairing-the-headset-has = Le casque a { $headset }, le PC a { $pc }. Mettez les deux à jour.

## src/sessions.rs

pc-sessions-this-pc-no-longer-trusts-this = Ce PC ne fait plus confiance à ce casque. Associez-les de nouveau.
pc-sessions-another-headset-is-already-connected = Un autre casque est déjà connecté à ce PC.

## src/session/mod.rs

# $percent (Number): 0 to 100
pc-session-headset-battery = Batterie du casque : { $percent } %.
pc-session-the-headset-battery-is-low = La batterie du casque est faible
pc-session-the-headset-takes-no-commands = Le casque n'accepte aucune commande
pc-session-the-headset-does-not-answer = Le casque ne répond pas
pc-session-the-headset-disconnected = Le casque s'est déconnecté
pc-session-the-desktop-does-not-respond = Le bureau ne répond pas
pc-deskside-the-desktop-worker-stopped = Le travail de Prostir avec le bureau s'est arrêté sur le PC : les moniteurs sont absents jusqu'au prochain démarrage de Prostir

## src/input/mod.rs

pc-input-not-allowed = Le contrôle de la souris depuis le casque n'est pas autorisé sur ce PC. Il pourra être autorisé de nouveau après le redémarrage de Prostir.
pc-input-unavailable = Le bureau du PC n'a pas pu ouvrir son entrée. Les clics du casque ne font rien pour le moment.
pc-input-ask-title = Souris et clavier
pc-input-ask = { $name } veut contrôler la souris et le clavier de ce PC. Autoriser ?
pc-input-ask-plain = { $name } veut contrôler la souris et le clavier de ce PC. Vous pouvez l'autoriser dans la fenêtre Prostir, sous Casques.
pc-input-ask-allow = Autoriser
pc-input-ask-later = Pas maintenant
pc-input-a-headset = Casque

## src/wake.rs

pc-wake-new-headset-nearby = Nouveau casque à proximité
pc-wake-pair-it = L'associer ?
pc-wake-pair = Associer
pc-wake-to-pair-it-choose-pair-a = Pour l'associer, choisissez « Associer un nouveau casque » dans le menu Prostir.

## src/errors.rs

pc-errors-the-pc-cannot-do-this = Le PC ne peut pas faire cela
pc-errors-this-headset-is-not-allowed-to = Ce casque n'est pas autorisé à faire cela
pc-errors-no-such-display = Écran introuvable
# $w, $h (Number): the size in pixels, $scale (Number): the scale in percent
pc-errors-the-pc-does-not-make-a = Le PC ne crée pas d'écran de { $w }x{ $h } { $scale } %
pc-errors-the-last-monitor-cannot-be-removed = Le dernier écran ne peut pas être supprimé
pc-errors-no-active-window-on-the-pc = Aucune fenêtre active sur le PC
pc-errors-the-pc-s-desktop-did-not = Le bureau du PC n'a pas exécuté l'action
pc-errors-the-encoder-did-not-start = L'encodeur n'a pas démarré
pc-errors-the-picture-could-not-be-taken = L'image n'a pas pu être capturée
pc-errors-the-sound-could-not-be-switched = Le son n'a pas pu être basculé
pc-errors-the-mouse-is-on-none-of = La souris n'est sur aucun écran
pc-errors-a-value-out-of-range = Valeur hors limites
pc-errors-the-pc-s-screen-is-locked = L'écran du PC est verrouillé

## src/displays/arrange.rs

pc-displays-arrange-the-order-does-not-match-the = L'ordre ne correspond pas aux écrans

## src/displays/encoding.rs

# $n (Number): how many more displays have a note
pc-displays-encoding-more = (+{ $n } autres)
# $w, $h (Number): the picture's size in pixels, $codec: the codec's name
pc-displays-encoding-is-larger-than-the-headset-decodes = { $w }x{ $h } dépasse ce que le casque décode en { $codec }

## src/displays/parts.rs

# $n (Number): how many it takes
pc-displays-parts-more-streams-than-the-headset-takes = plus de flux que le casque n'en accepte ({ $n })

## src/displays/sound.rs

pc-displays-sound-the-microphone-is-not-ready-yet = Le micro n'est pas encore prêt

## src/encoder/choice.rs

# $encoder: the encoder's name, $max (Number): the sessions it opens at most
pc-encoder-choice-already-has = { $encoder } : déjà { $max } { $max ->
    [one] session ouverte
    [many] de sessions ouvertes
   *[other] sessions ouvertes
}, le maximum
# $encoder: the encoder's name, $why: what it said
pc-encoder-choice-did-not-start = { $encoder } : n'a pas démarré : { $why }
pc-encoder-cannot-turn-over = cette carte graphique ne peut pas retourner l'image pour le casque
# What a display's encoder is, when it is not the best for it.
# $encoder: its name, with the codec; $cpu, $copies, $reasons: yes or no
# $why: the encoders passed over and why, separated by semicolons
pc-encoder-note = { $encoder }{ $cpu ->
    [yes] , encodage sur le processeur
   *[no] { "" }
}{ $copies ->
    [yes] , les images passent par le processeur
   *[no] { "" }
}{ $reasons ->
    [yes] { " " }({ $why })
   *[no] { "" }
}

## src/encoder/probe.rs

pc-encoder-probe-no-video-encoder-on-the-pc = Aucun encodeur vidéo sur le PC. Intel ou AMD : installez le plugin GStreamer VA (gst-plugin-va ou gst-plugins-bad) et un pilote VA. NVIDIA : le pilote NVIDIA et nvcodec de gst-plugins-bad. Toute carte graphique : gst-plugins-ugly (x264, encodage sur le processeur).

## src/worker/run/encoders.rs

# $n (Number): how many
pc-worker-run-encoders-encoders-do-not-respond-no-more = { $n ->
    [one] { $n } encodeur ne répond pas : aucun autre n'est lancé
    [many] { $n } d'encodeurs ne répondent pas : aucun autre n'est lancé
   *[other] { $n } encodeurs ne répondent pas : aucun autre n'est lancé
}
# $n (Number): how many times
pc-worker-run-encoders-did-not-respond-times = n'a pas répondu { $n } { $n ->
    [one] fois
    [many] de fois
   *[other] fois
}
pc-worker-run-encoders-the-source-of-the-frames-fails = la source des images est en panne
pc-worker-run-encoders-no-encoder-for-this-output = aucun encodeur pour cette sortie
# $number (Number): the monitor's number
pc-worker-run-encoders-another-program-keeps-changing-the = Un autre programme change sans cesse la taille de l'écran { $number }. Dans ce programme, partagez une fenêtre d'application plutôt que l'écran, puis retirez le casque et remettez-le.
pc-worker-run-encoders-monitor-size = Taille de l'écran
# $used, $asked: codec names, like H.264 and HEVC
pc-worker-run-encoders-kept = { $used } conservé : { $asked } n'a pas démarré

## src/worker/run/outputs.rs

pc-worker-run-outputs-its-output-on-the-desktop-is = sa sortie sur le bureau a disparu
# $number (Number): the monitor's number
pc-worker-run-outputs-a-screen-sharing-program-changed-the = Un programme de partage d'écran a modifié la taille de l'écran { $number }. Sa taille est rétablie, mais le partage peut sauter. Pour l'éviter, partagez une fenêtre d'application plutôt que l'écran.
pc-worker-run-outputs-screen-sharing = Partage d'écran

## src/worker/run/tests.rs

pc-worker-run-tests-kept-h-264-hevc-did-not = H.264 conservé : HEVC n'a pas démarré

## src/platform/linux/audio.rs

pc-audio-prostir-headset = Casque Prostir
pc-audio-prostir-internal = Prostir (interne)
pc-audio-prostir-headset-microphone = Micro du casque Prostir

## src/platform/sound.rs

# $name: the driver, $url: where to get it, $device: the device to choose
pc-sound-needs-driver = Nécessite le pilote { $name } : { $url }. Une fois installé, choisissez « { $device } » comme micro dans les programmes.

### Settings window

## Pages

window-nav-overview = Aperçu
window-nav-monitors = Écrans
window-nav-headsets = Casques
window-nav-sound = Son
window-nav-quality = Qualité
window-nav-look = Apparence
window-quit-prostir = Quitter Prostir
window-close-note-title = Prostir reste actif
window-close-note = Prostir reste actif dans la zone de notification. Pour le rouvrir : l'icône Prostir dans le menu ou dans la zone de notification.
window-nav-first-run = Premier lancement

## La ligne d'état sous les pages

window-side-loading = Connexion à Prostir
window-side-connected = { $name } connecté
window-side-taken-off = { $name } retiré
window-side-connecting = { $name } se connecte
window-side-waiting = En attente d'un casque
window-side-failed = Un écran n'a pas été ajouté
window-side-not-running = Prostir n'est pas lancé
window-side-silent = Prostir ne répond pas
window-side-old = Prostir est plus ancien que cette fenêtre
window-side-no-headsets = Aucun casque pour l'instant

## Aperçu

window-ov-title = Aperçu
window-ov-connected-title = Casque connecté
window-ov-connected-wifi = { $name } en Wi-Fi. Écrans dans le casque : { $count }.
window-ov-connected-usb = { $name } par câble USB. Écrans dans le casque : { $count }.
window-ov-wifi-power-save = L'économie d'énergie est activée sur le Wi-Fi de ce PC ({ $interface }). Elle peut retarder l'image de plusieurs dizaines de millisecondes. Un câble aide, ou désactiver l'économie d'énergie pour cette connexion.
window-ov-taken-off-title = Casque retiré
window-ov-taken-off-body = { $name } est en pause : les écrans attendent que le casque soit remis.
window-ov-battery = batterie du casque
window-ov-charging = en charge
window-ov-fact-sound = Son du PC
window-ov-fact-mic = Micro du casque
window-ov-fact-profile = Profil
window-ov-profile-none = Aucun
window-ov-connecting-title = { $name } se connecte
window-ov-connecting-body = Le casque a trouvé ce PC. Établissement d'une connexion chiffrée.
window-ov-waiting-title = En attente d'un casque
window-ov-waiting-body = Ouvrez Prostir dans le casque près de ce PC. Le casque trouve le PC tout seul quand les deux sont sur le même réseau.
window-ov-failed-title = Un écran n'a pas été ajouté
window-ov-failed-body = { $name } : { $reason } Les autres écrans fonctionnent.
window-ov-failed-no-reason = { $name } n'a pas été ajouté. Les autres écrans fonctionnent.
window-ov-retry = Réessayer
window-ov-open-monitors = Aller aux écrans
window-ov-no-headsets-title = Associer le premier casque
window-ov-no-headsets-body = Ce PC ne connaît encore aucun casque. Le premier lancement vous guide en quatre étapes.
window-ov-no-headsets-go = Commencer
window-ov-pair-new = Associer un nouveau casque
window-ov-problems = À vérifier
window-ov-monitors = Écrans dans le casque
window-ov-monitors-empty = Les écrans apparaissent ici dès qu'un casque se connecte.
window-ov-pc = Ce PC
window-ov-pc-name = Nom sur le réseau
window-ov-pc-desktop = Bureau
window-ov-autostart = Lancer avec le système
window-ov-autostart-desc = Prostir attend le casque après votre connexion. Aucune fenêtre ne s'ouvre alors.
window-ov-autostart-here-not = À configurer avec le bureau de ce PC.
window-ov-counting = Compter ce PC parmi les utilisateurs
window-ov-counting-desc = Une fois par jour, une requête indique seulement que Prostir a été utilisé : ni nom, ni adresse, ni paramètres.

## La question sur le comptage, tant qu'elle n'a pas de réponse

window-count-ask-title = Compter ce PC parmi les utilisateurs de Prostir ?
window-count-ask-body = Prostir est gratuit et sans publicité. Le nombre de PC sur lesquels il fonctionne est le seul moyen de savoir s'il vaut la peine de continuer à le développer. Une fois par jour, il envoie la date et rien d'autre ; la première fois, il indique aussi que Prostir a été installé. Rien sur vous n'est envoyé.
window-count-ask-later = Envoi via GoatCounter. Rien n'est envoyé tant que vous ne répondez pas Oui. La réponse peut être changée à tout moment dans la page Aperçu ou dans la zone de notification.
window-count-ask-yes = Oui
window-count-ask-no = Non
window-count-ask-yes-name = Oui, compter ce PC
window-count-ask-no-name = Non, ne pas compter ce PC
window-count-ask-privacy = Politique de confidentialité
window-count-ask-privacy-url = https://prostir.ishawyha.dev/privacy.html#counting

## L'état d'un écran

window-state-streaming = Diffusion
window-state-starting = Démarrage
window-state-failed = Non ajouté
window-state-absent = Non connecté
window-state-paused = En pause
window-state-kept = En attente du casque
window-state-shown = Affiché dans le casque
window-state-hidden = Masqué

## Valeurs courtes

window-sound-in-headset = Dans le casque
window-sound-on-pc = Sur le PC
window-on = Activé
window-off = Désactivé
window-percent = { $n } %
window-decimal-separator = ,

## Prostir n'est pas lancé

window-loading-title = Connexion à Prostir
window-nr-title = Prostir n'est pas lancé
window-nr-body = Les paramètres viennent de Prostir, qui tourne en arrière-plan. Lancez-le et cette fenêtre se met à jour toute seule.
window-nr-start = Lancer Prostir
window-nr-starting = Lancement de Prostir
window-nr-failed-title = Prostir n'a pas démarré
window-nr-failed-body = Lancez prostir dans un terminal pour voir ce qui l'arrête.
window-nr-no-program = Le programme prostir est introuvable. Vérifiez que Prostir est installé.
window-nr-old-title = Ce Prostir est plus ancien que la fenêtre
window-nr-old-body = Prostir est lancé, mais cette version ne fonctionne pas avec la fenêtre des paramètres. Mettez Prostir à jour, puis réessayez.
window-nr-retry = Réessayer
window-nr-silent-title = Prostir ne répond pas
window-nr-silent-body = Prostir est lancé mais n'a pas répondu à cette fenêtre. La fenêtre redemande toute seule.
window-nr-no-bus = Il n'y a pas de bus de session D-Bus, donc cette fenêtre ne peut pas joindre Prostir.

## Écrans

window-mon-title = Écrans
window-mon-sub = Tels que le bureau du PC les voit : la souris passe d'un écran à l'autre là où ils se touchent.
window-mon-sub-around = Comment les écrans se placent autour de vous dans le casque. Le casque place chacun à portée de main.
window-mon-flat = À plat
window-mon-arc = Autour de vous
window-mon-hint-flat = Faites glisser un écran, ou sélectionnez-le et déplacez-le avec les flèches. Il se colle à son voisin.
window-mon-hint-flat-headset = Le casque règle la disposition tant qu'il est connecté. Pour la changer, utilisez la vue Autour de vous.
window-mon-hint-around = Faites glisser un écran, ou sélectionnez-le et déplacez-le avec les flèches ; Maj fait des pas plus grands. Il se colle à son voisin.
window-mon-ahead = Droit devant
window-mon-other-pc = Autre PC
# $pc (String): the other PC's name; $n (Number): the monitor's place among that PC's monitors
window-mon-other-n = { $pc } { $n }
# $n (String): a distance in metres, such as 1.4
window-mon-metres = { $n } m
# $n (String): a size in inches, such as 43
window-mon-inches = { $n }″
window-mon-distance = Distance
window-mon-distance-all = Tous les écrans ensemble
window-mon-diagonal = Taille
window-mon-held = Cet écran est tenu en main dans le casque. Il pourra être déplacé une fois lâché.
window-mon-arrange = Disposition
window-mon-mode = Agencement
window-mon-mode-around = Autour de moi
window-mon-mode-wall = Mur
window-mon-mode-lying = Couché
window-mon-curve = Courbure
window-mon-curve-flat = Plat
window-mon-curve-gentle = Légère
window-mon-curve-strong = Forte
window-mon-curve-none = Ce casque n'affiche pas d'écrans courbes.
window-mon-follow = Suivre ma tête
window-mon-cinema = Cinéma
window-mon-locked = Verrouillé
window-mon-line-up = Aligner
window-mon-in-front = Devant moi
window-mon-reset = Réinitialiser
window-mon-reset-ask = Réinitialiser la disposition ? Les écrans se placeront devant vous comme l'agencement les place, à la taille standard.
window-mon-edit-waiting = Apparaît quand le casque se connecte.
window-mon-edit-lacks = Ce casque ne laisse pas le PC changer sa disposition. Mettez Prostir à jour dans le casque.
window-mon-edit-off = Le casque n'est pas connecté. La disposition est affichée, mais ne peut pas être modifiée.
window-mon-edit-cinema = Le mode Cinéma est activé. Pour déplacer des écrans, désactivez-le.
window-mon-edit-stale = Un écran vient d'être déplacé dans le casque. La vue est à jour ; réessayez.
window-mon-edit-busy = Impossible maintenant : un écran est tenu en main, ou le mode Cinéma est activé.
window-mon-edit-slow = Le casque ne répond pas.
window-mon-empty = Aucun écran à afficher pour l'instant.
window-mon-selected = Écran sélectionné
window-mon-none = Sélectionnez un écran sur la carte.
window-mon-size = { $w } × { $h }
window-mon-size-scaled = { $w } × { $h }, échelle { $scale } %
window-mon-size-at-scale = { $w } × { $h } · { $scale } %
window-mon-scale = Échelle
window-mon-scale-auto-desc = Tant que le casque est connecté, il choisit l'échelle selon la taille à laquelle il affiche l'écran.
window-mon-scale-percent = Échelle, %
window-mon-scale-auto = Auto
# $scale (Number): the scale chosen for the monitor, percent
window-mon-scale-auto-at = Auto, { $scale } %
window-mon-main = Écran principal
window-mon-main-desc = Le panneau et les nouvelles fenêtres vont ici.
window-mon-remove = Supprimer l'écran
window-mon-remove-named = Supprimer { $name }
window-mon-in-headset = Dans le casque
window-mon-shown = Affiché
window-mon-hidden = Masqué
window-mon-laptop = Écran du portable
window-mon-pc-screen = Écran du PC
window-mon-add = Ajouter un écran
window-mon-add-desc = Un nouvel écran apparaît à côté des autres.
window-mon-placing = { $name } : mise en place…
window-mon-add-full = Limite atteinte. Écrans dans le casque : { $max }.
window-mon-add-offline = L'écran apparaît dans le casque quand il se connecte.
window-mon-failed = Non ajouté : { $reason }
window-mon-kept = En attente du casque
window-mon-kept-desc = Conservés pour le prochain casque : ils apparaissent quand il se connecte.

## Casques

window-hs-title = Casques
window-hs-sub = Casques auxquels ce PC fait confiance. Un nouveau casque n'a besoin d'un code qu'une seule fois.
# $address (String): the PC's addresses, separated by commas
window-hs-address = Adresse de ce PC, pour un casque qui ne le trouve pas tout seul : { $address }
window-hs-now = Connecté actuellement
window-hs-last = Dernière connexion { $when }
window-hs-never = Dernière connexion : inconnue
window-hs-app = Prostir { $app }, clé { $key }
window-hs-key = Clé { $key }
window-hs-input = Contrôle de la souris et du clavier
window-hs-input-desc = Clics, molette, touchers et souris qui suit le regard depuis ce casque.
window-hs-input-ask = { $name } veut contrôler la souris et le clavier de ce PC. Autoriser ?
window-hs-input-allow = Autoriser
window-hs-input-later = Pas maintenant
window-ago-now = à l'instant
window-ago-minutes = { $n ->
    [one] il y a { $n } minute
    [many] il y a { $n } de minutes
   *[other] il y a { $n } minutes
}
window-ago-hours = { $n ->
    [one] il y a { $n } heure
    [many] il y a { $n } d'heures
   *[other] il y a { $n } heures
}
window-ago-days = { $n ->
    [one] il y a { $n } jour
    [many] il y a { $n } de jours
   *[other] il y a { $n } jours
}
window-hs-forget = Oublier
window-hs-forget-named = Oublier { $name }
window-hs-forget-ask = Oublier { $name } ? Pour se reconnecter, il aura besoin d'un code.
window-hs-cancel = Annuler
window-hs-empty-title = Aucun casque associé pour l'instant
window-hs-empty-body = Ouvrez Prostir dans le casque près de ce PC et associez-les avec un code.
window-hs-pair-hint = Pour associer un nouveau casque, ouvrez Prostir dedans près de ce PC : le PC affiche ici un code à saisir dans le casque.
window-hs-guest-name = { $name } (invité)
window-hs-profiles = Profils dans { $name }
window-hs-profile-n = Profil { $n }
window-hs-profile-in-use = Utilisé actuellement
window-hs-profile-rename = Renommer
window-hs-profile-rename-named = Renommer { $name }
window-hs-profile-name = Nouveau nom pour { $name }
window-hs-profile-save = Enregistrer
window-hs-profile-number = Un nom ne peut pas être seulement un nombre : un nombre est la place du profil.
window-hs-profiles-note = Le nom s'affiche dans le menu du casque. Un nom vide rétablit le numéro.

## Association

window-pair-title = Association ouverte
window-pair-left = Il reste { $time }
window-pair-wait = Ouvrez Prostir dans le nouveau casque près de ce PC. Le casque trouve le PC et affiche un code, ou en demande un d'ici.
window-pair-waiting = En attente du nouveau casque
window-pair-type = { $name } affiche un code. Saisissez-le ici :
window-pair-pc-code = Saisissez ce code dans le casque :
window-pair-code = Code du casque
window-pair-go = Associer
window-pair-checking = Vérification du code
window-pair-stop = Arrêter l'association
window-pair-attempt = { $name } est en cours d'association.
window-pair-stop-attempt = Arrêter cette tentative
window-pair-wrong = Le code ne correspond pas. Vérifiez les chiffres sur le casque et saisissez-le de nouveau.
window-pair-done = { $name } est associé. Il se connectera tout seul désormais.
window-pair-expired = Le temps d'association est écoulé. Rouvrez-la quand le casque est à proximité.
window-pair-reopen = Rouvrir
window-pair-close = Fermer
# $address (String): the PC's addresses, separated by commas
window-pair-address = Si le casque ne trouve pas le PC tout seul, saisissez-y l'adresse du PC : { $address }
window-pair-firewall = Le casque ne voit pas le PC ? Autorisez les ports 47830/tcp et 47831/udp dans le pare-feu.

## Son

window-snd-title = Son
window-snd-sub = Le son du PC et le micro du casque.
window-snd-where = Où le son du PC est diffusé
window-snd-where-desc = Dans le casque : les haut-parleurs du PC se taisent tant que le casque est connecté.
window-snd-volume = Volume
window-snd-volume-desc = Le même que sur les boutons du casque et dans le système.
window-snd-volume-off = Le volume peut être changé tant qu'un casque est connecté.
window-snd-volume-headset = Se règle avec les boutons du casque.
window-snd-mic = Micro du casque sur le PC
window-snd-mic-desc = Les programmes du PC le voient comme le micro « Prostir ».
window-snd-mic-ready = Le micro « Prostir » est prêt
window-snd-mic-off = Désactivé : les programmes du PC ne voient pas le micro du casque
window-snd-mic-in-headset = Activé et désactivé dans le casque.
window-snd-mic-waiting = Le micro apparaît dès qu'un casque se connecte.
window-snd-mic-not-allowed = Le casque n'a pas autorisé le micro. Autorisez-le pour Prostir dans les paramètres du casque, parmi les autorisations des applications.
window-snd-mic-failed = Le micro n'a pas pu être créé : { $reason }

## Qualité

window-q-title = Qualité
window-q-sub = Comment les écrans sont encodés pour le casque.
window-q-bitrate = Débit
window-q-bitrate-desc = { $n } Mbit/s pour chaque écran actuellement. Plus c'est élevé, plus c'est net, et plus il faut un réseau rapide.
window-q-bitrate-desc-large = { $n } Mbit/s pour chaque écran actuellement, { $large } pour les écrans de 2560x1440 et plus par USB. Plus c'est élevé, plus c'est net, et plus il faut un réseau rapide.
window-q-mbit = { $n }
window-q-sharp = Texte plus net
window-q-sharp-desc = Un réglage d'encodeur plus lent qui garde le petit texte plus lisible.
window-q-sharp-desc-by-size = Un réglage d'encodeur plus lent qui garde le petit texte plus lisible. Activé par défaut pour chaque écran ; un écran qui ne peut pas être encodé à temps avec ce réglage utilise le plus rapide.
window-q-sharp-slowed = Le PC n'a pas pu encoder certains écrans à temps avec le texte plus net, ils utilisent donc le réglage plus rapide.
window-q-codec = Codec
window-q-codec-desc = HEVC si le PC et le casque le peuvent, sinon H.264.
window-q-cpu = Encoder avec le processeur
window-q-cpu-desc = Même là où la carte graphique le pourrait.
window-q-using-gpu = Actuellement : { $codec } sur la carte graphique
window-q-using-cpu = Actuellement : { $codec } sur le processeur
window-q-using-none = Démarre avec les écrans.

## Apparence

window-look-title = Apparence
window-look-sub = Thème, palette et langue de cette fenêtre.
window-look-theme = Thème
window-look-system = Comme le système
window-look-light = Clair
window-look-dark = Sombre
window-look-now-light = Le système est actuellement clair.
window-look-now-dark = Le système est actuellement sombre.
window-look-now-none = Le système n'indique pas sa préférence : le thème sombre est affiché.
window-look-palette = Palette
window-look-palette-ink = Prostir
window-look-palette-graphite = Neutre
window-look-palette-desc = Prostir a une touche de bleu. Neutre est uniquement gris, pour que rien ne teinte les écrans.
window-look-lang = Langue
window-look-lang-more = Plus de langues : placez un fichier .ftl dans { $dir }
window-look-lang-credit = Traduction : { $names }
window-look-local = Prostir n'est pas lancé : le choix tient tant que cette fenêtre est ouverte.
window-look-file = Fichier de thème
window-look-file-ok = Utilisé. Les modifications du fichier s'appliquent aussitôt, sans redémarrage.
window-look-file-none = Aucun fichier : le thème intégré est utilisé. Créez-en un pour changer les couleurs ou les tailles.
window-look-file-issues = Ces valeurs n'ont pas été lues ; les valeurs intégrées sont utilisées à la place :
window-look-file-contrast = Contraste insuffisant (texte et bords des contrôles) :
window-look-create = Créer le fichier
window-look-open = Ouvrir le dossier
window-issue-not-toml = Le fichier n'est pas du TOML valide : { $why }
window-issue-format = format = { $value } : cette fenêtre ne lit que le format 1, donc aucune partie du fichier n'est utilisée.
window-issue-bad = { $at } = { $value } n'est pas valable ici
window-issue-unknown = { $at } n'est pas une clé connue
window-issue-font = { $at } : la police ne peut pas être lue ({ $why })
window-issue-unreadable = Le fichier ne peut pas être lu : { $why }
window-contrast-line = { $scheme } : { $fg } sur { $bg } donne { $ratio }:1, il faut { $need }:1
window-scheme-light = Clair
window-scheme-dark = Sombre

## Premier lancement

window-fr-title = Premier lancement
window-fr-step = Étape { $n } sur { $total }
window-fr-back = Retour
window-fr-next = Suivant
window-fr-done = Terminé
window-fr-1-title = Installer Prostir dans le casque
window-fr-1-body = Activez le mode développeur dans le casque, connectez-le avec un câble USB et installez prostir.apk de la même version que Prostir sur ce PC.
window-fr-1-link = Ouvrir la page des versions
window-fr-2-title = Ouvrir Prostir dans le casque près de ce PC
window-fr-2-body = Le casque et le PC doivent être sur le même réseau Wi-Fi. Le casque trouve ce PC tout seul.
window-fr-2-looking = Recherche du casque sur le réseau
window-fr-2-found = { $name } voit ce PC
window-fr-2-closed = L'association est fermée : un nouveau casque ne peut donc pas trouver ce PC.
window-fr-2-asks = Le casque demande un code dès qu'il trouve ce PC.
window-fr-3-title = Associer avec un code
window-fr-3-body = Le code n'est nécessaire qu'une fois : ensuite, ce casque se connecte tout seul.
window-fr-3-wait = Quand le casque demande un code, le PC l'affiche ici.
window-fr-4-title = Lancer Prostir avec le système ?
window-fr-4-body = Ainsi le casque trouve le PC juste après votre connexion. Ni fenêtre ni travail en plus : sans casque, Prostir se contente d'attendre.

## Messages après une action

window-notice-failed = Échec : { $why }
window-notice-timeout = Prostir n'a pas répondu à temps. Réessayez.
window-notice-not-running = Prostir n'est pas lancé, la modification n'a donc pas été enregistrée.
window-notice-broken = Prostir a répondu quelque chose que cette fenêtre ne comprend pas : { $why }
window-notice-close = Fermer le message

### Headset app

## Mots utilisés à plusieurs endroits

headset-off = Désactivé
headset-on = Activé
headset-show = Afficher
headset-hide = Masquer
headset-cancel = Annuler
headset-connect = Connecter
headset-menu = Menu
headset-focus = Focus
headset-cinema = Cinéma
headset-line-up = Aligner
# $value (Number): a percentage, 40 to 100
headset-percent = { $value } %

## L'en-tête et les onglets

headset-status-update-needed = Mise à jour requise
headset-status-pairing = Association…
# $pc (String): the PC's name
headset-status-connected = Connecté à { $pc }
headset-status-searching = Recherche d'un PC…
headset-change-pc = Changer de PC
headset-tab-quick = Rapide
headset-tab-monitors = Écrans
headset-tab-profiles = Profils
headset-tab-settings = Paramètres

## Le menu de la paume

headset-wrist-in-front = Devant
headset-wrist-mouse = Souris ?
headset-wrist-screenshot = Capture
# $percent (Number): the headset's battery, 0 to 100
headset-battery-level = { $percent } %
# $percent (Number): the headset's battery, 0 to 100
headset-battery-charging = { $percent } % · en charge

## Avant un PC : l'accueil et les PC trouvés

headset-welcome-title = Prostir affiche les écrans de votre PC
# $site (String): Prostir's site, where the PCs it runs on are listed
headset-welcome-pc-app = PC compatibles : { $site }
headset-welcome-install = Installer Prostir sur le PC
headset-welcome-start = Le lancer
headset-welcome-start-note = L'icône Prostir apparaît dans la zone de notification.
headset-welcome-finds = Le casque trouve le PC
headset-welcome-finds-wifi = Sur le même réseau Wi-Fi.
headset-welcome-finds-wifi-usb = Sur le même réseau Wi-Fi, ou par câble USB.
headset-connect-searching = Recherche de PC sur le réseau…
headset-connect-found = Trouvé
headset-found-cable = câble
headset-connect-blocked = est sur le réseau, mais la connexion est bloquée.
headset-connect-allow-port = Autorisez le port TCP 47830 dans le pare-feu du PC.
headset-connect-type-ip = Saisir une adresse IP
headset-connect-new-title = Aucun PC avec Prostir trouvé
headset-connect-new-pair = Sur le PC, ouvrez le menu Prostir et choisissez « Associer un nouveau casque ».
headset-connect-or-type = Ou saisissez l'adresse du PC : la fenêtre Prostir du PC l'affiche.
headset-connect-or-usb = Ou connectez le casque au PC avec un câble USB.
headset-connect-silent-title = Le PC ne répond pas
headset-connect-silent-check = Vérifiez que Prostir est lancé sur le PC et que le PC est sur le même réseau.
# Shown after a PC's name in the list of PCs found
headset-connect-pairing-open = association ouverte
headset-key-delete = Effacer
headset-key-done = OK

## Association

# $pc (String): the PC's name
headset-pairing-with = Association avec { $pc }
headset-pairing-failed = Le code ne correspond pas. Réessayez
headset-pairing-busy = Un autre casque s'associe à ce PC. Nouvel essai dans un instant.
headset-pairing-type-on-pc = Saisissez ce code dans la fenêtre Prostir du PC :
headset-pairing-once = Cela n'est nécessaire qu'une fois par PC.
headset-pairing-other-way-type-here = L'autre méthode : code sur le PC, à saisir ici
headset-pairing-type-pc-code = Saisissez le code affiché par le PC
headset-pairing-where-pc-code = (une notification ou l'icône Prostir dans la zone de notification) :
headset-pairing-other-way-type-on-pc = L'autre méthode : code dans le casque, à saisir sur le PC
headset-offer-new = Un nouveau PC
headset-offer-wrong-codes = Le code n'a pas correspondu plusieurs fois
headset-offer-forgotten = Le PC ne connaît plus ce casque
headset-offer-pc-refused = L'association n'a pas démarré sur le PC
headset-offer-own-pc = N'associez le casque qu'à votre propre PC.
headset-offer-code = Vous saisirez un code d'un appareil dans l'autre.
headset-offer-pair = Associer
headset-offer-try-again = Réessayer
headset-offer-pair-again = Associer de nouveau
headset-offer-not-now = Pas maintenant

## Versions qui ne peuvent pas se connecter

headset-update-headset = Mettre à jour l'application dans le casque
headset-update-pc = Mettre à jour Prostir sur le PC
# $pc (String): the PC app's version; $headset (String): this app's version
headset-update-versions = Le PC a { $pc }, le casque a { $headset }.
headset-update-versions-differ = Des versions différentes ne peuvent pas se connecter.
headset-update-pc-from = Téléchargez la nouvelle version du PC sur
headset-update-connects-by-itself = Le casque se connecte tout seul dès que les versions correspondent.
headset-store-update-library = Mettez à jour Prostir dans la bibliothèque du casque :
headset-store-update-apk = Installez le nouvel APK depuis
# $store (String): the name of the store this build comes from
headset-store-not-confirmed = Impossible de confirmer que Prostir vient de { $store }

## Les conseils du premier lancement

headset-intro-title = Vos écrans sont là. Quelques conseils :
headset-intro-menu = Menu
headset-intro-menu-text = Le bouton rond sous l'écran principal, ou le bouton menu ou X du contrôleur gauche.
headset-intro-move = Déplacer un écran
headset-intro-move-text = Maintenez grip et pointez. Avec les mains : pincez et maintenez une demi-seconde.
headset-intro-line-up = Aligner
headset-intro-line-up-text = Le bouton A supprime les espaces entre les écrans. Un écran lâché près d'un autre s'y colle.
headset-intro-finger = Au doigt
headset-intro-finger-text = Mains en vue, touchez simplement le menu comme une tablette.
headset-intro-off = Casque retiré
headset-intro-off-text = Après 10 s, les fenêtres, le son et le micro retournent au PC.
headset-intro-done = Compris

## Rapide

headset-profiles = Profils
headset-profile-n = Profil { $n }
headset-profiles-all = Tous les profils
headset-profiles-none-short = Pas de profil
headset-layout-lying = Couché
headset-quick-in-front = Devant moi
headset-quick-in-front-state = Tout tourner vers moi
headset-keyboard-window = Fenêtre clavier
headset-pc-sound = Son du PC
headset-sound-in-headset = Dans le casque
headset-sound-on-pc = Sur le PC
headset-microphone = Micro
headset-quick-mic-headset = Celui du casque
headset-quick-mic-pc = Celui du PC
headset-quick-detach = Détacher la fenêtre
headset-quick-detach-full = Déjà trois : en fermer une
headset-quick-detach-state = La fenêtre active du PC à part
headset-quick-window-here = Fenêtre ici
headset-quick-window-here-state = Vers l'écran devant
headset-quick-screenshot = Capture
headset-quick-screenshot-state = De l'écran devant

## Écrans

# $n (String): the monitor's number, as the PC's display settings show it
headset-monitor-n = Écran { $n }
# $n (Number): the window panel's number, from 1
headset-window-n = Fenêtre { $n }
headset-place-left = à gauche
headset-place-middle = au milieu
headset-place-right = à droite
headset-place-above = au-dessus
headset-place-below = en dessous
headset-monitor-remove-confirm = Supprimer ? Appuyez encore
headset-monitor-primary = Principal
headset-monitor-make-primary = Rendre principal
headset-pc-display = Écran du PC
# $name (String): the PC's name for its display (HDMI-A-1)
headset-pc-display-named = Écran { $name }
headset-laptop-screen = Écran du portable
headset-pc-display-not-connected = non connecté
headset-pc-display-shown = Affiché
headset-pc-display-hidden = Masqué
headset-pc-displays = Écrans du PC
headset-pc-display-limit = limite du PC atteinte
headset-pc-input-off = Le contrôle de la souris est désactivé sur le PC. Activez-le dans la fenêtre Prostir du PC, sous Casques.
# $page (Number): the page shown; $pages (Number): how many pages there are
headset-page-of = Page { $page } sur { $pages }
headset-scale = Échelle
headset-scale-auto = Auto
headset-monitors-line-up = Aligner : supprimer les espaces (bouton A)
headset-add-monitor = Ajouter un écran
# $count (Number): how many monitors the PC makes at most
headset-monitors-at-most =
    { $count ->
        [one] Maximum : { $count } écran
        [many] Maximum : { $count } d'écrans
       *[other] Maximum : { $count } écrans
    }
headset-layout = Agencement
headset-layout-reset = Réinitialiser
headset-layout-reset-confirm = Réinitialiser ? Appuyez encore
headset-layout-around = Autour de moi
headset-layout-wall = Mur
headset-curve = Courbure
headset-curve-flat = Plat
headset-curve-gentle = Légère
headset-curve-strong = Forte
headset-follow-head = Suivre ma tête
headset-magnet = Coller entre eux
headset-drag = Déplacer
headset-drag-one = Un écran
headset-drag-row = Rangée
headset-drag-all = Tous ensemble
headset-drag-locked = Verrouillé
headset-cinema-screen = Écran de cinéma
headset-profile-replace = Remplacer ?

## Profils

headset-profile-new = Nouveau profil
headset-profile-save-here = Enregistrer ici
headset-profile-delete-confirm = Appuyez encore pour supprimer
headset-profiles-none = Disposez les écrans et appuyez sur « Nouveau profil » : la disposition est conservée, à un appui d'ici.
# $count (Number): how many profiles there can be
headset-profiles-at-most =
    { $count ->
        [one] Maximum : { $count } profil
        [many] Maximum : { $count } de profils
       *[other] Maximum : { $count } profils
    }
headset-profiles-rename-hint = Le nom d'un profil peut être changé dans la fenêtre Prostir du PC.
# $name (String): the profile, as the menu named it ("Profile 2")
headset-note-profile-deleted = Profil « { $name } » supprimé
# $count (Number): how many profiles there can be
headset-note-profiles-full =
    { $count ->
        [one] Déjà { $count } profil : supprimez-en un d'abord
        [many] Déjà { $count } de profils : supprimez-en un d'abord
       *[other] Déjà { $count } profils : supprimez-en un d'abord
    }

## Paramètres

headset-section-look = Apparence
headset-section-controls = Commandes
headset-section-sound = Son
headset-section-language = Langue
headset-section-pc = PC
headset-section-paired = PC associés
headset-section-help = Aide

## Paramètres : apparence

headset-background = Arrière-plan
headset-background-black = Noir
headset-background-room = Pièce
headset-background-dimmed = Atténué
headset-background-own = Photo perso
headset-background-own-where = Photo perso : une image 360° enregistrée sous
headset-sky-night = Nuit
headset-sky-sunset = Coucher de soleil
headset-sky-space = Espace
headset-sky-aurora = Aurore
headset-focus-dim-others = Assombrir les autres
headset-focus-note = Les écrans sans la souris s'assombrissent.
headset-keyboard-window-note = Montre le vrai bureau. Placez-la au-dessus du clavier.
headset-keyboard-window-note-tracked = Montre le vrai bureau. Suit le clavier tant que le casque le voit.
headset-keyboard-window-follows = Se pose sur le clavier et le suit.
headset-rest = Rappels de pause
headset-rest-every-20 = Toutes les 20 min
headset-rest-hourly = Toutes les heures
headset-brightness = Luminosité des écrans

## Paramètres : commandes

headset-hands = Mains
headset-hands-use = Afficher et utiliser
headset-gaze-mouse = La souris suit le regard
headset-gaze-mouse-note = Regardez un autre écran et la souris s'y déplace.
headset-gaze-mouse-unavailable = Ce PC ne permet pas de déplacer la souris.
headset-menu-size = Taille du menu
headset-menu-size-normal = Normale
headset-menu-size-large = Grande
headset-palm-menu = Menu de la paume
headset-palm-menu-left = Main gauche
headset-palm-menu-right = Main droite
headset-display-rate = Fréquence d'affichage
headset-display-rate-normal = { $hz } Hz
headset-display-rate-saver = { $hz } Hz, plus d'autonomie
headset-display-rate-note = La vidéo tourne à 60 images par seconde, donc { $hz } Hz la conserve entièrement.
headset-display-rate-now = L'écran affiche actuellement { $hz } Hz.
headset-menu-button = Bouton de menu rond près de l'écran

## Paramètres : son

headset-sound-plays = Son du PC diffusé
headset-sound-apps-hear = Les applis du PC entendent
headset-sound-mic-headset = Le micro du casque
headset-sound-mic-pc = Le micro du PC
headset-sound-mic-denied-1 = Prostir n'a pas le droit d'utiliser le micro. Autorisez-le dans les
headset-sound-mic-denied-2 = paramètres du casque (autorisations des applications).
headset-sound-ask-again = Redemander
headset-sound-from-screen = Son depuis l'écran
headset-sound-from-screen-note = Le son vient de l'écran où se trouve la fenêtre qui le joue.
headset-sound-about-1 = Tant que le casque est connecté, le son du PC est diffusé dedans
headset-sound-about-2 = et les applications du PC entendent le micro du casque.
headset-sound-about-3 = Le micro ne s'active que pendant qu'une application enregistre.
headset-sound-about-4 = Retirez le casque et les deux reviennent au PC.

## Paramètres : langue, heure et date

headset-language-title = Langue du menu · Language
headset-language-like-pc = Comme le PC
headset-language-like-system = Comme le système
headset-language-more = Plus…
# $language (String): the language's code (de, pt-BR)
headset-language-problems = Certaines lignes du fichier de langue { $language } n'ont pas pu être lues : elles s'affichent en anglais
# $language (String): the language's code (de, pt-BR)
headset-language-missing = Aucun fichier pour la langue { $language } : le menu reste en anglais
headset-time = Heure
headset-date = Date
headset-date-like-menu = Comme le menu

## Paramètres : le PC

headset-pc-not-connected = Disponible tant qu'un PC est connecté.
headset-pc-quality = Qualité vidéo
headset-pc-quality-economy = Économique
headset-pc-quality-normal = Normale
headset-pc-quality-high = Élevée
headset-pc-encoding-on = Encodage sur
headset-pc-gpu = Carte graphique
headset-pc-cpu = Processeur
headset-pc-codec = Codec
headset-pc-codec-note = HEVC : le texte le plus net. H.264 : moins de mémoire sur le PC.
headset-pc-sharp = Texte plus net (+2 ms)
headset-pc-notifications = Notifications du PC dans le casque
headset-no-limits = Sans limites
headset-no-limits-note = Plus d'écrans que Prostir ne le conseille. Des images peuvent être sautées, et le casque peut chauffer et se décharger plus vite.
headset-streams-at-most = { $count ->
    [one] Ce casque affiche au plus { $count } écran à la fois
    [many] Ce casque affiche au plus { $count } d'écrans à la fois
   *[other] Ce casque affiche au plus { $count } écrans à la fois
}
headset-add-limit-together = { $count ->
    [one] Jusqu'à { $count } écran, virtuel ou du PC
    [many] Jusqu'à { $count } d'écrans, virtuels ou du PC
   *[other] Jusqu'à { $count } écrans, virtuels ou du PC
}
headset-paired-pcs = PC associés
headset-paired-none = Aucun
headset-paired-forget-confirm = Oublier ? Encore
headset-paired-forget = Oublier
# $count (Number): how many more paired PCs there are
headset-paired-more = Et { $count } de plus

## Paramètres : aide

headset-hint-finger = Doigt : touchez un bouton, ou faites glisser le menu par un endroit vide
headset-hint-hand = Main de loin : pincez pour appuyer, pincez et maintenez pour déplacer
headset-hint-rest = Paume vers le bas : la main se repose et ne pointe pas. Paume de côté : la main pointe.
headset-hint-controller = Contrôleur : la gâchette appuie, grip déplace
headset-hint-stick = Joystick en maintenant : distance et taille. A : aligner
headset-help-show-tips = Revoir les conseils
headset-help-translators = Traduction : { $names }

## Autour des écrans

headset-attach = Attacher
headset-adding-monitor = Ajout d'un écran…

## Messages

headset-ask-waiting = En cours…
headset-rest-eyes = Reposez vos yeux : regardez au loin pendant 20 secondes
headset-rest-hour = Une heure dans le casque : il est temps de faire une courte pause
# $path (String): where the PC saved the picture
headset-toast-screenshot-saved = Capture enregistrée : { $path }
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-saved = Enregistré dans « { $name } »
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-switched = Passage à « { $name } »
# $error (String): what went wrong, as the system says it
headset-error-send = Envoi au PC impossible : { $error }
headset-error-not-connected = Non connecté à un PC
# $name (String): the display's name; $size (String): its size, 5120×1440;
# $codec (String): H264 or H265
headset-error-too-big = { $name } : { $size } ({ $codec }) est trop grand pour que ce casque l'affiche
# $error (String): what went wrong, as the system says it
headset-error-cameras = Caméras indisponibles : { $error }
headset-error-cameras-lost = Les caméras ont cessé de fonctionner : « Pièce » et « Atténué » reviennent au redémarrage de l'application.
headset-error-keyboard-window = La fenêtre clavier ne peut pas être affichée maintenant : nouvel essai au prochain démarrage de l'application.
# $count (Number): how many monitors are hidden, 1 or more
headset-layers-hidden = { $count ->
    [one] Trop à afficher d'un coup : l'écran le plus éloigné est masqué pour l'instant
    [many] Trop à afficher d'un coup : les { $count } d'écrans les plus éloignés sont masqués pour l'instant
   *[other] Trop à afficher d'un coup : les { $count } écrans les plus éloignés sont masqués pour l'instant
}
## L'image d'un écran, sous son nom dans le menu
headset-video-trouble = Pas d'image, récupération…
headset-display-paused = En pause
headset-picture-no-room = Ne tient pas pour l'instant
headset-display-paused-locked = En pause : l'écran du PC est verrouillé
headset-display-paused-secure = En pause : le PC demande une autorisation sur son propre écran
# $codec (String): the video's codec, H.264 or H.265
headset-video-no-decoder = ce casque n'a pas de décodeur { $codec }
# $codec (String): H.264 or H.265; $size (String): the picture's size, 7680 × 2160
headset-video-bad-size = ce casque ne décode pas le { $codec } en { $size }
headset-video-no-surface = le casque n'a pas pu afficher cette image
headset-video-stopped = le décodeur vidéo s'est arrêté
headset-video-undecodable = le casque n'a pas pu décoder cette image
# $reason (String): why, one of the lines above
headset-video-not-shown = Non affiché : { $reason }
# $name (String): the monitor, as the menu names it ("Monitor 2"); $reason (String): why, one of the lines above
headset-video-failed = { $name } n'est pas affiché : { $reason }
# $typed (String): what was typed
headset-error-not-ip = « { $typed } » n'est pas une adresse IP
# $error (String): what went wrong, as the system says it
headset-error-save-settings = Impossible d'enregistrer les paramètres : { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-desk = Impossible d'enregistrer la disposition : { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-profiles = Impossible d'enregistrer les profils : { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-keyboard = Impossible d'enregistrer la position de la fenêtre clavier : { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-files = Impossible d'enregistrer les modifications : { $error }
# Said after "Could not save ...: " when the file is left as it is (made by a newer version of the app, or unreadable)
headset-save-left = le fichier vient d'une autre version ou est illisible, laissé tel quel
headset-pc-usb = PC (USB)
headset-bye-pc-quit = L'application du PC a été fermée
headset-bye-forgotten = Le PC ne connaît plus ce casque. Associez-les de nouveau
headset-bye-pc-ended = Le PC a mis fin à la connexion
headset-bye-stopped-on-pc = Le partage d'écran a été arrêté sur le PC
headset-bye-silence = Aucune connexion au PC

## Sous le bouton pressé dans le menu

headset-note-monitor-added = Écran ajouté
headset-note-monitor-removed = Écran supprimé
headset-note-window-closed = La fenêtre est revenue sur les écrans
headset-note-primary = C'est maintenant l'écran principal
headset-note-display-shown = L'écran du PC est affiché
headset-note-display-hidden = L'écran du PC est masqué
headset-note-scale = Échelle modifiée
headset-note-scale-auto = L'échelle suit la taille de l'écran
headset-note-no-limits-on = Plus d'écrans autorisés
headset-note-no-limits-off = Limites recommandées rétablies
headset-note-sound-headset = Le son du PC est diffusé dans le casque
headset-note-sound-pc = Le son du PC est diffusé sur le PC
headset-note-encoding = Réglages vidéo appliqués
headset-note-window-detached = Fenêtre détachée
headset-note-window-here = Fenêtre déplacée ici
headset-note-layout = Écrans réagencés
headset-note-lined-up = Espaces supprimés
headset-note-in-front = Tout est devant vous
headset-note-reset = Les écrans sont placés comme l'agencement le prévoit
headset-note-locked = La disposition est verrouillée. Pour déplacer des écrans, dans le menu : Déplacer, Un écran
headset-note-keyboard-untracked = Le casque ne suit pas le clavier : la fenêtre reste où elle a été placée.
headset-note-mic-headset = Les applications du PC entendent le micro du casque
headset-note-mic-pc = Les applications du PC entendent le micro du PC
headset-note-mic-ask = Le système demandera l'accès au micro
headset-note-mic-allowed = Accès au micro autorisé
headset-note-mic-denied = Pas d'accès au micro
headset-note-language = Langue du menu modifiée
# $pc (String): the PC's name
headset-note-pc-forgotten = { $pc } retiré des PC associés
# $pc (String): the PC's name
headset-note-paired = Associé à { $pc }
headset-note-no-monitor-in-front = Aucun écran devant vous

## Ce que le PC a répondu quand une demande a échoué

headset-failure-not-connected = Aucune connexion au PC
headset-failure-disconnected = La connexion au PC a été coupée
headset-failure-timed-out = Le PC ne répond pas
headset-failure-unsupported = Le PC ne peut pas faire cela
headset-failure-not-allowed = Non autorisé pour ce casque
headset-failure-unknown-display = Cet écran a disparu
headset-failure-limit = La limite est atteinte
headset-failure-bad-size = Une taille que le PC ne crée pas ou que le casque ne peut pas afficher
headset-failure-last-display = Le dernier écran reste
headset-failure-no-window = Aucune fenêtre active sur le PC
headset-failure-desktop = Le bureau du PC n'a pas exécuté l'action
headset-failure-encoder = L'encodeur du PC n'a pas démarré
headset-failure-capture = L'image n'a pas pu être capturée
headset-failure-sound = Le son n'a pas pu être basculé
headset-failure-not-on-displays = La souris n'est sur aucun écran
headset-failure-no-such-profile = Profil introuvable
headset-failure-bad-argument = Valeur hors limites
headset-failure-other = L'opération a échoué

## La date du menu de la paume et l'horloge de 12 heures

# $weekday (String): weekday-0 to weekday-6; $day (Number): the day of the month;
# $month (String): month-0 to month-11
headset-date-format = { $weekday } { $day } { $month }
headset-weekday-0 = dim.
headset-weekday-1 = lun.
headset-weekday-2 = mar.
headset-weekday-3 = mer.
headset-weekday-4 = jeu.
headset-weekday-5 = ven.
headset-weekday-6 = sam.
headset-month-0 = janv.
headset-month-1 = févr.
headset-month-2 = mars
headset-month-3 = avr.
headset-month-4 = mai
headset-month-5 = juin
headset-month-6 = juil.
headset-month-7 = août
headset-month-8 = sept.
headset-month-9 = oct.
headset-month-10 = nov.
headset-month-11 = déc.
# $time (String): 2:05; $half: am or pm
headset-time-12h =
    { $half ->
        [am] { $time } AM
       *[pm] { $time } PM
    }
